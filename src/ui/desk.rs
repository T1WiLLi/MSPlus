use super::{
    heading, paint_icon, primary, surface, Icon, ACCENT, AMBER, CONTROL, LINE, MUTED, PANEL, TEXT,
};
use crate::{
    app::{App, Screen},
    model::{
        input_name, is_live_layout, layout_matches, rotate_display, DesktopDisplay, DeviceId,
        Placement, Rotation,
    },
    platform, scene,
};
use eframe::egui::{self, vec2, FontId, RichText, Sense, Stroke, StrokeKind, Vec2};

#[derive(Clone, Default)]
struct DeskState {
    view: scene::View,
    selected: Option<String>,
    gesture: Option<Gesture>,
    preset_device: Option<DeviceId>,
    preset_name: String,
}

#[derive(Clone)]
enum Gesture {
    Screen {
        id: String,
        reference: Vec<Placement>,
        remainder: Vec2,
    },
    Orbit,
    Pan,
}

fn state_id() -> egui::Id {
    egui::Id::new("desk-scene")
}

pub(super) fn reset_camera(ctx: &egui::Context) {
    ctx.data_mut(|data| {
        if let Some(mut state) = data.get_temp::<DeskState>(state_id()) {
            state.view = scene::View::default();
            state.gesture = None;
            data.insert_temp(state_id(), state);
        }
    });
}

pub(super) fn show(app: &mut App, ui: &mut egui::Ui) {
    let mut state = ui
        .ctx()
        .data(|data| data.get_temp::<DeskState>(state_id()))
        .unwrap_or_default();
    heading(ui, "Displays");
    let width = ui.available_width();
    let mut switch = None;
    egui::ScrollArea::horizontal()
        .id_salt("sources")
        .max_width(width)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for source in &app.settings.devices {
                    let bound = app.screens.iter().any(|screen| {
                        screen.reachable
                            && app
                                .settings
                                .monitors
                                .get(&screen.monitor.id)
                                .and_then(|settings| settings.input(source.id))
                                .is_some()
                    });
                    let kind = if source.name.to_lowercase().contains("laptop") {
                        Icon::Laptop
                    } else {
                        Icon::Display
                    };
                    if source_tile(ui, &source.name, kind, bound).clicked() {
                        switch = Some((source.id, None));
                    }
                }
            });
        });
    if let Some(error) = &app.desktop_error {
        ui.label(RichText::new(error).color(AMBER));
    }
    if app.arrangement.is_empty() {
        if !app.settings.presets.is_empty() || !app.settings.layouts.is_empty() {
            ui.horizontal_wrapped(|ui| preset_controls(app, ui, &mut state));
        }
        ui.label(
            RichText::new(if app.busy {
                "Looking for displays…"
            } else {
                platform::desktop_note().unwrap_or("Connect a display and choose Refresh.")
            })
            .color(MUTED),
        );
    } else {
        let action_height = if is_live_layout(&app.normalized_arrangement(), &app.displays) {
            0.0
        } else {
            40.0
        };
        let height = (ui.available_height() - 128.0 - action_height).clamp(250.0, 630.0);
        egui::ScrollArea::vertical()
            .id_salt("desk-scroll")
            .show(ui, |ui| {
                surface().show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Desk & OS arrangement").strong());
                        preset_controls(app, ui, &mut state);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("+").on_hover_text("Zoom in").clicked() {
                                state.view.zoom = (state.view.zoom * 1.16).min(2.6);
                            }
                            if ui.small_button("−").on_hover_text("Zoom out").clicked() {
                                state.view.zoom = (state.view.zoom / 1.16).max(0.65);
                            }
                        });
                    });
                    scene_widget(app, ui, height, &mut state);
                    if let Some(id) = &state.selected {
                        if let Some(source) = display_controls(app, ui, id) {
                            if let Some(screen) =
                                app.screens.iter().find(|s| s.monitor.desktop_id == *id)
                            {
                                switch = Some((source, Some(screen.monitor.id.clone())));
                            }
                        }
                    }
                    layout_actions(app, ui, state.preset_device);
                });
            });
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(state_id(), state));
    if let Some((source, display)) = switch {
        app.switch(source, display.as_deref(), false);
    }
}

