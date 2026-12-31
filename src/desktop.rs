use crate::model::Computer;
use eframe::egui;
#[cfg(any(windows, target_os = "macos"))]
use std::sync::mpsc::Sender;
use std::sync::mpsc::{self, Receiver};
use std::{path::Path, time::Instant};

#[derive(Clone, Copy)]
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub enum Action {
    Open,
    Switch(Computer),
    Exit,
}

pub struct Desktop {
    pub events: Receiver<Action>,
    wake: Wake,
    #[cfg(windows)]
    deadline: std::sync::Arc<std::sync::Mutex<Option<Instant>>>,
    #[cfg(any(windows, target_os = "macos"))]
    tray: Option<tray_icon::TrayIcon>,
    #[cfg(target_os = "macos")]
    _hotkeys: Option<global_hotkey::GlobalHotKeyManager>,
    #[cfg(windows)]
    hotkeys_running: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Clone)]
struct Wake {
    context: egui::Context,
    #[cfg(windows)]
    hwnd: Option<isize>,
}

impl Wake {
    fn now(&self) {
        #[cfg(windows)]
        if let Some(hwnd) = self.hwnd {
            crate::platform::wake_hidden_window(hwnd);
        }
        self.context.request_repaint();
    }
}

impl Desktop {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        icon: &egui::IconData,
        activate: &Path,
    ) -> (Self, Option<String>) {
        #[cfg(windows)]
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let wake = Wake {
            context: cc.egui_ctx.clone(),
            #[cfg(windows)]
            hwnd: cc
                .window_handle()
                .ok()
                .and_then(|handle| match handle.as_raw() {
                    RawWindowHandle::Win32(window) => Some(window.hwnd.get()),
                    _ => None,
                }),
        };
        let (events_tx, events) = mpsc::channel();
        #[cfg(any(windows, target_os = "macos"))]
        let (tray, warning) = match create_tray(&wake, icon, &events_tx) {
            Ok(tray) => (Some(tray), None),
            Err(err) => (None, Some(format!("System tray unavailable: {err}"))),
        };
        #[cfg(not(any(windows, target_os = "macos")))]
        let warning = {
            let _ = (icon, events_tx);
            None
        };
        #[cfg(not(windows))]
        let _ = activate;
        #[cfg(windows)]
        let deadline = std::sync::Arc::new(std::sync::Mutex::new(None));
        #[cfg(windows)]
        let hotkeys_running = windows_events(
            wake.clone(),
            events_tx,
            activate.to_owned(),
            deadline.clone(),
        );
        #[cfg(target_os = "macos")]
        let (_hotkeys, warning) = match mac_hotkeys(&wake.context, events_tx) {
            Ok(manager) => (Some(manager), warning),
            Err(err) => (None, Some(format!("Global shortcuts unavailable: {err}"))),
        };
        (
            Self {
                events,
                wake,
                #[cfg(windows)]
                deadline,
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

    pub fn worker_wake(&self) -> impl Fn() + Send + 'static {
        let wake = self.wake.clone();
        move || wake.now()
    }

    pub fn set_deadline(&self, deadline: Option<Instant>) {
        #[cfg(windows)]
        if let Ok(mut scheduled) = self.deadline.lock() {
            *scheduled = deadline;
        }
        if let Some(deadline) = deadline {
            self.wake
                .context
                .request_repaint_after(deadline.saturating_duration_since(Instant::now()));
        }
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
    wake: &Wake,
    icon: &egui::IconData,
    events: &Sender<Action>,
) -> Result<tray_icon::TrayIcon, String> {
    use tray_icon::{
        menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
        Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
    };
    let menu = Menu::new();
    let open = MenuItem::new("Open MSPlus", true, None);
    let laptop = MenuItem::new("Switch to device shortcut 1", true, None);
    let pc = MenuItem::new("Switch to device shortcut 2", true, None);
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
    let (opener, tx) = (wake.clone(), events.clone());
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if let Some((_, action)) = actions.iter().find(|(id, _)| id == &event.id) {
            let _ = tx.send(*action);
            opener.now();
        }
    }));
    let (opener, tx) = (wake.clone(), events.clone());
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
            opener.now();
        }
    }));
    Ok(tray)
}

#[cfg(windows)]
fn windows_events(
    wake: Wake,
    events: Sender<Action>,
    activate: std::path::PathBuf,
    deadline: std::sync::Arc<std::sync::Mutex<Option<Instant>>>,
) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        thread,
        time::{Duration, Instant},
    };
    let running = Arc::new(AtomicBool::new(true));
    let keep_running = running.clone();
    thread::spawn(move || {
        let mut previous = None;
        let mut next_activation = Instant::now();
        while keep_running.load(Ordering::Relaxed) {
            let now = Instant::now();
            if let Ok(mut scheduled) = deadline.lock() {
                if scheduled.is_some_and(|due| now >= due) {
                    *scheduled = None;
                    if let Some(hwnd) = wake.hwnd {
                        crate::platform::wake_hidden_window(hwnd);
                    }
                }
            }
            if now >= next_activation {
                if activate.is_file() {
                    wake.now();
                }
                next_activation = now + Duration::from_millis(250);
            }
            let pressed = crate::platform::pressed_hotkey();
            if let Some(side) = pressed.filter(|_| pressed != previous) {
                if events.send(Action::Switch(side)).is_err() {
                    break;
                }
                wake.now();
            }
            previous = pressed;
            thread::sleep(Duration::from_millis(25));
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
