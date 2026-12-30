use crate::{
    app::App,
    model::{input_name, Computer},
    platform,
};
use eframe::egui::{self, pos2, vec2, Color32, Rect, RichText, Sense, Stroke, StrokeKind};

const BACKGROUND: Color32 = Color32::from_rgb(15, 20, 29);
const SURFACE: Color32 = Color32::from_rgb(24, 33, 47);
const BORDER: Color32 = Color32::from_rgb(55, 69, 90);
const TEXT: Color32 = Color32::from_rgb(234, 241, 250);
const MUTED: Color32 = Color32::from_rgb(169, 184, 206);
const LAPTOP: Color32 = Color32::from_rgb(99, 219, 199);
const PC: Color32 = Color32::from_rgb(132, 175, 255);
const AMBER: Color32 = Color32::from_rgb(246, 189, 114);

pub fn install_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = SURFACE;
    visuals.override_text_color = Some(TEXT);
    visuals.faint_bg_color = SURFACE;
    visuals.selection.bg_fill = Color32::from_rgb(42, 77, 104);
    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = vec2(12.0, 10.0);
        style.spacing.button_padding = vec2(14.0, 8.0);
    });
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(BACKGROUND)
                .inner_margin(egui::Margin::same(24)),
        )
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("MSPlus").size(28.0).strong());
                if app.dry_run {
                    ui.label(RichText::new("Dry run").color(AMBER));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(if app.editing { "Back" } else { "Settings" })
                        .clicked()
                    {
                        if app.editing {
                            app.editing = false;
                        } else {
                            app.begin_settings();
                        }
                    }
                    if ui
                        .add_enabled(!app.busy, egui::Button::new("Refresh"))
                        .clicked()
                    {
                        app.scan(true, false);
                    }
                });
            });
            ui.separator();
            if let Some(warning) = app.warning.clone() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(warning).color(AMBER));
                    if ui.small_button("Dismiss").clicked() {
                        app.warning = None;
                    }
                });
            }
            if app.editing {
                settings(app, ui);
            } else {
                desk(app, ui);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if app.busy {
                    ui.spinner();
                }
                ui.label(RichText::new(&app.status).color(MUTED));
                if app.usb_learning {
                    ui.label(RichText::new("Learning USB switch").color(AMBER));
                }
            });
        });
    if let Some(id) = app.confirm_test.clone() {
        let mut accepted = false;
        let mut dismissed = false;
        egui::Window::new("Test one monitor")
            .collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_max_width(380.0);
                ui.label("This switches the selected monitor away, then tries to bring it back. It may go black.");
                ui.label("To return manually, use the monitor’s button or joystick, open Input Source, and select this computer’s input.");
                ui.horizontal(|ui| {
                    accepted = ui.add_enabled(!app.busy, egui::Button::new("Switch and test")).clicked();
                    dismissed = ui.button("Cancel").clicked();
                });
            });
        if accepted {
            app.confirm_test = None;
            app.start_test(id);
        } else if dismissed {
            app.confirm_test = None;
        }
    }
}

