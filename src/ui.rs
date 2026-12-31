use crate::{
    app::{App, Page, Screen},
    model::{input_name, DeviceId, MonitorSettings, Placement},
    platform,
};
use eframe::egui::{
    self, pos2, vec2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use std::time::{Duration, Instant};

const BACKGROUND: Color32 = Color32::from_rgb(24, 26, 29);
const PANEL: Color32 = Color32::from_rgb(32, 34, 38);
const CONTROL: Color32 = Color32::from_rgb(43, 46, 51);
const LINE: Color32 = Color32::from_rgb(58, 62, 68);
const TEXT: Color32 = Color32::from_rgb(235, 238, 242);
const MUTED: Color32 = Color32::from_rgb(170, 177, 187);
const ACCENT: Color32 = Color32::from_rgb(164, 198, 253);
const BLUE: Color32 = Color32::from_rgb(53, 91, 149);
const AMBER: Color32 = Color32::from_rgb(248, 201, 132);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum SettingsPage {
    #[default]
    Devices,
    Bindings,
    General,
}

pub fn install_style(ctx: &egui::Context) {
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        if let Ok(font) = std::fs::read(
            std::path::PathBuf::from(root)
                .join("Fonts")
                .join("SegUIVar.ttf"),
        ) {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("Segoe UI".into(), egui::FontData::from_owned(font).into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "Segoe UI".into());
            ctx.set_fonts(fonts);
        }
    }
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = CONTROL;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = BLUE;
    for (widget, fill, line) in [
        (&mut visuals.widgets.inactive, CONTROL, LINE),
        (
            &mut visuals.widgets.hovered,
            Color32::from_rgb(52, 56, 62),
            MUTED,
        ),
        (&mut visuals.widgets.active, BLUE, ACCENT),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0_f32, line);
        widget.corner_radius = 5.into();
    }
    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = vec2(10.0, 10.0);
        style.spacing.button_padding = vec2(11.0, 7.0);
        style.spacing.interact_size.y = 29.0;
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(14.0));
    });
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    egui::TopBottomPanel::top("navigation")
        .frame(
            egui::Frame::new()
                .fill(PANEL)
                .inner_margin(egui::Margin::symmetric(22, 11)),
        )
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("MSPlus").size(17.0).strong());
                ui.add_space(12.0);
                for (page, label) in [
                    (Page::Desk, "Desk"),
                    (Page::Arrangement, "Arrangement"),
                    (Page::Settings, "Settings"),
                ] {
                    if ui.selectable_label(app.page == page, label).clicked() {
                        app.open_page(page);
                    }
                }
                if app.dry_run {
                    ui.label(RichText::new("Dry run").color(AMBER));
                }
            });
        });
    egui::TopBottomPanel::bottom("status")
        .frame(
            egui::Frame::new()
                .fill(PANEL)
                .inner_margin(egui::Margin::symmetric(22, 8)),
        )
        .show(ctx, |ui| {
            if let Some(warning) = app.warning.clone() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(warning).color(AMBER));
                    if ui.small_button("Dismiss").clicked() {
                        app.warning = None;
                    }
                });
            }
            ui.horizontal(|ui| {
                if app.foreground_work {
                    ui.spinner();
                }
                ui.add(egui::Label::new(RichText::new(&app.status).color(MUTED)).truncate())
                    .on_hover_text(&app.status);
            });
        });
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(BACKGROUND)
                .inner_margin(egui::Margin::same(22)),
        )
        .show(ctx, |ui| match app.page {
            Page::Desk => desk(app, ui),
            Page::Arrangement => arrangement(app, ui),
            Page::Settings => settings(app, ui),
        });
    confirm_test(app, ctx);
    confirm_arrangement(app, ctx);
}

fn heading(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).size(26.0).strong());
}

fn surface() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(7)
        .inner_margin(egui::Margin::same(14))
}

fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(text)
        .fill(BLUE)
        .stroke(Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.6)))
}

