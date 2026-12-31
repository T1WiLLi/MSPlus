use crate::{
    config::Settings,
    ddc::{self, Command, LayoutOperation, Outcome},
    desktop::{Action, Desktop},
    model::{
        is_live_layout, layout_matches, validate_layout, DesktopDisplay, DeviceId, Monitor,
        MonitorSettings, Placement,
    },
    photos::{self, PhotoRequest, PhotoResult},
    platform, ui,
    usb::{self, Activity, UsbSwitch},
    Options,
};
use eframe::egui;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::mpsc::{Receiver, Sender},
    time::{Duration, Instant},
};

pub struct Screen {
    pub monitor: Monitor,
    pub reachable: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Page {
    #[default]
    Desk,
    Settings,
}

pub struct LayoutPreview {
    pub before: Vec<Placement>,
    pub requested: Vec<Placement>,
    pub deadline: Option<Instant>,
}

pub struct App {
    pub dry_run: bool,
    pub settings: Settings,
    pub screens: Vec<Screen>,
    pub textures: BTreeMap<String, egui::TextureHandle>,
    pub screen_uv: BTreeMap<String, [[f32; 2]; 4]>,
    pub status: String,
    pub warning: Option<String>,
    pub busy: bool,
    pub foreground_work: bool,
    pub page: Page,
    pub displays: Vec<DesktopDisplay>,
    pub arrangement: Vec<Placement>,
    pub primary_display: Option<String>,
    pub layout_preview: Option<LayoutPreview>,
    pub desktop_error: Option<String>,
    pub draft: Settings,
    pub startup: bool,
    pub startup_draft: bool,
    pub confirm_test: Option<(String, DeviceId)>,
    pub usb_learning: bool,
    desktop: Desktop,
    settings_path: PathBuf,
    activate: PathBuf,
    commands: Sender<Command>,
    outcomes: Receiver<Outcome>,
    usb_request: Sender<()>,
    usb_reply: Receiver<Result<platform::UsbDevices, String>>,
    usb_pending: bool,
    usb: UsbSwitch,
    attempted_photos: BTreeSet<String>,
    photo_index: BTreeMap<String, usize>,
    photo_request: Sender<PhotoRequest>,
    photo_reply: Receiver<PhotoResult>,
    photo_pending: Option<(String, bool)>,
    next_scan: Instant,
    next_usb: Instant,
    queued_switch: Option<(DeviceId, bool)>,
    ignore_hands_off_until: Instant,
    minimized: bool,
    exiting: bool,
    testing: bool,
    last_topology: Option<Vec<Placement>>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        options: Options,
        icon: egui::IconData,
        activate: PathBuf,
        settings_path: PathBuf,
        settings: Settings,
        warning: Option<String>,
    ) -> Self {
        ui::install_style(&cc.egui_ctx);
        let (desktop, desktop_warning) = Desktop::new(cc, &icon, &activate);
        let (commands, outcomes) = ddc::worker(options.dry_run, desktop.worker_wake());
        let (usb_request, usb_reply) = usb::worker(desktop.worker_wake());
        let folder = settings_path
            .parent()
            .expect("settings path must have a parent");
        let legacy_photos = options
            .legacy
            .as_deref()
            .and_then(|legacy| legacy.parent())
            .map(|folder| folder.join("images"));
        let (photo_request, photo_reply) =
            photos::worker(folder.join("images"), legacy_photos, desktop.worker_wake());
        let now = Instant::now();
        let startup = !options.dry_run && platform::startup_enabled();
        let mut app = Self {
            dry_run: options.dry_run,
            draft: settings.clone(),
            settings,
            screens: Vec::new(),
            textures: BTreeMap::new(),
            screen_uv: BTreeMap::new(),
            status: "Detecting monitors…".into(),
            warning: warning.or(desktop_warning),
            busy: false,
            foreground_work: false,
            page: Page::Desk,
            displays: Vec::new(),
            arrangement: Vec::new(),
            primary_display: None,
            layout_preview: None,
            desktop_error: None,
            startup,
            startup_draft: startup,
            confirm_test: None,
            usb_learning: false,
            desktop,
            settings_path,
            activate,
            commands,
            outcomes,
            usb_request,
            usb_reply,
            usb_pending: false,
            usb: UsbSwitch::default(),
            attempted_photos: BTreeSet::new(),
            photo_index: BTreeMap::new(),
            photo_request,
            photo_reply,
            photo_pending: None,
            next_scan: now,
            next_usb: now,
            queued_switch: None,
            ignore_hands_off_until: now,
            minimized: options.minimized,
            exiting: false,
            testing: false,
            last_topology: None,
        };
        app.scan(true, false);
        app
    }