fn preset_controls(app: &mut App, ui: &mut egui::Ui, state: &mut DeskState) {
    if !app
        .settings
        .devices
        .iter()
        .any(|source| Some(source.id) == state.preset_device)
    {
        state.preset_device = app
            .this_computer()
            .or_else(|| app.settings.devices.first().map(|s| s.id));
    }
    let Some(mut device) = state.preset_device else {
        return;
    };
    ui.add_enabled_ui(app.layout_preview.is_none(), |ui| {
        egui::ComboBox::from_id_salt("preset-device")
            .width(115.0)
            .selected_text(app.settings.label(device))
            .show_ui(ui, |ui| {
                for source in &app.settings.devices {
                    ui.selectable_value(&mut device, source.id, &source.name);
                }
            })
            .response
            .on_hover_text("Device for layout presets");
        if state.preset_device != Some(device) {
            state.preset_device = Some(device);
            state.preset_name.clear();
        }
        ui.menu_button("Presets", |ui| {
            ui.label(RichText::new(app.settings.label(device)).strong());
            let names: Vec<String> = app
                .settings
                .presets
                .get(&device)
                .map(|presets| presets.keys().cloned().collect())
                .unwrap_or_default();
            if app.settings.layouts.contains_key(&device)
                && ui.button("Last applied layout").clicked()
            {
                app.load_saved_arrangement(device, None);
                state.preset_name.clear();
                ui.close_menu();
            }
            for name in &names {
                if ui.button(name).clicked() {
                    app.load_saved_arrangement(device, Some(name));
                    state.preset_name.clone_from(name);
                    ui.close_menu();
                }
            }
            if !names.is_empty() || app.settings.layouts.contains_key(&device) {
                ui.separator();
            }
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.preset_name)
                        .desired_width(142.0)
                        .char_limit(48)
                        .hint_text("Preset name"),
                );
                let name = state.preset_name.trim();
                let label = if names.iter().any(|saved| saved == name) {
                    "Update preset"
                } else {
                    "Save preset"
                };
                if ui
                    .add_enabled(!name.is_empty(), egui::Button::new(label))
                    .clicked()
                    && app.save_layout_preset(device, name)
                {
                    ui.close_menu();
                }
            });
        });
    });
}

fn layout_actions(app: &mut App, ui: &mut egui::Ui, device: Option<DeviceId>) {
    if is_live_layout(&app.normalized_arrangement(), &app.displays) {
        return;
    }
    let can_apply = device == app.this_computer()
        && device.is_some()
        && layout_matches(&app.arrangement, &app.displays);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                can_apply && !app.busy && app.layout_preview.is_none(),
                primary("Apply to this computer"),
            )
            .on_disabled_hover_text("Select this computer and connect the displays in this layout.")
            .clicked()
        {
            app.preview_arrangement();
        }
        if ui
            .add_enabled(
                !app.displays.is_empty() && app.layout_preview.is_none(),
                egui::Button::new("Reset to live layout"),
            )
            .clicked()
        {
            app.reload_arrangement();
        }
        if !can_apply {
            ui.label(RichText::new("Preset preview").color(MUTED));
        } else if cfg!(target_os = "macos")
            && app.arrangement.iter().any(|p| {
                app.displays.iter().any(|display| {
                    p.id == display.position.id && p.orientation() != display.position.orientation()
                })
            })
        {
            ui.label(
                RichText::new("Match the rotation in macOS Displays before applying.").color(MUTED),
            );
        }
    });
}