fn desk(app: &mut App, ui: &mut egui::Ui) {
    if let Some(note) = platform::desktop_note() {
        ui.label(RichText::new(note).color(MUTED));
    }
    if app.screens.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            ui.heading(if app.busy { "Detecting your displays" } else { "No external displays found" });
            if !app.busy && platform::desktop_note().is_none() {
                ui.label(RichText::new("Connect an external display and choose Refresh. For a monitor that does not answer, check DDC/CI in its menu.").color(MUTED));
            }
            ui.add_space(48.0);
        });
    }

    let mut monitor_action = None;
    let mut computer_action = None;
    let home = app.this_computer();
    let width = ui.available_width();
    egui::ScrollArea::both()
        .max_height((ui.available_height() - 64.0).max(220.0))
        .show(ui, |ui| {
            let width = width.max(app.screens.len() as f32 * 148.0);
            let (canvas, _) = ui.allocate_exact_size(vec2(width, 330.0), Sense::hover());
            let slots = app.screens.len().max(1) as f32;
            let slot_width = canvas.width() / slots;
            let computers = [Computer::Laptop, Computer::Pc].map(|side| {
                let center = canvas.left()
                    + canvas.width() * if side == Computer::Laptop { 0.28 } else { 0.72 };
                (
                    side,
                    Rect::from_center_size(
                        pos2(center, canvas.top() + 252.0),
                        vec2((canvas.width() * 0.38).min(270.0), 66.0),
                    ),
                )
            });
            let painter = ui.painter().clone();
            for (index, screen) in app.screens.iter().enumerate() {
                let monitor = &screen.monitor;
                let Some(settings) = app.settings.monitors.get(&monitor.id) else {
                    continue;
                };
                let center = canvas.left() + slot_width * (index as f32 + 0.5);
                let bounds = Rect::from_center_size(
                    pos2(center, canvas.top() + 86.0),
                    vec2((slot_width - 14.0).min(230.0), 142.0),
                );
                let active = monitor
                    .current
                    .as_ref()
                    .ok()
                    .and_then(|&input| settings.active(input))
                    .filter(|_| screen.reachable);
                if let Some(side) = active {
                    let cable_target = computers[usize::from(side == Computer::Pc)].1.center_top();
                    let start = bounds.center_bottom();
                    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                        [
                            start,
                            start + vec2(0.0, 48.0),
                            cable_target - vec2(0.0, 36.0),
                            cable_target,
                        ],
                        false,
                        Color32::TRANSPARENT,
                        Stroke::new(2.0_f32, side_color(side)),
                    ));
                }
                let response = ui.interact(bounds, ui.id().with(&monitor.id), Sense::click());
                let stroke = active.map(side_color).unwrap_or(BORDER);
                painter.rect(
                    bounds,
                    12,
                    SURFACE,
                    Stroke::new(if response.hovered() { 2.0_f32 } else { 1.0 }, stroke),
                    StrokeKind::Inside,
                );
                let picture =
                    Rect::from_center_size(pos2(center, bounds.top() + 44.0), vec2(110.0, 61.0));
                if let Some(texture) = app.textures.get(&monitor.model) {
                    let ratio = texture.aspect_ratio();
                    let size = vec2(
                        (picture.height() * ratio).min(picture.width()),
                        (picture.width() / ratio).min(picture.height()),
                    );
                    painter.image(
                        texture.id(),
                        Rect::from_center_size(picture.center(), size),
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    paint_monitor(&painter, picture, stroke);
                }
                let title = clipped_name(&settings.name, (bounds.width() / 8.0).max(13.0) as usize);
                painter.text(
                    pos2(center, bounds.top() + 91.0),
                    egui::Align2::CENTER_CENTER,
                    title,
                    egui::FontId::proportional(15.0),
                    TEXT,
                );
                let input = if !screen.reachable {
                    "Not reachable".to_owned()
                } else {
                    monitor
                        .current
                        .as_ref()
                        .map(|&input| input_name(input))
                        .unwrap_or_else(|_| "No DDC/CI answer".into())
                };
                painter.text(
                    pos2(center, bounds.top() + 117.0),
                    egui::Align2::CENTER_CENTER,
                    &input,
                    egui::FontId::proportional(12.5),
                    active.map(side_color).unwrap_or(MUTED),
                );
                let test = match settings.can_return {
                    Some(true) => "Return test passed",
                    Some(false) => "Return test failed. Use the monitor’s Input Source menu.",
                    None => "Return test has not been run",
                };
                let response = response.on_hover_text(format!(
                    "{}\n{}\n{}\n{}",
                    settings.name,
                    input,
                    monitor
                        .current
                        .as_ref()
                        .err()
                        .map(String::as_str)
                        .unwrap_or("Click to switch this monitor"),
                    test
                ));
                if screen.reachable && !app.busy && response.clicked() {
                    monitor_action = Some((active.unwrap_or(home).other(), monitor.id.clone()));
                }
            }
            for (side, bounds) in computers {
                let response =
                    ui.interact(bounds, ui.id().with(format!("{side:?}")), Sense::click());
                painter.rect(
                    bounds,
                    10,
                    SURFACE,
                    Stroke::new(
                        if response.hovered() { 2.0_f32 } else { 1.0 },
                        side_color(side),
                    ),
                    StrokeKind::Inside,
                );
                let center = bounds.center();
                let label = clipped_name(app.settings.label(side), (bounds.width() / 8.0) as usize);
                painter.text(
                    center - vec2(0.0, 11.0),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(16.0),
                    TEXT,
                );
                let shortcut = match (cfg!(target_os = "macos"), side) {
                    (true, Computer::Laptop) => "Control + Option + 1",
                    (true, Computer::Pc) => "Control + Option + 2",
                    (false, Computer::Laptop) => "Ctrl + Left Alt + 1",
                    (false, Computer::Pc) => "Ctrl + Left Alt + 2",
                };
                painter.text(
                    center + vec2(0.0, 12.0),
                    egui::Align2::CENTER_CENTER,
                    shortcut,
                    egui::FontId::proportional(12.0),
                    MUTED,
                );
                if !app.busy
                    && response
                        .on_hover_text("Switch all reachable monitors")
                        .clicked()
                {
                    computer_action = Some(side);
                }
            }
        });
    if let Some((side, id)) = monitor_action {
        app.switch(side, Some(&id), false);
    } else if let Some(side) = computer_action {
        app.switch(side, None, false);
    }
}