    fn submit(&mut self, command: Command) {
        let foreground_work = !matches!(&command, Command::Scan { manual: false, .. });
        if self.commands.send(command).is_ok() {
            self.busy = true;
            self.foreground_work = foreground_work;
        } else {
            self.warning = Some("Monitor worker stopped. Restart MSPlus.".into());
        }
    }

    pub fn scan(&mut self, manual: bool, reset: bool) {
        if self.busy {
            return;
        }
        let known = if manual || reset {
            BTreeSet::new()
        } else {
            self.settings.monitors.keys().cloned().collect()
        };
        if manual {
            self.status = "Detecting monitors…".into();
        }
        self.submit(Command::Scan {
            known,
            manual,
            reset,
        });
    }

    pub fn this_computer(&self) -> Option<DeviceId> {
        self.settings.local
    }

    pub fn desktop_has(&self, monitor: &Monitor) -> bool {
        self.displays
            .iter()
            .any(|display| display.position.id == monitor.desktop_id)
    }

    pub fn active_source(&self, screen: &Screen) -> Option<DeviceId> {
        let current = screen.monitor.current.as_ref().ok().copied()?;
        self.settings.monitors.get(&screen.monitor.id)?.active(
            current,
            self.this_computer(),
            screen.reachable && self.desktop_has(&screen.monitor),
        )
    }

    pub fn switch(&mut self, side: DeviceId, id: Option<&str>, hands_off: bool) {
        if !self.settings.devices.iter().any(|source| source.id == side)
            || self.layout_preview.is_some()
        {
            return;
        }
        if self.busy {
            if id.is_none() {
                self.queued_switch = Some((side, hands_off));
            }
            return;
        }
        let targets: Vec<_> = self
            .screens
            .iter()
            .filter(|screen| screen.reachable && id.is_none_or(|id| screen.monitor.id == id))
            .filter_map(|screen| {
                Some((
                    screen.monitor.id.clone(),
                    self.settings
                        .monitors
                        .get(&screen.monitor.id)?
                        .input(side)?,
                ))
            })
            .collect();
        if targets.is_empty() {
            self.status = "No reachable display has a binding for that device.".into();
            return;
        }
        let prefix = if hands_off { "USB switch · " } else { "" };
        self.status = format!("{prefix}Switching to {}…", self.settings.label(side));
        self.submit(Command::Switch { side, targets });
    }

    pub fn start_test(&mut self, id: String, away: DeviceId) {
        if self.busy || self.layout_preview.is_some() {
            return;
        }
        let Some(settings) = self.settings.monitors.get(&id) else {
            return;
        };
        let Some((home, away)) = self
            .this_computer()
            .and_then(|home| settings.input(home))
            .zip(settings.input(away))
        else {
            self.warning = Some("Bind this display to both devices before testing.".into());
            return;
        };
        self.status = format!("Testing {}…", settings.name);
        self.submit(Command::Test { id, home, away });
        self.testing = self.busy;
    }

    pub fn open_page(&mut self, page: Page) {
        if self.page == page || self.layout_preview.is_some() {
            return;
        }
        self.page = page;
    }

