use crate::model::Computer;
use eframe::egui;
#[cfg(any(windows, target_os = "macos"))]
use std::sync::mpsc::Sender;
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Copy)]
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub enum Action {
    Open,
    Switch(Computer),
    Exit,
}

pub struct Desktop {
    pub events: Receiver<Action>,
    #[cfg(any(windows, target_os = "macos"))]
    tray: Option<tray_icon::TrayIcon>,
    #[cfg(target_os = "macos")]
    _hotkeys: Option<global_hotkey::GlobalHotKeyManager>,
    #[cfg(windows)]
    hotkeys_running: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Desktop {
    pub fn new(cc: &eframe::CreationContext<'_>, icon: &egui::IconData) -> (Self, Option<String>) {
        let ctx = &cc.egui_ctx;
        let (events_tx, events) = mpsc::channel();
        #[cfg(any(windows, target_os = "macos"))]
        let (tray, warning) = match create_tray(ctx, icon, &events_tx) {
            Ok(tray) => (Some(tray), None),
            Err(err) => (None, Some(format!("System tray unavailable: {err}"))),
        };
        #[cfg(not(any(windows, target_os = "macos")))]
        let warning = {
            let _ = (ctx, icon, events_tx);
            None
        };
        #[cfg(windows)]
        let hotkeys_running = windows_events(cc, events_tx);
        #[cfg(target_os = "macos")]
        let (_hotkeys, warning) = match mac_hotkeys(ctx, events_tx) {
            Ok(manager) => (Some(manager), warning),
            Err(err) => (None, Some(format!("Global shortcuts unavailable: {err}"))),
        };
        (
            Self {
                events,
                #[cfg(any(windows, target_os = "macos"))]
                tray,
                #[cfg(target_os = "macos")]
                _hotkeys,
                #[cfg(windows)]
                hotkeys_running,
            },
            warning,
        )
    }

    pub fn has_tray(&self) -> bool {
        #[cfg(any(windows, target_os = "macos"))]
        return self.tray.is_some();
        #[cfg(not(any(windows, target_os = "macos")))]
        false
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn create_tray(
    ctx: &egui::Context,
    icon: &egui::IconData,
    events: &Sender<Action>,
) -> Result<tray_icon::TrayIcon, String> {
    use tray_icon::{
        menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
        Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
    };
    let menu = Menu::new();
    let open = MenuItem::new("Open MSPlus", true, None);
    let laptop = MenuItem::new("Switch to laptop", true, None);
    let pc = MenuItem::new("Switch to PC", true, None);
    let exit = MenuItem::new("Exit", true, None);
    menu.append_items(&[&open, &laptop, &pc, &PredefinedMenuItem::separator(), &exit])
        .map_err(|err| err.to_string())?;
    let actions = [
        (open.id().clone(), Action::Open),
        (laptop.id().clone(), Action::Switch(Computer::Laptop)),
        (pc.id().clone(), Action::Switch(Computer::Pc)),
        (exit.id().clone(), Action::Exit),
    ];
    let tray = TrayIconBuilder::new()
        .with_tooltip("MSPlus")
        .with_menu(Box::new(menu))
        .with_icon(
            Icon::from_rgba(icon.rgba.clone(), icon.width, icon.height)
                .map_err(|err| err.to_string())?,
        )
        .with_menu_on_left_click(cfg!(target_os = "macos"))
        .build()
        .map_err(|err| err.to_string())?;
    let (context, tx) = (ctx.clone(), events.clone());
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if let Some((_, action)) = actions.iter().find(|(id, _)| id == &event.id) {
            let _ = tx.send(*action);
            context.request_repaint();
        }
    }));
    let (context, tx) = (ctx.clone(), events.clone());
    TrayIconEvent::set_event_handler(Some(move |event| {
        if cfg!(windows)
            && matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            )
        {
            let _ = tx.send(Action::Open);
            context.request_repaint();
        }
    }));
    Ok(tray)
}

#[cfg(windows)]
fn windows_events(
    cc: &eframe::CreationContext<'_>,
    events: Sender<Action>,
) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        thread,
        time::{Duration, Instant},
    };
    let hwnd = cc
        .window_handle()
        .ok()
        .and_then(|handle| match handle.as_raw() {
            RawWindowHandle::Win32(window) => Some(window.hwnd.get()),
            _ => None,
        });
    let running = Arc::new(AtomicBool::new(true));
    let keep_running = running.clone();
    let ctx = cc.egui_ctx.clone();
    thread::spawn(move || {
        let mut previous = None;
        let mut next_hidden_frame = Instant::now();
        while keep_running.load(Ordering::Relaxed) {
            if Instant::now() >= next_hidden_frame {
                if let Some(hwnd) = hwnd {
                    crate::platform::wake_hidden_window(hwnd);
                }
                next_hidden_frame = Instant::now() + Duration::from_millis(250);
            }
            let pressed = crate::platform::pressed_hotkey();
            if let Some(side) = pressed.filter(|_| pressed != previous) {
                if events.send(Action::Switch(side)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
            previous = pressed;
            thread::sleep(Duration::from_millis(16));
        }
    });
    running
}

#[cfg(windows)]
impl Drop for Desktop {
    fn drop(&mut self) {
        self.hotkeys_running
            .store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(target_os = "macos")]
fn mac_hotkeys(
    ctx: &egui::Context,
    events: Sender<Action>,
) -> Result<global_hotkey::GlobalHotKeyManager, String> {
    use global_hotkey::{
        hotkey::{Code, HotKey, Modifiers},
        GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    };
    let manager = GlobalHotKeyManager::new().map_err(|err| err.to_string())?;
    let laptop = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Digit1);
    let pc = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Digit2);
    manager.register(laptop).map_err(|err| err.to_string())?;
    if let Err(err) = manager.register(pc) {
        let _ = manager.unregister(laptop);
        return Err(err.to_string());
    }
    let context = ctx.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state != HotKeyState::Pressed {
            return;
        }
        let side = if event.id == laptop.id() {
            Computer::Laptop
        } else if event.id == pc.id() {
            Computer::Pc
        } else {
            return;
        };
        let _ = events.send(Action::Switch(side));
        context.request_repaint();
    }));
    Ok(manager)
}
