use crate::{
    config::Settings,
    ddc::{self, Command, Outcome},
    desktop::{Action, Desktop},
    model::{Computer, Monitor, MonitorSettings},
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

pub struct App {
    pub dry_run: bool,
    pub settings: Settings,
    pub screens: Vec<Screen>,
    pub textures: BTreeMap<String, egui::TextureHandle>,
    pub status: String,
    pub warning: Option<String>,
    pub busy: bool,
    pub editing: bool,
    pub draft: Settings,
    pub startup: bool,
    pub startup_draft: bool,
    pub confirm_test: Option<String>,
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
    queued_switch: Option<(Computer, bool)>,
    ignore_hands_off_until: Instant,
    minimized: bool,
    exiting: bool,
    testing: bool,
    inferred_home: Option<Computer>,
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
            status: "Detecting monitors…".into(),
            warning: warning.or(desktop_warning),
            busy: false,
            editing: false,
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
            inferred_home: None,
        };
        app.scan(true, false);
        app
    }

    fn submit(&mut self, command: Command) {
        if self.commands.send(command).is_ok() {
            self.busy = true;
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

    pub fn this_computer(&self) -> Computer {
        self.settings
            .this_computer
            .or(self.inferred_home)
            .unwrap_or(Computer::Laptop)
    }

    pub fn switch(&mut self, side: Computer, id: Option<&str>, hands_off: bool) {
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
                let settings = self.settings.monitors.get(&screen.monitor.id)?;
                Some((screen.monitor.id.clone(), settings.input(side)))
            })
            .collect();
        if targets.is_empty() {
            self.status = "No reachable monitor to switch".into();
            return;
        }
        let prefix = if hands_off {
            "Hands-off detected · "
        } else {
            ""
        };
        self.status = format!("{prefix}Switching to {}…", self.settings.label(side));
        self.submit(Command::Switch { side, targets });
    }

    pub fn start_test(&mut self, id: String) {
        if self.busy {
            return;
        }
        let Some(settings) = self.settings.monitors.get(&id) else {
            return;
        };
        let side = self.this_computer();
        let (home, away) = (settings.input(side), settings.input(side.other()));
        self.status = format!("Testing {}…", settings.name);
        self.submit(Command::Test { id, home, away });
        self.testing = self.busy;
    }

    pub fn begin_settings(&mut self) {
        self.draft = self.settings.clone();
        self.startup_draft = self.startup;
        self.editing = true;
    }

    pub fn save_settings(&mut self, startup: bool) {
        if self.draft.laptop_name.trim().is_empty() || self.draft.pc_name.trim().is_empty() {
            self.warning = Some("Enter a name for both computers.".into());
            return;
        }
        if self.draft.monitors.values().any(|monitor| {
            monitor.laptop == monitor.pc
                || monitor.laptop == 0
                || monitor.pc == 0
                || monitor.name.trim().is_empty()
        }) {
            self.warning = Some(
                "Give each monitor a name and two different input numbers between 1 and 255."
                    .into(),
            );
            return;
        }
        for (id, monitor) in &mut self.draft.monitors {
            if self
                .settings
                .monitors
                .get(id)
                .is_some_and(|old| (old.pc, old.laptop) != (monitor.pc, monitor.laptop))
            {
                monitor.can_return = None;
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
        let usb_changed = self.settings.this_computer != self.draft.this_computer
            || self.settings.follow_usb != self.draft.follow_usb;
        if usb_changed {
            self.usb.reset_presence();
        }
        if self.settings.web_photos != self.draft.web_photos {
            self.attempted_photos.clear();
        }
        let learn = self.draft.follow_usb && self.draft.usb_ids.is_empty();
        self.settings = self.draft.clone();
        self.editing = false;
        self.warning = None;
        self.status = "Settings saved".into();
        if learn {
            self.learn_usb();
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
            && (self.desktop.has_tray() || self.testing)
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
                Action::Switch(side) => self.switch(side, None, false),
                Action::Exit => self.exit(ctx),
            }
        }
        while let Ok(outcome) = self.outcomes.try_recv() {
            self.busy = false;
            self.handle_outcome(outcome, now);
        }
        if !self.busy {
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
            } => match monitors {
                Ok(monitors) => self.update_screens(monitors, manual, reset, now),
                Err(err) => {
                    self.status = format!("Could not detect monitors: {err}");
                }
            },
            Outcome::Switch { side, results } => {
                self.ignore_hands_off_until = now + Duration::from_secs(7);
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
                                .is_some_and(|settings| settings.input(side) != input)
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
        }
    }

    fn update_screens(&mut self, monitors: Vec<Monitor>, manual: bool, reset: bool, now: Instant) {
        if self.inferred_home.is_none() {
            self.inferred_home = monitors
                .iter()
                .filter_map(|monitor| monitor.connection)
                .max_by_key(|&side| side == Computer::Pc);
        }
        let mut new_settings = false;
        let mut hands_off = Vec::new();
        let mut old: Vec<_> = std::mem::take(&mut self.screens);
        for monitor in monitors {
            if reset && monitor.current.is_ok() {
                let settings = MonitorSettings::detect(&monitor);
                self.settings
                    .monitors
                    .insert(monitor.id.clone(), settings.clone());
                self.draft.monitors.insert(monitor.id.clone(), settings);
                new_settings = true;
            } else if !self.settings.monitors.contains_key(&monitor.id) {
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
            if let Some(index) = old
                .iter()
                .position(|screen| screen.monitor.id == monitor.id)
            {
                let previous = old.remove(index);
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
        self.screens.extend(old.into_iter().map(|screen| Screen {
            reachable: false,
            ..screen
        }));
        self.screens
            .sort_by_key(|screen| (screen.monitor.x, screen.monitor.id.clone()));
        if manual {
            self.status = if reachable == 0 {
                "This computer sees no external monitor.".into()
            } else if unanswered != 0 {
                format!("{unanswered} monitor(s) do not answer. Check that DDC/CI is enabled.")
            } else if reset {
                "Monitors detected and settings refreshed.".into()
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
                Ok(ids) => {
                    match self
                        .usb
                        .sample(now, ids, &self.settings.usb_ids, self.this_computer())
                    {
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
                        Some(Activity::Moved { side, arrived }) => {
                            if self.settings.follow_usb {
                                self.switch(side, None, true);
                            } else {
                                self.status = format!(
                                    "Hands-off detected · USB switch {}",
                                    if arrived { "arrived" } else { "disconnected" }
                                );
                            }
                        }
                        None => {}
                    }
                }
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
        if self.testing {
            self.warning = Some("Wait for the return test to finish before exiting.".into());
            return;
        }
        self.exiting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.tick(ctx, Instant::now());
        ui::show(self, ctx);
        let mut next = (!self.busy).then_some(self.next_scan);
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