    pub fn save_settings(&mut self, startup: bool) {
        let valid_device = |candidate| {
            self.draft
                .devices
                .iter()
                .any(|source| source.id == candidate)
        };
        if self.draft.devices.is_empty()
            || self
                .draft
                .devices
                .iter()
                .any(|source| source.name.trim().is_empty())
            || self.draft.local.is_none_or(|id| !valid_device(id))
        {
            self.warning = Some("Name your devices and select which one is this computer.".into());
            return;
        }
        let mut names = BTreeSet::new();
        if self
            .draft
            .devices
            .iter()
            .any(|source| !names.insert(source.name.trim().to_lowercase()))
        {
            self.warning = Some("Give each device a distinct name.".into());
            return;
        }
        if self.draft.follow_usb
            && self
                .draft
                .usb_destination
                .is_none_or(|id| !valid_device(id) || Some(id) == self.draft.local)
        {
            self.warning =
                Some("Select the device that should take over when the USB switch leaves.".into());
            return;
        }
        for (id, monitor) in &mut self.draft.monitors {
            let mut inputs = BTreeSet::new();
            if monitor.name.trim().is_empty()
                || monitor
                    .bindings
                    .values()
                    .any(|&input| input == 0 || !inputs.insert(input))
            {
                self.warning = Some(format!(
                    "{} needs a name and a distinct port number for each device.",
                    monitor.name
                ));
                return;
            }
            if self
                .settings
                .monitors
                .get(id)
                .is_some_and(|old| old.bindings != monitor.bindings)
            {
                monitor.can_return = None;
            }
            if monitor.learned_local.is_some_and(|(local, input)| {
                Some(local) != self.draft.local || monitor.input(local) != Some(input)
            }) {
                monitor.learned_local = None;
            }
        }
        if !self.dry_run && self.startup != startup {
            if let Err(err) = platform::set_startup(startup) {
                self.warning = Some(format!("Could not update Start at login: {err}"));
                return;
            }
            self.startup = startup;
        }
        if let Err(err) = self.draft.save(&self.settings_path) {
            self.warning = Some(format!("Could not save settings: {err}"));
            return;
        }
        if self.settings.local != self.draft.local
            || self.settings.follow_usb != self.draft.follow_usb
            || self.settings.usb_destination != self.draft.usb_destination
        {
            self.usb.reset_presence();
        }
        if self.settings.web_photos != self.draft.web_photos {
            self.attempted_photos.clear();
        }
        let learn = self.draft.follow_usb && self.draft.usb_ids.is_empty();
        self.settings = self.draft.clone();
        self.warning = None;
        self.status = "Settings saved.".into();
        if learn {
            self.learn_usb();
        }
    }

    pub fn reload_arrangement(&mut self) {
        self.set_arrangement(
            self.displays
                .iter()
                .map(|display| display.position.clone())
                .collect(),
        );
    }

    fn set_arrangement(&mut self, positions: Vec<Placement>) {
        self.primary_display = positions
            .iter()
            .find(|p| p.x == 0 && p.y == 0)
            .or_else(|| positions.first())
            .map(|p| p.id.clone());
        self.arrangement = positions;
    }

    pub fn normalized_arrangement(&self) -> Vec<Placement> {
        let origin = self
            .arrangement
            .iter()
            .find(|p| self.primary_display.as_ref() == Some(&p.id))
            .map_or((0, 0), |p| (p.x, p.y));
        self.arrangement
            .iter()
            .map(|p| Placement {
                x: p.x.saturating_sub(origin.0),
                y: p.y.saturating_sub(origin.1),
                ..p.clone()
            })
            .collect()
    }

    pub fn preview_arrangement(&mut self) {
        if self.busy || self.layout_preview.is_some() {
            return;
        }
        if !layout_matches(&self.arrangement, &self.displays) {
            self.warning = Some(
                "The display set has changed or is mirrored. Reload the live arrangement.".into(),
            );
            return;
        }
        let requested = self.normalized_arrangement();
        if let Err(err) = validate_layout(&requested) {
            self.warning = Some(err);
            return;
        }
        if self.dry_run {
            self.status = "Dry run · arrangement validated.".into();
            return;
        }
        let before = self
            .displays
            .iter()
            .map(|display| display.position.clone())
            .collect();
        self.layout_preview = Some(LayoutPreview {
            before,
            requested: requested.clone(),
            deadline: None,
        });
        self.warning = None;
        self.status = "Applying a temporary arrangement…".into();
        self.submit(Command::Layout {
            positions: requested,
            persist: false,
            operation: LayoutOperation::Preview,
        });
        if !self.busy {
            self.layout_preview = None;
        }
    }