fn desk(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        heading(ui, "Displays");
        ui.add_space(8.0);
        if ui
            .add_enabled(!app.busy, egui::Button::new("Refresh"))
            .clicked()
        {
            app.scan(true, false);
        }
        if ui
            .add_enabled(!app.busy, primary("Auto-configure"))
            .on_hover_text("Read the current inputs from the displays active on this computer.")
            .clicked()
        {
            app.auto_configure();
        }
    });
    if app.screens.is_empty() {
        let message = if app.busy {
            "Looking for external displays…"
        } else {
            platform::desktop_note().unwrap_or("Connect an external display, then choose Refresh.")
        };
        ui.label(RichText::new(message).color(MUTED));
        return;
    }
    let mut switch = None;
    surface().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Switch all bound displays").strong());
            for source in &app.settings.devices {
                let bound = app.screens.iter().any(|screen| {
                    screen.reachable
                        && app
                            .settings
                            .monitors
                            .get(&screen.monitor.id)
                            .and_then(|m| m.input(source.id))
                            .is_some()
                });
                if ui
                    .add_enabled(bound, egui::Button::new(&source.name))
                    .clicked()
                {
                    switch = Some((source.id, None));
                }
            }
        });
    });
    let columns = ((ui.available_width() + 10.0) / 238.0).floor().max(1.0) as usize;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for row in app.screens.chunks(columns) {
                ui.columns(columns, |cells| {
                    for (cell, screen) in cells.iter_mut().zip(row) {
                        if let Some(target) = monitor_card(cell, app, screen) {
                            switch = Some((target, Some(screen.monitor.id.clone())));
                        }
                    }
                });
                ui.add_space(3.0);
            }
        });
    if let Some((device, screen)) = switch {
        app.switch(device, screen.as_deref(), false);
    }
}

fn monitor_card(ui: &mut egui::Ui, app: &App, screen: &Screen) -> Option<DeviceId> {
    let id = &screen.monitor.id;
    let saved = app.settings.monitors.get(id);
    let current = app.active_source(screen);
    let mut requested = None;
    surface().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let width = ui.available_width();
        photo(ui, app, &screen.monitor.model, vec2(width, 153.0));
        ui.add(
            egui::Label::new(
                RichText::new(saved.map_or(&screen.monitor.name, |saved| &saved.name))
                    .size(16.0)
                    .strong(),
            )
            .truncate(),
        );
        if !screen.reachable {
            let status = if app.desktop_has(&screen.monitor) {
                "Desktop active here · DDC/CI unavailable"
            } else {
                "Unavailable from this computer"
            };
            ui.label(RichText::new(status).color(MUTED));
        } else {
            let activity = if app.desktop_has(&screen.monitor) {
                "Desktop active here"
            } else {
                "DDC/CI connected"
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(activity).size(12.0).color(MUTED));
                if let Ok(input) = screen.monitor.current {
                    ui.label(RichText::new(input_name(input)).size(12.0).color(MUTED));
                } else {
                    ui.label(RichText::new("Input unreadable").size(12.0).color(AMBER));
                }
            });
        }
        let selected = current
            .map(|source| app.settings.label(source))
            .unwrap_or("Unknown input");
        let enabled =
            screen.reachable && !app.busy && saved.is_some_and(|saved| !saved.bindings.is_empty());
        ui.add_enabled_ui(enabled, |ui| {
            egui::ComboBox::from_id_salt((id, "switch"))
                .selected_text(selected)
                .width(width - 8.0)
                .show_ui(ui, |ui| {
                    for source in &app.settings.devices {
                        if let Some(input) = saved.and_then(|saved| saved.input(source.id)) {
                            if ui
                                .selectable_label(
                                    current == Some(source.id),
                                    format!("{} · {}", source.name, input_name(input)),
                                )
                                .clicked()
                            {
                                requested = Some(source.id);
                            }
                        }
                    }
                })
                .response
                .on_hover_text("Switch this display");
        });
    });
    requested
}