fn side_color(side: Computer) -> Color32 {
    match side {
        Computer::Laptop => LAPTOP,
        Computer::Pc => PC,
    }
}

fn clipped_name(name: &str, limit: usize) -> String {
    if name.chars().count() <= limit {
        return name.to_owned();
    }
    name.chars()
        .take(limit.saturating_sub(1))
        .chain(['…'])
        .collect()
}

fn paint_monitor(painter: &egui::Painter, picture: Rect, border: Color32) {
    let display = Rect::from_min_max(picture.min, picture.max - vec2(0.0, 10.0));
    painter.rect(
        display,
        5,
        BACKGROUND,
        Stroke::new(2.0_f32, border),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [
            display.center_bottom(),
            picture.center_bottom() - vec2(0.0, 1.0),
        ],
        Stroke::new(2.0_f32, border),
    );
    painter.line_segment(
        [
            picture.center_bottom() - vec2(15.0, 1.0),
            picture.center_bottom() + vec2(15.0, -1.0),
        ],
        Stroke::new(2.0_f32, border),
    );
}

fn settings(app: &mut App, ui: &mut egui::Ui) {
    let mut requested_test = None;
    let mut requested_photo = None;
    let mut learn = false;
    let mut redetect = false;
    let mut save = false;
    egui::ScrollArea::vertical()
        .max_height((ui.available_height() - 50.0).max(240.0))
        .show(ui, |ui| {
            ui.heading("Computers");
            egui::Grid::new("computer-settings")
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Laptop name");
                    ui.text_edit_singleline(&mut app.draft.laptop_name);
                    ui.end_row();
                    ui.label("PC name");
                    ui.text_edit_singleline(&mut app.draft.pc_name);
                    ui.end_row();
                    ui.label("This computer is");
                    let automatic =
                        format!("Automatic ({})", app.settings.label(app.this_computer()));
                    let selected = app
                        .draft
                        .this_computer
                        .map(|side| app.draft.label(side))
                        .unwrap_or(&automatic)
                        .to_owned();
                    let (laptop_label, pc_label) =
                        (app.draft.laptop_name.clone(), app.draft.pc_name.clone());
                    egui::ComboBox::from_id_salt("this-computer")
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut app.draft.this_computer, None, &automatic);
                            ui.selectable_value(
                                &mut app.draft.this_computer,
                                Some(Computer::Laptop),
                                laptop_label,
                            );
                            ui.selectable_value(
                                &mut app.draft.this_computer,
                                Some(Computer::Pc),
                                pc_label,
                            );
                        });
                    ui.end_row();
                });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut app.draft.follow_usb, "Follow a USB switch");
                learn = ui
                    .add_enabled(!app.usb_learning, egui::Button::new("Learn USB switch"))
                    .clicked();
                if !app.draft.usb_ids.is_empty() {
                    ui.label(
                        RichText::new(format!("{} device(s) learned", app.draft.usb_ids.len()))
                            .color(MUTED),
                    );
                }
            });
            ui.add_enabled(
                !app.dry_run && platform::desktop_note().is_none(),
                egui::Checkbox::new(&mut app.startup_draft, "Start at login"),
            );
            ui.checkbox(&mut app.draft.web_photos, "Find monitor photos on the web")
                .on_hover_text(
                    "Searches Bing with the monitor model name. Images are cached locally.",
                );
            ui.separator();
            ui.heading("Monitor inputs");
            for screen in &app.screens {
                let id = &screen.monitor.id;
                let Some(monitor) = app.draft.monitors.get_mut(id) else {
                    continue;
                };
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Name");
                            ui.text_edit_singleline(&mut monitor.name);
                            if !screen.reachable {
                                ui.label(RichText::new("Not reachable").color(AMBER));
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(&app.draft.laptop_name);
                            input_control(ui, (id, "laptop"), &mut monitor.laptop, &monitor.inputs);
                            ui.label(&app.draft.pc_name);
                            input_control(ui, (id, "pc"), &mut monitor.pc, &monitor.inputs);
                        });
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    !app.busy && screen.reachable,
                                    egui::Button::new("Test return"),
                                )
                                .clicked()
                            {
                                requested_test = Some(id.clone());
                            }
                            if ui
                                .add_enabled(
                                    app.settings.web_photos && !app.dry_run,
                                    egui::Button::new("Try another photo"),
                                )
                                .clicked()
                            {
                                requested_photo = Some(screen.monitor.model.clone());
                            }
                            if let Some(result) = monitor.can_return {
                                ui.label(if result {
                                    "Return test passed"
                                } else {
                                    "Return test failed"
                                });
                            }
                        });
                    });
            }
            ui.horizontal_wrapped(|ui| {
                save = ui.button("Save").clicked();
                redetect = ui
                    .add_enabled(!app.busy, egui::Button::new("Re-detect inputs"))
                    .on_hover_text("Rebuilds input mappings for the monitors shown.")
                    .clicked();
            });
        });
    if save {
        app.save_settings(app.startup_draft);
    }
    if learn {
        app.learn_usb();
    }
    if let Some(model) = requested_photo {
        app.next_photo(&model);
    }
    if let Some(id) = requested_test {
        let unchanged = app
            .settings
            .monitors
            .get(&id)
            .zip(app.draft.monitors.get(&id))
            .is_some_and(|(saved, draft)| (saved.laptop, saved.pc) == (draft.laptop, draft.pc));
        if !unchanged || app.settings.this_computer != app.draft.this_computer {
            app.warning = Some("Save your input choices before testing.".into());
        } else if app.dry_run {
            app.start_test(id);
        } else {
            app.confirm_test = Some(id);
        }
    }
    if redetect {
        app.scan(true, true);
    }
}

fn input_control(ui: &mut egui::Ui, id: impl std::hash::Hash, input: &mut u8, options: &[u8]) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(input_name(*input))
        .width(128.0)
        .show_ui(ui, |ui| {
            for &value in options {
                ui.selectable_value(input, value, input_name(value));
            }
        });
    ui.add(egui::DragValue::new(input).range(1..=255))
        .on_hover_text("Type a custom DDC/CI input number");
}