    pub fn finish_arrangement(&mut self, keep: bool) {
        if self.busy {
            return;
        }
        let Some(preview) = &self.layout_preview else {
            return;
        };
        let (positions, operation) = if keep {
            (preview.requested.clone(), LayoutOperation::Keep)
        } else {
            (preview.before.clone(), LayoutOperation::Revert)
        };
        self.submit(Command::Layout {
            positions,
            persist: keep,
            operation,
        });
    }

    pub fn load_saved_arrangement(&mut self, device: DeviceId, name: Option<&str>) {
        let saved = match name {
            Some(name) => self
                .settings
                .presets
                .get(&device)
                .and_then(|presets| presets.get(name)),
            None => self.settings.layouts.get(&device),
        };
        if let Some(saved) = saved.cloned() {
            let mut positions = saved;
            for p in &mut positions {
                if p.rotation.is_none() {
                    p.rotation = self
                        .displays
                        .iter()
                        .find(|display| {
                            display.position.id == p.id
                                && (display.position.width, display.position.height)
                                    == (p.width, p.height)
                        })
                        .and_then(|display| display.position.rotation);
                }
            }
            self.set_arrangement(positions);
            self.warning = None;
            self.status = format!(
                "Loaded {} for {}.",
                name.unwrap_or("last applied layout"),
                self.settings.label(device)
            );
        }
    }

    pub fn save_layout_preset(&mut self, device: DeviceId, name: &str) -> bool {
        let positions = self.normalized_arrangement();
        if let Err(err) = validate_layout(&positions) {
            self.warning = Some(err);
            return false;
        }
        let name = name.trim();
        if name.is_empty()
            || !self
                .settings
                .devices
                .iter()
                .any(|source| source.id == device)
        {
            return false;
        }
        let mut settings = self.settings.clone();
        settings
            .presets
            .entry(device)
            .or_default()
            .insert(name.into(), positions.clone());
        if let Err(err) = settings.save(&self.settings_path) {
            self.warning = Some(format!("Could not save preset: {err}"));
            return false;
        }
        self.settings = settings;
        self.draft
            .presets
            .entry(device)
            .or_default()
            .insert(name.into(), positions);
        self.warning = None;
        self.status = format!("Saved {} for {}.", name, self.settings.label(device));
        true
    }

    pub fn auto_configure(&mut self) {
        if self.settings.local.is_none() {
            self.warning = Some("Select this computer in Settings before auto-configuring.".into());
        } else {
            self.scan(true, true);
        }
    }

    pub fn learn_usb(&mut self) {
        self.usb.learn();
        self.usb_learning = true;
        self.status = "Press the button on your USB switch now…".into();
    }

    pub fn next_photo(&mut self, model: &str) {
        if !self.settings.web_photos || self.dry_run {
            self.warning = Some("Save the settings with web photos enabled first.".into());
            return;
        }
        if self.photo_pending.is_none() {
            let index = self.photo_index.entry(model.to_owned()).or_insert(0);
            *index += 1;
            let index = *index;
            self.queue_photo(model.to_owned(), index, true);
        }
    }

    fn queue_photo(&mut self, model: String, index: usize, requested: bool) {
        if self
            .photo_request
            .send(PhotoRequest {
                model: model.clone(),
                index,
                allow_web: self.settings.web_photos && !self.dry_run,
            })
            .is_ok()
        {
            self.attempted_photos.insert(model.clone());
            self.photo_pending = Some((model, requested));
        }
    }