fn photo(ui: &mut egui::Ui, app: &App, model: &str, size: Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, 5, Color32::from_rgb(25, 27, 31));
    if let Some(image) = app.textures.get(model) {
        let frame = rect.shrink(12.0);
        let dims = image.size_vec2();
        let size = dims * (frame.width() / dims.x).min(frame.height() / dims.y);
        ui.painter().image(
            image.id(),
            Rect::from_center_size(frame.center(), size),
            Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        let width = (size.x * 0.52).min(size.y * 1.33);
        let height = width * 9.0 / 16.0;
        let panel = Rect::from_center_size(rect.center() - vec2(0.0, 5.0), vec2(width, height));
        ui.painter().rect(
            panel,
            3,
            BACKGROUND,
            Stroke::new(1.5_f32, MUTED),
            StrokeKind::Inside,
        );
        let end = panel.center_bottom() + vec2(0.0, 9.0);
        ui.painter()
            .line_segment([panel.center_bottom(), end], Stroke::new(1.5_f32, MUTED));
        ui.painter().line_segment(
            [end - vec2(width * 0.18, 0.0), end + vec2(width * 0.18, 0.0)],
            Stroke::new(1.5_f32, MUTED),
        );
    }
}

fn settings(app: &mut App, ui: &mut egui::Ui) {
    heading(ui, "Settings");
    let tab_id = ui.id().with("settings-tab");
    let mut tab = ui
        .data_mut(|data| data.get_temp::<SettingsPage>(tab_id))
        .unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut tab, SettingsPage::Devices, "Devices");
        ui.selectable_value(&mut tab, SettingsPage::Bindings, "Display bindings");
        ui.selectable_value(&mut tab, SettingsPage::General, "General");
    });
    ui.data_mut(|data| data.insert_temp(tab_id, tab));
    egui::TopBottomPanel::bottom("settings-actions").show_inside(ui, |ui| {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!app.busy, primary("Save settings"))
                .clicked()
            {
                app.save_settings(app.startup_draft);
            }
            if ui.button("Discard changes").clicked() {
                app.draft = app.settings.clone();
                app.startup_draft = app.startup;
                app.warning = None;
            }
        });
    });
    egui::ScrollArea::vertical()
        .id_salt(tab as u8)
        .auto_shrink([false, false])
        .show(ui, |ui| match tab {
            SettingsPage::Devices => device_settings(app, ui),
            SettingsPage::Bindings => binding_settings(app, ui),
            SettingsPage::General => general_settings(app, ui),
        });
}

fn device_settings(app: &mut App, ui: &mut egui::Ui) {
    let mut remove = None;
    surface().show(ui, |ui| {
        ui.label(RichText::new("Connected sources").strong());
        ui.label(
            RichText::new("Add the computers and other devices connected to your displays.")
                .color(MUTED),
        );
        for source in &mut app.draft.devices {
            ui.push_id(source.id, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut source.name)
                            .desired_width(240.0)
                            .hint_text("Device name"),
                    );
                    ui.radio_value(&mut app.draft.local, Some(source.id), "This computer");
                    if ui
                        .add_enabled(
                            app.draft.local != Some(source.id),
                            egui::Button::new("Remove"),
                        )
                        .clicked()
                    {
                        remove = Some(source.id);
                    }
                });
            });
        }
        if ui.button("Add device").clicked() {
            let count = app.draft.devices.len() + 1;
            let id = app.draft.add_device(format!("Device {count}"));
            if let Some(source) = app.draft.devices.iter_mut().find(|source| source.id == id) {
                source.name = format!("Device {}", id.0);
            }
        }
    });
    if let Some(id) = remove {
        app.draft.devices.retain(|source| source.id != id);
        for monitor in app.draft.monitors.values_mut() {
            monitor.bindings.remove(&id);
        }
        for slot in &mut app.draft.shortcuts {
            if *slot == Some(id) {
                *slot = None;
            }
        }
        if app.draft.usb_destination == Some(id) {
            app.draft.usb_destination = None;
        }
        app.draft.layouts.remove(&id);
    }
    surface().show(ui, |ui| {
        ui.label(RichText::new("Global shortcuts").strong());
        let modifier = if cfg!(target_os = "macos") {
            "Control + Option"
        } else {
            "Ctrl + Left Alt"
        };
        for index in 0..2 {
            ui.horizontal(|ui| {
                ui.label(format!("{modifier} + {}", index + 1));
                source_choice(
                    ui,
                    ("shortcut", index),
                    &app.draft.devices,
                    &mut app.draft.shortcuts[index],
                    None,
                    "Unassigned",
                );
            });
        }
    });
}