fn scene_widget(app: &mut App, ui: &mut egui::Ui, height: f32, state: &mut DeskState) {
    let (area, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    if !app
        .arrangement
        .iter()
        .any(|p| Some(&p.id) == state.selected.as_ref())
    {
        state.selected = app.primary_display.clone();
    }
    let reference = match &state.gesture {
        Some(Gesture::Screen { reference, .. }) => reference.as_slice(),
        _ => &app.arrangement,
    };
    let can_edit = app.layout_preview.is_none();
    let painter = ui.painter().with_clip_rect(area);
    let hits = scene::paint(
        &painter,
        area,
        app,
        &app.arrangement,
        reference,
        state.view,
        state.selected.as_deref(),
    );
    let hit_at = |pos| hits.iter().find(|hit| hit.contains(pos));
    let hovered = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos())
        .and_then(hit_at);
    if response.clicked() || response.secondary_clicked() {
        if let Some(hit) = hovered {
            state.selected = Some(hit.id.clone());
        }
    }
    if response.drag_started() {
        let modifier = ui.input(|input| input.modifiers.shift);
        let start = ui
            .input(|input| input.pointer.press_origin())
            .and_then(hit_at);
        state.gesture = Some(
            if modifier || response.dragged_by(egui::PointerButton::Middle) {
                Gesture::Pan
            } else if let Some(hit) =
                start.filter(|_| can_edit && response.dragged_by(egui::PointerButton::Primary))
            {
                state.selected = Some(hit.id.clone());
                Gesture::Screen {
                    id: hit.id.clone(),
                    reference: app.arrangement.clone(),
                    remainder: Vec2::ZERO,
                }
            } else {
                Gesture::Orbit
            },
        );
    }
    if response.dragged() {
        let delta = response.drag_delta();
        match &mut state.gesture {
            Some(Gesture::Screen { id, remainder, .. }) if can_edit => {
                if let Some(hit) = hits.iter().find(|hit| hit.id == *id) {
                    if let Some(position) = app.arrangement.iter_mut().find(|p| p.id == *id) {
                        let movement = *remainder + hit.desktop_delta(delta);
                        let applied = vec2(movement.x.round(), movement.y.round());
                        *remainder = movement - applied;
                        position.x = (position.x + applied.x as i32).clamp(-20_000, 20_000);
                        position.y = (position.y + applied.y as i32).clamp(-20_000, 20_000);
                    }
                }
            }
            Some(Gesture::Pan) => {
                state.view.pan =
                    (state.view.pan + delta).clamp(-area.size() * 2.0, area.size() * 2.0);
            }
            Some(Gesture::Orbit) => state.view.orbit(delta),
            _ => {}
        }
        ui.ctx().request_repaint();
    }
    if response.drag_stopped() {
        if let Some(Gesture::Screen { id, .. }) = state.gesture.take() {
            if let Some(index) = app
                .arrangement
                .iter()
                .position(|position| position.id == id)
            {
                snap(&mut app.arrangement, index, 96);
            }
        }
    }
    if let Some(hit) = hits
        .iter()
        .find(|hit| state.selected.as_ref() == Some(&hit.id))
    {
        if can_edit && state.gesture.is_none() {
            let rect = hit.rotate_handle(area);
            let turn = ui.interact(rect, response.id.with("rotate-display"), Sense::click());
            let label = "Rotate display clockwise";
            turn.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
            painter.rect(
                rect,
                5,
                if turn.hovered() { CONTROL } else { PANEL },
                Stroke::new(1.0_f32, if turn.has_focus() { ACCENT } else { LINE }),
                StrokeKind::Inside,
            );
            paint_icon(&painter, rect.center(), Icon::Rotate, TEXT, 17.0);
            if turn.on_hover_text(label).clicked() {
                if let Some(index) = app.arrangement.iter().position(|p| p.id == hit.id) {
                    let next = (app.arrangement[index].orientation().quarter_turns() + 1) % 4;
                    rotate_display(&mut app.arrangement, index, Rotation::ALL[next]);
                }
            }
        }
    }
    response.context_menu(|ui| {
        if let Some(id) = &state.selected {
            if let Some(index) = app.arrangement.iter().position(|p| p.id == *id) {
                ui.label(RichText::new(display_name(&app.screens, &app.displays, id)).strong());
                let rotation = app.arrangement[index].orientation();
                for choice in Rotation::ALL {
                    if ui
                        .add_enabled(
                            can_edit,
                            egui::Button::new(choice.label()).selected(choice == rotation),
                        )
                        .clicked()
                    {
                        rotate_display(&mut app.arrangement, index, choice);
                        ui.close_menu();
                    }
                }
            }
        }
        if ui.button("Reset camera").clicked() {
            state.view = scene::View::default();
            ui.close_menu();
        }
    });
    response.on_hover_cursor(if state.gesture.is_some() {
        egui::CursorIcon::Grabbing
    } else if hovered.is_some() && can_edit {
        egui::CursorIcon::Move
    } else {
        egui::CursorIcon::Grab
    });
}