    fn tick(&mut self, ctx: &egui::Context, now: Instant) {
        if self.minimized {
            self.minimized = false;
            if self.desktop.has_tray() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
        }
        if ctx.input(|input| input.viewport().close_requested())
            && !self.exiting
            && (self.desktop.has_tray() || self.testing || self.layout_preview.is_some())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.desktop.has_tray() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
        }
        if fs::remove_file(&self.activate).is_ok() {
            show_window(ctx);
        }
        while let Ok(action) = self.desktop.events.try_recv() {
            match action {
                Action::Open => show_window(ctx),
                Action::Switch(side) => {
                    if let Some(id) = self.settings.shortcuts[side.slot()] {
                        self.switch(id, None, false);
                    }
                }
                Action::Exit => self.exit(ctx),
            }
        }
        while let Ok(outcome) = self.outcomes.try_recv() {
            self.busy = false;
            self.foreground_work = false;
            self.handle_outcome(outcome, now);
        }
        if !self.busy
            && self
                .layout_preview
                .as_ref()
                .and_then(|preview| preview.deadline)
                .is_some_and(|deadline| now >= deadline)
        {
            self.finish_arrangement(false);
        }
        if !self.busy && self.layout_preview.is_none() {
            if let Some((side, hands_off)) = self.queued_switch.take() {
                self.switch(side, None, hands_off);
            } else if now >= self.next_scan {
                self.scan(false, false);
            }
        }
        self.tick_usb(now);
        self.tick_photos(ctx);
    }

    fn handle_outcome(&mut self, outcome: Outcome, now: Instant) {
        self.next_scan = now + Duration::from_secs(5);
        match outcome {
            Outcome::Scan {
                manual,
                reset,
                monitors,
                desktop,
            } => {
                match desktop {
                    Ok(desktop) => {
                        let follow_live = self.arrangement.is_empty()
                            || is_live_layout(&self.normalized_arrangement(), &self.displays);
                        self.desktop_error = None;
                        self.displays = desktop;
                        if follow_live {
                            self.reload_arrangement();
                        }
                    }
                    Err(err) => {
                        self.desktop_error = Some(err);
                        self.displays.clear();
                    }
                }
                match monitors {
                    Ok(monitors) => self.update_screens(monitors, manual, reset, now),
                    Err(err) => {
                        self.status = format!("Could not detect monitors: {err}");
                    }
                }
                self.maybe_restore_layout();
            }
            Outcome::Switch { side, results } => {
                self.ignore_hands_off_until = now + Duration::from_secs(7);
                if !self.dry_run
                    && Some(side) == self.settings.local
                    && results.iter().any(|result| result.result.is_ok())
                {
                    self.last_topology = None;
                }
                let mut details = Vec::new();
                let total = results.len();
                for entry in results {
                    let Some(screen) = self
                        .screens
                        .iter_mut()
                        .find(|screen| screen.monitor.id == entry.id)
                    else {
                        continue;
                    };
                    let name = self
                        .settings
                        .monitors
                        .get(&entry.id)
                        .map_or(&screen.monitor.name, |settings| &settings.name);
                    match entry.result {
                        Ok(Some(input)) => {
                            screen.monitor.current = Ok(input);
                            if self
                                .settings
                                .monitors
                                .get(&entry.id)
                                .is_some_and(|settings| settings.input(side) != Some(input))
                            {
                                details.push(format!("{name}: still reports input {input}"));
                            }
                        }
                        Ok(None) if !self.dry_run => {
                            details.push(format!("{name}: sent, input could not be confirmed"))
                        }
                        Ok(None) => {}
                        Err(err) => details.push(format!("{name}: {err}")),
                    }
                }
                let label = self.settings.label(side);
                self.status = if self.dry_run {
                    format!("Dry run · {label} · {total} monitor(s) · no command sent")
                } else if details.is_empty() {
                    format!("{label} · {total} monitor(s) switched")
                } else {
                    format!("{label} · {}", details.join(" · "))
                };
            }
            Outcome::Test { id, result } => {
                self.testing = false;
                self.ignore_hands_off_until = now + Duration::from_secs(7);
                match result {
                    Ok(can_return) => {
                        if let Some(settings) = self.settings.monitors.get_mut(&id) {
                            settings.can_return = Some(can_return);
                        }
                        if let Some(settings) = self.draft.monitors.get_mut(&id) {
                            settings.can_return = Some(can_return);
                        }
                        self.persist();
                        self.status = if can_return {
                            "Return test passed".into()
                        } else {
                            "Use the monitor’s Input Source menu to return".into()
                        };
                    }
                    Err(error) => {
                        self.status = format!("Return test · {error}");
                    }
                }
            }
            Outcome::Layout { operation, result } => self.layout_outcome(operation, result, now),
        }
    }

    fn maybe_restore_layout(&mut self) {
        let mut topology: Vec<_> = self
            .displays
            .iter()
            .map(|display| Placement {
                x: 0,
                y: 0,
                width: display.position.width.min(display.position.height),
                height: display.position.width.max(display.position.height),
                rotation: None,
                ..display.position.clone()
            })
            .collect();
        topology.sort_by(|a, b| a.id.cmp(&b.id));
        if self.last_topology.as_ref() == Some(&topology) {
            return;
        }
        self.last_topology = Some(topology);
        if !self.settings.restore_layout
            || self.dry_run
            || self.layout_preview.is_some()
            || self.busy
        {
            return;
        }
        if let Some(positions) = self
            .settings
            .local
            .and_then(|id| self.settings.layouts.get(&id))
        {
            if layout_matches(positions, &self.displays)
                && !is_live_layout(positions, &self.displays)
            {
                self.submit(Command::Layout {
                    positions: positions.clone(),
                    persist: false,
                    operation: LayoutOperation::Restore,
                });
            }
        }
    }

    fn layout_outcome(
        &mut self,
        operation: LayoutOperation,
        result: Result<(), String>,
        now: Instant,
    ) {
        if let Err(err) = result {
            self.warning = Some(format!("Could not change the arrangement: {err}"));
            if operation != LayoutOperation::Keep {
                self.layout_preview = None;
            }
            self.next_scan = now;
            return;
        }
        match operation {
            LayoutOperation::Preview => {
                if let Some(preview) = &mut self.layout_preview {
                    preview.deadline = Some(now + Duration::from_secs(15));
                }
                self.status = "Temporary arrangement applied.".into();
            }
            LayoutOperation::Keep => {
                if let Some(preview) = self.layout_preview.take() {
                    if let Some(local) = self.settings.local {
                        self.settings
                            .layouts
                            .insert(local, preview.requested.clone());
                        self.draft.layouts.insert(local, preview.requested.clone());
                        self.persist();
                    }
                    self.record_live_layout(&preview.requested);
                }
                self.status = "Arrangement saved for this computer.".into();
            }
            LayoutOperation::Revert => {
                if let Some(preview) = self.layout_preview.take() {
                    self.record_live_layout(&preview.before);
                }
                self.status = "Previous arrangement restored.".into();
            }
            LayoutOperation::Restore => self.status = "Saved arrangement restored.".into(),
        }
        self.next_scan = now;
    }

    fn record_live_layout(&mut self, positions: &[Placement]) {
        for display in &mut self.displays {
            if let Some(position) = positions.iter().find(|p| p.id == display.position.id) {
                display.position = position.clone();
                display.primary = position.x == 0 && position.y == 0;
            }
        }
        self.reload_arrangement();
    }

    fn update_screens(&mut self, monitors: Vec<Monitor>, manual: bool, reset: bool, now: Instant) {
        let mut new_settings = false;
        let mut mapped = 0;
        let mut local_input_returned = false;
        let initial = self.screens.is_empty();
        let mut hands_off = Vec::new();
        let mut old: Vec<_> = std::mem::take(&mut self.screens);
        for monitor in monitors {
            let new_screen = !self.settings.monitors.contains_key(&monitor.id);
            if new_screen {
                let matching: Vec<_> = self
                    .settings
                    .monitors
                    .iter()
                    .filter(|(_, saved)| {
                        !monitor.serial.is_empty()
                            && !matches!(monitor.serial.as_str(), "0" | "00000000")
                            && saved.serial == monitor.serial
                    })
                    .collect();
                let settings = if let [(_, settings)] = matching.as_slice() {
                    (*settings).clone()
                } else {
                    MonitorSettings::detect(&monitor)
                };
                self.settings
                    .monitors
                    .insert(monitor.id.clone(), settings.clone());
                self.draft.monitors.insert(monitor.id.clone(), settings);
                new_settings = true;
            } else if !monitor.inputs.is_empty() {
                if let Some(settings) = self.settings.monitors.get_mut(&monitor.id) {
                    if settings.inputs != monitor.inputs {
                        settings.inputs.clone_from(&monitor.inputs);
                        if let Some(draft) = self.draft.monitors.get_mut(&monitor.id) {
                            draft.inputs.clone_from(&monitor.inputs);
                        }
                        new_settings = true;
                    }
                }
            }
            let desktop_active = self.desktop_has(&monitor);
            if let (Some(local), Ok(&input)) = (self.settings.local, monitor.current.as_ref()) {
                if desktop_active && input != 0 {
                    if let Some(settings) = self.settings.monitors.get_mut(&monitor.id) {
                        if reset || ((initial || new_screen) && settings.learned_local.is_none()) {
                            mapped += 1;
                            if settings.learn(local, input) {
                                self.draft
                                    .monitors
                                    .entry(monitor.id.clone())
                                    .or_insert_with(|| settings.clone())
                                    .learn(local, input);
                                new_settings = true;
                            }
                        }
                    }
                }
            }
            if let Some(index) = old
                .iter()
                .position(|screen| screen.monitor.id == monitor.id)
            {
                let previous = old.remove(index);
                if desktop_active && previous.monitor.current != monitor.current {
                    local_input_returned |= self
                        .settings
                        .monitors
                        .get(&monitor.id)
                        .and_then(|settings| settings.learned_local)
                        .is_some_and(|(device, input)| {
                            Some(device) == self.settings.local
                                && monitor.current.as_ref().ok() == Some(&input)
                        });
                }
                if now >= self.ignore_hands_off_until
                    && previous.reachable
                    && previous.monitor.current.is_ok()
                    && monitor.current.is_ok()
                    && previous.monitor.current != monitor.current
                {
                    hands_off.push(monitor.name.clone());
                }
            }
            self.screens.push(Screen {
                monitor,
                reachable: true,
            });
        }
        let reachable = self.screens.len();
        let unanswered = self
            .screens
            .iter()
            .filter(|screen| screen.monitor.current.is_err())
            .count();
        for screen in old {
            if self
                .screens
                .iter()
                .any(|new| new.monitor.desktop_id == screen.monitor.desktop_id)
            {
                continue;
            }
            if self
                .displays
                .iter()
                .any(|display| display.position.id == screen.monitor.desktop_id)
            {
                self.screens.push(Screen {
                    monitor: Monitor {
                        current: Err("DDC/CI unavailable".into()),
                        ..screen.monitor
                    },
                    reachable: false,
                });
            } else if !screen.monitor.id.starts_with("OS:") {
                self.screens.push(Screen {
                    reachable: false,
                    ..screen
                });
            }
        }
        for display in &self.displays {
            if self
                .screens
                .iter()
                .any(|screen| screen.monitor.desktop_id == display.position.id)
            {
                continue;
            }
            self.screens.push(Screen {
                monitor: Monitor {
                    id: format!("OS:{}", display.position.id),
                    desktop_id: display.position.id.clone(),
                    name: display.name.clone(),
                    model: display.name.clone(),
                    serial: String::new(),
                    x: display.position.x,
                    current: Err("DDC/CI unavailable".into()),
                    inputs: Vec::new(),
                },
                reachable: false,
            });
        }
        self.screens
            .sort_by_key(|screen| (screen.monitor.x, screen.monitor.id.clone()));
        if local_input_returned {
            self.last_topology = None;
        }
        if manual {
            self.status = if reset {
                format!(
                    "Auto-configure verified {mapped} local input(s) for {}.",
                    self.settings
                        .local
                        .map(|id| self.settings.label(id))
                        .unwrap_or("this computer")
                )
            } else if reachable == 0 {
                "This computer sees no external monitor.".into()
            } else if unanswered != 0 {
                format!("{unanswered} monitor(s) do not answer. Check that DDC/CI is enabled.")
            } else if self.settings.follow_usb {
                "Ready. The monitors follow the USB switch.".into()
            } else {
                "Ready".into()
            };
        } else if !hands_off.is_empty() {
            self.status = format!("Hands-off detected · {}", hands_off.join(", "));
        }
        if new_settings || !self.settings_path.exists() {
            self.persist();
        }
    }

    fn persist(&mut self) {
        if let Err(err) = self.settings.save(&self.settings_path) {
            self.warning = Some(format!("Could not save settings: {err}"));
        }
    }

    fn tick_usb(&mut self, now: Instant) {
        if let Ok(result) = self.usb_reply.try_recv() {
            self.usb_pending = false;
            match result {
                Ok(ids) => match self.usb.sample(now, ids, &self.settings.usb_ids) {
                    Some(Activity::Learned(ids)) => {
                        self.status = format!("USB switch learned · {} device(s)", ids.len());
                        self.settings.usb_ids = ids.clone();
                        self.draft.usb_ids = ids;
                        self.settings.follow_usb = true;
                        self.draft.follow_usb = true;
                        self.persist();
                    }
                    Some(Activity::TimedOut) => {
                        self.status = "No USB switch change seen in 30 seconds".into();
                    }
                    Some(Activity::Moved { arrived }) => {
                        if self.settings.follow_usb {
                            let target = if arrived {
                                self.settings.local
                            } else {
                                self.settings.usb_destination
                            };
                            if let Some(target) = target {
                                self.switch(target, None, true);
                            }
                        } else {
                            self.status = format!(
                                "Hands-off detected · USB switch {}",
                                if arrived { "arrived" } else { "disconnected" }
                            );
                        }
                    }
                    None => {}
                },
                Err(err) => {
                    self.usb.reset_presence();
                    if self.usb.learning() {
                        self.usb = UsbSwitch::default();
                        self.warning = Some(format!("Could not learn the USB switch: {err}"));
                    }
                }
            }
            self.usb_learning = self.usb.learning();
        }
        if !self.usb_pending
            && now >= self.next_usb
            && (self.usb.learning() || !self.settings.usb_ids.is_empty())
        {
            self.next_usb = now + Duration::from_millis(500);
            self.usb_pending = self.usb_request.send(()).is_ok();
        }
    }

    fn tick_photos(&mut self, ctx: &egui::Context) {
        if let Ok(photo) = self.photo_reply.try_recv() {
            let requested = self
                .photo_pending
                .take()
                .is_some_and(|(_, requested)| requested);
            match photo.image {
                Ok(image) => {
                    self.screen_uv
                        .insert(photo.model.clone(), photos::screen_uv(&image));
                    let pixels = egui::ColorImage::from_rgba_unmultiplied(
                        [image.width() as usize, image.height() as usize],
                        image.as_raw(),
                    );
                    let texture =
                        ctx.load_texture(&photo.model, pixels, egui::TextureOptions::LINEAR);
                    self.textures.insert(photo.model, texture);
                }
                Err(err) if requested => {
                    self.warning = Some(format!("No replacement photo found: {err}"));
                }
                Err(_) => {}
            }
        }
        if self.photo_pending.is_none() {
            if let Some(screen) = self.screens.iter().find(|screen| {
                screen.reachable && !self.attempted_photos.contains(&screen.monitor.model)
            }) {
                self.queue_photo(screen.monitor.model.clone(), 0, false);
            }
        }
    }

    pub fn exit(&mut self, ctx: &egui::Context) {
        if self.layout_preview.is_some() {
            self.warning = Some("Keep or revert the display arrangement before exiting.".into());
            show_window(ctx);
            return;
        }
        if self.testing {
            self.warning = Some("Wait for the return test to finish before exiting.".into());
            return;
        }
        self.exiting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub fn close_window(&mut self, ctx: &egui::Context) {
        if self.layout_preview.is_some() || self.testing || !self.desktop.has_tray() {
            self.exit(ctx);
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.tick(ctx, Instant::now());
        ui::show(self, ctx);
        let mut next = if self.busy {
            None
        } else if let Some(preview) = &self.layout_preview {
            preview.deadline
        } else {
            Some(self.next_scan)
        };
        if !self.usb_pending && (self.usb.learning() || !self.settings.usb_ids.is_empty()) {
            next = Some(next.map_or(self.next_usb, |scan| scan.min(self.next_usb)));
        }
        self.desktop.set_deadline(next);
    }
}

fn show_window(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
}