fn binding_settings(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Choose an input for each device on each display.").color(MUTED));
        if ui.add_enabled(!app.busy && app.draft.local == app.settings.local, egui::Button::new("Auto-configure current computer"))
            .on_hover_text("Save the local device first. This reads the visible inputs and does not send switching commands.").clicked() {
            app.auto_configure();
        }
    });
    let selected_id = ui.id().with("binding-display");
    let mut selected = ui
        .data_mut(|data| data.get_temp::<String>(selected_id))
        .filter(|id| app.draft.monitors.contains_key(id))
        .or_else(|| app.draft.monitors.keys().next().cloned());
    let Some(id) = &mut selected else {
        ui.label("Refresh the desk to detect an external display.");
        return;
    };
    egui::ComboBox::from_id_salt("binding-screen")
        .selected_text(&app.draft.monitors[id].name)
        .width(230.0)
        .show_ui(ui, |ui| {
            for (key, monitor) in &app.draft.monitors {
                ui.selectable_value(id, key.clone(), &monitor.name);
            }
        });
    ui.data_mut(|data| data.insert_temp(selected_id, id.clone()));
    let screen = app.screens.iter().find(|screen| screen.monitor.id == *id);
    let model = screen.map(|screen| screen.monitor.model.clone());
    let mut photo_request = false;
    let mut test = None;
    let local = app.draft.local;
    let applied = app
        .settings
        .monitors
        .get(id)
        .map(|monitor| monitor.bindings.clone());
    let monitor = app
        .draft
        .monitors
        .get_mut(id)
        .expect("selected monitor exists");
    surface().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label("Display name");
            ui.text_edit_singleline(&mut monitor.name);
            if model.is_some()
                && ui
                    .add_enabled(
                        app.settings.web_photos && !app.dry_run,
                        egui::Button::new("Change photo"),
                    )
                    .clicked()
            {
                photo_request = true;
            }
        });
        for source in &app.draft.devices {
            let mut choice = monitor.input(source.id);
            ui.push_id(source.id, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&source.name).strong());
                    let available: Vec<_> = monitor
                        .inputs
                        .iter()
                        .copied()
                        .filter(|input| !claimed(monitor, source.id, *input))
                        .collect();
                    egui::ComboBox::from_id_salt("port")
                        .selected_text(choice.map(input_name).unwrap_or_else(|| "Unbound".into()))
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut choice, None, "Unbound");
                            for input in available {
                                ui.selectable_value(&mut choice, Some(input), input_name(input));
                            }
                            if ui.button("Enter port number").clicked() && choice.is_none() {
                                choice =
                                    (1..=255).find(|&input| !claimed(monitor, source.id, input));
                            }
                        });
                    if let Some(input) = &mut choice {
                        ui.add(egui::DragValue::new(input).range(1..=255))
                            .on_hover_text("DDC/CI input number");
                        if Some(source.id) != local
                            && applied.as_ref() == Some(&monitor.bindings)
                            && choice == monitor.input(source.id)
                            && app.settings.local == local
                            && local.and_then(|id| monitor.input(id)).is_some()
                            && screen.is_some_and(|screen| screen.reachable)
                            && ui
                                .add_enabled(!app.busy, egui::Button::new("Test return"))
                                .clicked()
                        {
                            test = Some(source.id);
                        }
                    }
                });
            });
            if let Some(input) = choice {
                monitor.bindings.insert(source.id, input);
            } else {
                monitor.bindings.remove(&source.id);
            }
        }
        if let Some(result) = monitor.can_return {
            ui.label(if result {
                "Return test passed."
            } else {
                "Could not confirm return to this computer."
            });
        }
    });
    if let Some(device) = test {
        if app.dry_run {
            app.start_test(id.clone(), device);
        } else {
            app.confirm_test = Some((id.clone(), device));
        }
    }
    if photo_request {
        if let Some(model) = model {
            app.next_photo(&model);
        }
    }
}