fn display_controls(app: &mut App, ui: &mut egui::Ui, id: &str) -> Option<DeviceId> {
    let index = app.arrangement.iter().position(|p| p.id == id)?;
    let can_edit = app.layout_preview.is_none();
    let mut input = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(display_name(&app.screens, &app.displays, id)).strong());
        ui.add_enabled_ui(can_edit, |ui| {
            let current = app.arrangement[index].orientation();
            let mut rotation = current;
            egui::ComboBox::from_id_salt("orientation")
                .width(130.0)
                .selected_text(current.label())
                .show_ui(ui, |ui| {
                    for choice in Rotation::ALL {
                        ui.selectable_value(&mut rotation, choice, choice.label());
                    }
                })
                .response
                .on_hover_text("Display orientation");
            if rotation != current {
                rotate_display(&mut app.arrangement, index, rotation);
            }
            if app.primary_display.as_deref() == Some(id) {
                ui.label(RichText::new("Primary").color(MUTED));
            } else if ui.small_button("Make primary").clicked() {
                app.primary_display = Some(id.to_owned());
            }
        });
        input = screen_controls(app, ui, id);
    });
    input
}

fn screen_controls(app: &App, ui: &mut egui::Ui, id: &str) -> Option<DeviceId> {
    let mut requested = None;
    let screen = app
        .screens
        .iter()
        .find(|screen| screen.monitor.desktop_id == id)?;
    let display = &screen.monitor;
    let saved = app.settings.monitors.get(&display.id);
    let current = app.active_source(screen);
    ui.horizontal_wrapped(|ui| {
        let enabled =
            screen.reachable && !app.busy && saved.is_some_and(|saved| !saved.bindings.is_empty());
        ui.add_enabled_ui(enabled, |ui| {
            egui::ComboBox::from_id_salt("scene-source")
                .selected_text(
                    current
                        .map(|source| app.settings.label(source))
                        .unwrap_or("Select input"),
                )
                .width(150.0)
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
                });
        });
        if let Ok(input) = display.current {
            ui.label(RichText::new(input_name(input)).color(MUTED));
        } else {
            ui.label(RichText::new("Input unreadable").color(MUTED));
        }
    });
    requested
}

fn source_tile(ui: &mut egui::Ui, label: &str, kind: Icon, enabled: bool) -> egui::Response {
    let font = FontId::proportional(15.0);
    let label_galley = ui.painter().layout(
        label.into(),
        font,
        if enabled { TEXT } else { MUTED },
        148.0,
    );
    let (area, response) = ui.allocate_exact_size(
        vec2((label_galley.size().x + 65.0).clamp(172.0, 222.0), 62.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    ui.painter().rect(
        area,
        9,
        if response.hovered() && enabled {
            CONTROL
        } else {
            PANEL
        },
        Stroke::new(1.0_f32, if response.has_focus() { ACCENT } else { LINE }),
        StrokeKind::Inside,
    );
    paint_icon(
        ui.painter(),
        area.left_center() + vec2(28.0, 0.0),
        kind,
        if enabled { TEXT } else { MUTED },
        26.0,
    );
    ui.painter().galley(
        area.left_center() + vec2(52.0, -label_galley.size().y / 2.0),
        label_galley,
        TEXT,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    response.on_hover_text(if enabled {
        "Switch all displays bound to this device"
    } else {
        "No reachable display is bound to this device"
    })
}

fn display_name(screens: &[Screen], displays: &[DesktopDisplay], id: &str) -> String {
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