fn claimed(monitor: &MonitorSettings, source: DeviceId, input: u8) -> bool {
    monitor
        .bindings
        .iter()
        .any(|(&id, &port)| id != source && port == input)
}

fn source_choice(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    sources: &[crate::model::Source],
    selected: &mut Option<DeviceId>,
    excluded: Option<DeviceId>,
    placeholder: &str,
) {
    let label = sources
        .iter()
        .find(|source| Some(source.id) == *selected)
        .map(|source| source.name.as_str())
        .unwrap_or(placeholder);
    egui::ComboBox::from_id_salt(id)
        .selected_text(label)
        .width(155.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(selected, None, placeholder);
            for source in sources.iter().filter(|source| Some(source.id) != excluded) {
                ui.selectable_value(selected, Some(source.id), &source.name);
            }
        });
}

fn general_settings(app: &mut App, ui: &mut egui::Ui) {
    surface().show(ui, |ui| {
        ui.label(RichText::new("Application").strong());
        ui.add_enabled(
            !app.dry_run,
            egui::Checkbox::new(&mut app.startup_draft, "Start at login"),
        );
        ui.checkbox(&mut app.draft.web_photos, "Download monitor photos");
        ui.checkbox(
            &mut app.draft.restore_layout,
            "Restore this computer’s saved arrangement when its displays return",
        );
    });
    surface().show(ui, |ui| {
        ui.label(RichText::new("USB switch").strong());
        ui.checkbox(
            &mut app.draft.follow_usb,
            "Switch displays when the learned USB devices move",
        );
        ui.horizontal(|ui| {
            ui.label("When USB leaves");
            source_choice(
                ui,
                "usb-device",
                &app.draft.devices,
                &mut app.draft.usb_destination,
                app.draft.local,
                "Choose a device",
            );
        });
        if !app.draft.usb_ids.is_empty() {
            ui.label(format!("{} USB device(s) learned", app.draft.usb_ids.len()));
        }
        if ui
            .add_enabled(
                !app.usb_learning && app.settings.follow_usb,
                egui::Button::new("Learn USB switch again"),
            )
            .clicked()
        {
            app.learn_usb();
        }
    });
}

fn arrangement(app: &mut App, ui: &mut egui::Ui) {
    heading(ui, "Arrangement");
    let owner = app
        .this_computer()
        .map(|id| app.settings.label(id))
        .unwrap_or("This computer");
    ui.label(
        RichText::new(format!(
            "{owner} · Drag a display or enter its coordinates."
        ))
        .color(MUTED),
    );
    if let Some(error) = &app.desktop_error {
        ui.label(RichText::new(error).color(AMBER));
    }
    if app.displays.is_empty() {
        ui.label("No active system displays are available.");
        return;
    }
    let can_apply = crate::model::layout_matches(&app.arrangement, &app.displays);
    if app.displays.iter().any(|display| display.mirrored) {
        ui.label(
            RichText::new(
                "Extend the desktop in system settings to move mirrored displays independently.",
            )
            .color(AMBER),
        );
    } else if !can_apply {
        ui.label(
            RichText::new(
                "The connected displays changed. Load the current layout before applying.",
            )
            .color(AMBER),
        );
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button("Load current layout").clicked() {
            app.reload_arrangement();
            app.scan(true, false);
        }
        let saved = app
            .this_computer()
            .is_some_and(|id| app.settings.layouts.contains_key(&id));
        if ui
            .add_enabled(saved, egui::Button::new("Load saved layout"))
            .clicked()
        {
            app.load_saved_arrangement();
        }
        if ui
            .add_enabled(can_apply && !app.busy, primary("Apply arrangement"))
            .clicked()
        {
            app.preview_arrangement();
        }
    });
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let selected_id = ui.id().with("arrangement-selection");
            let mut selected = ui
                .data_mut(|data| data.get_temp::<String>(selected_id))
                .filter(|id| app.arrangement.iter().any(|p| &p.id == id))
                .or_else(|| app.arrangement.first().map(|p| p.id.clone()));
            surface().show(ui, |ui| {
                let (area, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 290.0), Sense::hover());
                let scale = layout_scale(&app.displays, area.size());
                let center = layout_center(&app.displays);
                let origin = area.center() - center * scale;
                let painter = ui.painter().with_clip_rect(area);
                let mut moved = None;
                for (index, position) in app.arrangement.iter_mut().enumerate() {
                    let rect = Rect::from_min_size(
                        origin + vec2(position.x as f32, position.y as f32) * scale,
                        vec2(position.width as f32, position.height as f32) * scale,
                    );
                    let primary = position.x == 0 && position.y == 0;
                    let response = ui.interact(
                        rect.intersect(area),
                        ui.id().with(&position.id),
                        if primary || !can_apply {
                            Sense::click()
                        } else {
                            Sense::click_and_drag()
                        },
                    );
                    if response.clicked() || response.drag_started() {
                        selected = Some(position.id.clone());
                    }
                    if response.dragged() {
                        let delta = response.drag_delta() / scale;
                        position.x = (position.x + delta.x.round() as i32).clamp(-20_000, 20_000);
                        position.y = (position.y + delta.y.round() as i32).clamp(-20_000, 20_000);
                    }
                    if response.drag_stopped() {
                        moved = Some(index);
                    }
                    let focused =
                        selected.as_deref() == Some(position.id.as_str()) || response.has_focus();
                    painter.rect(
                        rect.shrink(1.0),
                        4,
                        if focused { BLUE } else { CONTROL },
                        Stroke::new(1.0_f32, if focused { ACCENT } else { MUTED }),
                        StrokeKind::Inside,
                    );
                    let name = display_name(app.screens.as_slice(), &app.displays, &position.id);
                    let name = if rect.width() >= 110.0 {
                        name
                    } else {
                        (index + 1).to_string()
                    };
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        name,
                        FontId::proportional(13.0),
                        TEXT,
                    );
                }
                if let Some(index) = moved {
                    snap(&mut app.arrangement, index, (14.0 / scale) as i32);
                }
            });
            ui.data_mut(|data| {
                if let Some(id) = &selected {
                    data.insert_temp(selected_id, id.clone());
                }
            });
            if let Some(id) = selected {
                ui.horizontal_wrapped(|ui| {
                    egui::ComboBox::from_id_salt("coordinate-display")
                        .selected_text(display_name(&app.screens, &app.displays, &id))
                        .show_ui(ui, |ui| {
                            for position in &app.arrangement {
                                if ui
                                    .selectable_label(
                                        position.id == id,
                                        display_name(&app.screens, &app.displays, &position.id),
                                    )
                                    .clicked()
                                {
                                    ui.data_mut(|data| {
                                        data.insert_temp(selected_id, position.id.clone())
                                    });
                                }
                            }
                        });
                    if let Some(position) = app
                        .arrangement
                        .iter_mut()
                        .find(|position| position.id == id)
                    {
                        let original = position.x == 0 && position.y == 0;
                        ui.add_enabled(
                            !original && can_apply,
                            egui::DragValue::new(&mut position.x)
                                .range(-20_000..=20_000)
                                .prefix("X "),
                        );
                        ui.add_enabled(
                            !original && can_apply,
                            egui::DragValue::new(&mut position.y)
                                .range(-20_000..=20_000)
                                .prefix("Y "),
                        );
                        if ui
                            .add_enabled(!original && can_apply, egui::Button::new("Make primary"))
                            .clicked()
                        {
                            let (x, y) = (position.x, position.y);
                            for other in &mut app.arrangement {
                                other.x -= x;
                                other.y -= y;
                            }
                        }
                    }
                });
            }
        });
}

fn display_name(screens: &[Screen], displays: &[crate::model::DesktopDisplay], id: &str) -> String {
    screens
        .iter()
        .find(|screen| screen.monitor.desktop_id == id)
        .map(|screen| screen.monitor.name.clone())
        .or_else(|| {
            displays
                .iter()
                .find(|display| display.position.id == id)
                .map(|display| display.name.clone())
        })
        .unwrap_or_else(|| "Display".into())
}

fn layout_center(displays: &[crate::model::DesktopDisplay]) -> Vec2 {
    let (min, max) = layout_bounds(displays);
    (min + max) / 2.0
}

fn layout_scale(displays: &[crate::model::DesktopDisplay], size: Vec2) -> f32 {
    let (min, max) = layout_bounds(displays);
    let view = (max - min).max(vec2(1.0, 1.0));
    ((size.x - 50.0).max(1.0) / view.x).min((size.y - 50.0).max(1.0) / view.y)
}

fn layout_bounds(displays: &[crate::model::DesktopDisplay]) -> (Vec2, Vec2) {
    displays
        .iter()
        .fold((Vec2::ZERO, Vec2::ZERO), |(min, max), display| {
            let p = &display.position;
            let origin = vec2(p.x as f32, p.y as f32);
            (
                min.min(origin),
                max.max(origin + vec2(p.width as f32, p.height as f32)),
            )
        })
}

fn snap(positions: &mut [Placement], index: usize, distance: i32) {
    let current = &positions[index];
    let mut best = None;
    for (other_index, other) in positions.iter().enumerate() {
        if other_index == index {
            continue;
        }
        let max_x = other.x + other.width as i32;
        let max_y = other.y + other.height as i32;
        let w = current.width as i32;
        let h = current.height as i32;
        for candidate in [
            (other.x - w, current.y.clamp(other.y - h + 1, max_y - 1)),
            (max_x, current.y.clamp(other.y - h + 1, max_y - 1)),
            (current.x.clamp(other.x - w + 1, max_x - 1), other.y - h),
            (current.x.clamp(other.x - w + 1, max_x - 1), max_y),
        ] {
            let gap = (candidate.0 - current.x).abs() + (candidate.1 - current.y).abs();
            if gap <= distance && best.is_none_or(|(_, closest)| gap < closest) {
                best = Some((candidate, gap));
            }
        }
    }
    if let Some(((x, y), _)) = best {
        positions[index].x = x;
        positions[index].y = y;
    }
}

fn confirm_test(app: &mut App, ctx: &egui::Context) {
    let Some((id, away)) = app.confirm_test.clone() else {
        return;
    };
    let response = egui::Modal::new(egui::Id::new("return-test")).show(ctx, |ui| {
        ui.set_max_width(380.0);
        ui.heading("Test one display");
        ui.label(format!(
            "The display will switch to {} and then try to switch back.",
            app.settings.label(away)
        ));
        ui.label("If the screen stays black, use its Input Source menu to return.");
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!app.busy, primary("Switch and test"))
                .clicked()
            {
                app.confirm_test = None;
                app.start_test(id, away);
            }
            if ui.button("Cancel").clicked() {
                app.confirm_test = None;
            }
        });
    });
    if response.should_close() {
        app.confirm_test = None;
    }
}

fn confirm_arrangement(app: &mut App, ctx: &egui::Context) {
    let Some(deadline) = app
        .layout_preview
        .as_ref()
        .and_then(|preview| preview.deadline)
    else {
        return;
    };
    let seconds = deadline.saturating_duration_since(Instant::now()).as_secs() + 1;
    let response = egui::Modal::new(egui::Id::new("layout-confirmation")).show(ctx, |ui| {
        ui.heading("Keep this arrangement?");
        ui.label(format!("The previous layout returns in {seconds} seconds."));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!app.busy, primary("Keep arrangement"))
                .clicked()
            {
                app.finish_arrangement(true);
            }
            if ui
                .add_enabled(!app.busy, egui::Button::new("Revert"))
                .clicked()
            {
                app.finish_arrangement(false);
            }
        });
    });
    if response.should_close() {
        app.finish_arrangement(false);
    }
    ctx.request_repaint_after(Duration::from_secs(1));
}
