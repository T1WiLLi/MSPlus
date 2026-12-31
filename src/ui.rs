use crate::{
    app::{App, Page, Screen},
    model::{input_name, DeviceId, MonitorSettings, Placement},
    platform, scene,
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
    caption(app, ctx);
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
                for (page, label) in [(Page::Desk, "Desk"), (Page::Settings, "Settings")] {
                    if ui.selectable_label(app.page == page, label).clicked() {
                        app.open_page(page);
                    }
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
                let width = (ui.available_width()
                    - if app.page == Page::Desk { 190.0 } else { 0.0 })
                .max(100.0);
                ui.allocate_ui_with_layout(
                    vec2(width, 32.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(&app.status).color(MUTED)).truncate(),
                        )
                        .on_hover_text(&app.status);
                    },
                );
                if app.page == Page::Desk {
                    desk_status_actions(app, ui);
                }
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
            Page::Settings => settings(app, ui),
        });
    confirm_test(app, ctx);
    confirm_arrangement(app, ctx);
    egui::Area::new(egui::Id::new("window-resize"))
        .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-1.0, -1.0))
        .movable(false)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::drag());
            if response.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(
                    egui::ResizeDirection::SouthEast,
                ));
            }
            if response.hovered() {
                ui.painter().line_segment(
                    [rect.right_top(), rect.left_bottom()],
                    Stroke::new(1.0_f32, MUTED),
                );
            }
            response.on_hover_cursor(egui::CursorIcon::ResizeNwSe);
        });
}

#[derive(Clone, Copy)]
enum Icon {
    Minimize,
    Close,
    Refresh,
    Configure,
    ResetView,
    Help,
    Laptop,
    Display,
    Keyboard,
    Preferences,
    Usb,
}

fn caption(app: &mut App, ctx: &egui::Context) {
    egui::TopBottomPanel::top("caption")
        .exact_height(32.0)
        .frame(egui::Frame::new().fill(Color32::from_rgb(19, 22, 26)))
        .show(ctx, |ui| {
            let (area, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            let drag = ui.interact(
                Rect::from_min_max(area.min, pos2(area.right() - 90.0, area.bottom())),
                ui.id().with("drag"),
                Sense::drag(),
            );
            if drag.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if app.dry_run {
                ui.painter().text(
                    area.left_center() + vec2(14.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    "Dry run",
                    FontId::proportional(12.0),
                    AMBER,
                );
            }
            if icon_at(
                ui,
                Rect::from_min_size(pos2(area.right() - 88.0, area.top()), vec2(44.0, 32.0)),
                Icon::Minimize,
                "Minimize",
                true,
                false,
            )
            .clicked()
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            if icon_at(
                ui,
                Rect::from_min_size(pos2(area.right() - 44.0, area.top()), vec2(44.0, 32.0)),
                Icon::Close,
                "Close",
                true,
                false,
            )
            .clicked()
            {
                app.close_window(ctx);
            }
        });
}

fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str, enabled: bool) -> egui::Response {
    let (area, _) = ui.allocate_exact_size(vec2(33.0, 32.0), Sense::hover());
    icon_at(ui, area, icon, label, enabled, true)
}

fn icon_at(
    ui: &mut egui::Ui,
    area: Rect,
    icon: Icon,
    label: &str,
    enabled: bool,
    outline: bool,
) -> egui::Response {
    let response = ui.interact(
        area,
        ui.id().with(label),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let fill = if enabled && response.hovered() && matches!(icon, Icon::Close) {
        Color32::from_rgb(161, 50, 61)
    } else if enabled && response.hovered() {
        CONTROL
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect(
        area,
        if outline { 6 } else { 0 },
        fill,
        if response.has_focus() {
            Stroke::new(1.1_f32, ACCENT)
        } else if outline {
            Stroke::new(1.0_f32, LINE)
        } else {
            Stroke::NONE
        },
        StrokeKind::Inside,
    );
    paint_icon(
        ui.painter(),
        area.center(),
        icon,
        if enabled {
            TEXT
        } else {
            MUTED.gamma_multiply(0.6)
        },
        17.0,
    );
    response.on_hover_text(label)
}

fn paint_icon(painter: &egui::Painter, center: egui::Pos2, icon: Icon, color: Color32, scale: f32) {
    let point = |x, y| center + vec2(x, y) * (scale / 16.0);
    let stroke = Stroke::new((scale / 11.0).max(1.0), color);
    let segment = |start: (f32, f32), end: (f32, f32)| {
        painter.line_segment([point(start.0, start.1), point(end.0, end.1)], stroke);
    };
    match icon {
        Icon::Minimize => segment((-5.0, 0.0), (5.0, 0.0)),
        Icon::Close => {
            segment((-5.0, -5.0), (5.0, 5.0));
            segment((5.0, -5.0), (-5.0, 5.0));
        }
        Icon::Refresh | Icon::ResetView => {
            let reset = matches!(icon, Icon::ResetView);
            let path = (0..=18)
                .map(|index| {
                    let angle = -0.77 + index as f32 / 18.0 * 5.43;
                    let x = angle.cos() * 5.5;
                    point(if reset { -x } else { x }, angle.sin() * 5.5)
                })
                .collect();
            painter.add(egui::Shape::line(path, stroke));
            if reset {
                segment((4.0, -4.0), (-0.3, -5.55));
                segment((-0.3, -5.55), (2.1, -1.7));
            } else {
                segment((-4.0, -4.0), (0.3, -5.55));
                segment((0.3, -5.55), (-2.1, -1.7));
            }
        }
        Icon::Configure => {
            segment((-5.5, 5.5), (4.5, -4.5));
            segment((0.5, -2.0), (3.1, 0.6));
            segment((-5.0, -6.0), (-5.0, -2.0));
            segment((-7.0, -4.0), (-3.0, -4.0));
            segment((5.0, 2.0), (5.0, 6.0));
            segment((3.0, 4.0), (7.0, 4.0));
        }
        Icon::Help => {
            painter.circle_stroke(center, scale * 0.37, stroke);
            segment((0.0, -0.5), (0.0, 3.4));
            painter.circle_filled(point(0.0, -3.1), 0.85, color);
        }
        Icon::Laptop | Icon::Display => {
            painter.rect_stroke(
                Rect::from_min_max(point(-6.3, -5.2), point(6.3, 3.0)),
                2,
                stroke,
                StrokeKind::Inside,
            );
            if matches!(icon, Icon::Laptop) {
                segment((-7.5, 5.0), (7.5, 5.0));
            } else {
                segment((0.0, 3.0), (0.0, 6.2));
                segment((-3.5, 6.2), (3.5, 6.2));
            }
        }
        Icon::Keyboard => {
            painter.rect_stroke(
                Rect::from_min_max(point(-7.5, -4.8), point(7.5, 4.8)),
                2,
                stroke,
                StrokeKind::Inside,
            );
            for x in [-4.0, -1.4, 1.4, 4.0] {
                painter.circle_filled(point(x, -1.35), 0.65, color);
            }
            segment((-3.0, 1.75), (3.0, 1.75));
        }
        Icon::Preferences => {
            for (x, y) in [(-3.5, -1.5), (3.5, 1.5)] {
                segment((x, -6.0), (x, y - 2.0));
                segment((x, y + 2.0), (x, 6.0));
                segment((x - 1.9, y), (x + 1.9, y));
            }
        }
        Icon::Usb => {
            segment((0.0, -5.5), (0.0, 4.7));
            segment((-2.0, -3.5), (0.0, -5.5));
            segment((0.0, -5.5), (2.0, -3.5));
            segment((0.0, 2.4), (-3.7, 0.1));
            segment((-3.7, 0.1), (-3.7, -1.8));
            segment((0.0, 0.5), (3.7, -1.4));
            painter.circle_stroke(point(0.0, 5.6), 1.0, stroke);
            painter.circle_filled(point(3.7, -1.4), 1.35, color);
        }
    }
}

fn desk_status_actions(app: &mut App, ui: &mut egui::Ui) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let _ = icon_button(ui, Icon::Help, "Click a screen to choose its input. Drag to orbit, Shift-drag to pan. In Arrange displays, drag a screen to move it.", true);
        if icon_button(ui, Icon::ResetView, "Reset camera view", true).clicked() {
            ui.ctx().data_mut(|data| {
                let mut state = data.get_temp::<DeskState>(egui::Id::new("desk-scene")).unwrap_or_default();
                state.view = scene::View::default();
                data.insert_temp(egui::Id::new("desk-scene"), state);
            });
        }
        if icon_button(ui, Icon::Configure, "Auto-configure this computer", !app.busy).clicked() { app.auto_configure(); }
        if icon_button(ui, Icon::Refresh, "Refresh displays", !app.busy).clicked() { app.scan(true, false); }
    });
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

#[derive(Clone, Default)]
struct DeskState {
    view: scene::View,
    arranging: bool,
    selected: Option<String>,
    dragging: Option<String>,
    remainder: Vec2,
}

fn desk(app: &mut App, ui: &mut egui::Ui) {
    let mut state = ui
        .ctx()
        .data_mut(|data| data.get_temp::<DeskState>(egui::Id::new("desk-scene")))
        .unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        heading(ui, "Displays");
        if ui
            .selectable_label(state.arranging, "Arrange displays")
            .clicked()
        {
            state.arranging = !state.arranging;
            if state.arranging {
                app.reload_arrangement();
            }
        }
        if state.arranging {
            let valid = crate::model::layout_matches(&app.arrangement, &app.displays);
            if ui
                .add_enabled(valid && !app.busy, primary("Apply arrangement"))
                .clicked()
            {
                app.preview_arrangement();
            }
            if ui.button("Reset draft").clicked() {
                app.reload_arrangement();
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
        }
    });
    let mut switch = None;
    let width = ui.available_width();
    egui::ScrollArea::horizontal()
        .id_salt("sources")
        .max_width(width)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (index, source) in app.settings.devices.iter().enumerate() {
                    let bound = app.screens.iter().any(|screen| {
                        screen.reachable
                            && app
                                .settings
                                .monitors
                                .get(&screen.monitor.id)
                                .and_then(|monitor| monitor.input(source.id))
                                .is_some()
                    });
                    let kind = if index == 0 && source.name.to_lowercase().contains("laptop") {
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
    if app.displays.is_empty() {
        ui.label(
            RichText::new(if app.busy {
                "Looking for displays…"
            } else {
                platform::desktop_note().unwrap_or("Connect a display and choose Refresh.")
            })
            .color(MUTED),
        );
    } else {
        let height = (ui.available_height() - 122.0).clamp(285.0, 630.0);
        egui::ScrollArea::vertical()
            .id_salt("desk-scroll")
            .show(ui, |ui| {
                surface().show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Desk & OS arrangement").strong());
                        if state.arranging {
                            ui.label(
                                RichText::new(
                                    if crate::model::layout_matches(&app.arrangement, &app.displays)
                                    {
                                        "Drag a display to move it"
                                    } else {
                                        "Display set changed or is mirrored. Reset the draft."
                                    },
                                )
                                .color(MUTED),
                            );
                        }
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
                    if let Some(id) = state.selected.clone() {
                        if state.arranging {
                            arrangement_controls(app, ui, &mut state, &id);
                        } else if let Some(source) = screen_controls(app, ui, &id) {
                            switch = Some((
                                source,
                                app.screens
                                    .iter()
                                    .find(|s| s.monitor.desktop_id == id)
                                    .map(|s| s.monitor.id.clone()),
                            ));
                        }
                    }
                });
            });
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(egui::Id::new("desk-scene"), state));
    if let Some((source, display)) = switch {
        app.switch(source, display.as_deref(), false);
    }
}

fn scene_widget(app: &mut App, ui: &mut egui::Ui, height: f32, state: &mut DeskState) {
    let (area, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    let live: Vec<_> = app
        .displays
        .iter()
        .map(|display| display.position.clone())
        .collect();
    let positions = if state.arranging {
        &app.arrangement
    } else {
        &live
    };
    let can_edit =
        state.arranging && !app.busy && crate::model::layout_matches(positions, &app.displays);
    let pan = ui.input(|input| input.modifiers.shift || input.pointer.middle_down());
    let hits = scene::paint(
        &ui.painter().with_clip_rect(area),
        area,
        app,
        positions,
        state.view,
        state.selected.as_deref(),
    );
    let hovered = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos())
        .and_then(|pos| hits.iter().find(|hit| hit.contains(pos)));
    if state.selected.is_none()
        || positions
            .iter()
            .all(|p| Some(&p.id) != state.selected.as_ref())
    {
        state.selected = positions
            .iter()
            .find(|p| p.x == 0 && p.y == 0)
            .or_else(|| positions.first())
            .map(|p| p.id.clone());
    }
    if response.clicked() {
        if let Some(hit) = hovered {
            state.selected = Some(hit.id.clone());
            ui.ctx().request_repaint();
        }
    }
    if response.drag_started() {
        state.dragging = None;
        state.remainder = Vec2::ZERO;
        if response.dragged_by(egui::PointerButton::Primary) {
            if let Some(hit) = hovered {
                state.selected = Some(hit.id.clone());
                if can_edit
                    && !pan
                    && positions
                        .iter()
                        .any(|p| p.id == hit.id && (p.x != 0 || p.y != 0))
                {
                    state.dragging = Some(hit.id.clone());
                }
            }
        }
    }
    if response.dragged() {
        let delta = response.drag_delta();
        if let Some(id) = &state.dragging {
            if let Some(hit) = hits.iter().find(|hit| hit.id == *id) {
                if let Some(position) = app.arrangement.iter_mut().find(|p| p.id == *id) {
                    let movement = state.remainder + hit.desktop_delta(delta);
                    let applied = vec2(movement.x.round(), movement.y.round());
                    state.remainder = movement - applied;
                    position.x = (position.x + applied.x as i32).clamp(-20_000, 20_000);
                    position.y = (position.y + applied.y as i32).clamp(-20_000, 20_000);
                }
            }
        } else if pan {
            state.view.pan = (state.view.pan + delta).clamp(-area.size() * 2.0, area.size() * 2.0);
        } else {
            state.view.yaw = (state.view.yaw - delta.x * 0.008).clamp(-1.12, 1.12);
            state.view.pitch = (state.view.pitch + delta.y * 0.006).clamp(0.08, 0.72);
        }
        ui.ctx().request_repaint();
    }
    if response.drag_stopped() {
        if let Some(id) = state.dragging.take() {
            if let Some(index) = app
                .arrangement
                .iter()
                .position(|position| position.id == id)
            {
                snap(&mut app.arrangement, index, 96);
            }
        }
    }
    let cursor = if response.dragged() {
        egui::CursorIcon::Grabbing
    } else if hovered.is_some() {
        if can_edit {
            egui::CursorIcon::Grab
        } else {
            egui::CursorIcon::PointingHand
        }
    } else {
        egui::CursorIcon::Grab
    };
    response.on_hover_cursor(cursor);
}

fn arrangement_controls(app: &mut App, ui: &mut egui::Ui, state: &mut DeskState, id: &str) {
    let mut chosen = id.to_owned();
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("coordinate-display")
            .selected_text(display_name(&app.screens, &app.displays, id))
            .show_ui(ui, |ui| {
                for position in &app.arrangement {
                    ui.selectable_value(
                        &mut chosen,
                        position.id.clone(),
                        display_name(&app.screens, &app.displays, &position.id),
                    );
                }
            });
        let valid = crate::model::layout_matches(&app.arrangement, &app.displays);
        if let Some(position) = app
            .arrangement
            .iter_mut()
            .find(|position| position.id == chosen)
        {
            let primary = position.x == 0 && position.y == 0;
            ui.add_enabled(
                !primary && valid,
                egui::DragValue::new(&mut position.x)
                    .range(-20_000..=20_000)
                    .prefix("X "),
            );
            ui.add_enabled(
                !primary && valid,
                egui::DragValue::new(&mut position.y)
                    .range(-20_000..=20_000)
                    .prefix("Y "),
            );
            if ui
                .add_enabled(!primary && valid, egui::Button::new("Make primary"))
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
    state.selected = Some(chosen);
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
        ui.label(RichText::new(saved.map_or(&display.name, |saved| &saved.name)).strong());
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

fn settings(app: &mut App, ui: &mut egui::Ui) {
    heading(ui, "Settings");
    egui::TopBottomPanel::bottom("settings-actions").show_inside(ui, |ui| {
        ui.separator();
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
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 7.0);
            ui.spacing_mut().button_padding = vec2(8.0, 4.0);
            ui.spacing_mut().interact_size.y = 23.0;
            if ui.available_width() >= 760.0 {
                ui.columns(2, |columns| {
                    device_settings(app, &mut columns[0]);
                    general_settings(app, &mut columns[0]);
                    binding_settings(app, &mut columns[1]);
                });
            } else {
                device_settings(app, ui);
                binding_settings(app, ui);
                general_settings(app, ui);
            }
        });
}

fn settings_card() -> egui::Frame {
    surface().inner_margin(egui::Margin::same(12))
}

fn settings_title(ui: &mut egui::Ui, icon: Icon, title: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(16.0, 17.0), Sense::hover());
        paint_icon(ui.painter(), rect.center(), icon, MUTED, 15.0);
        ui.label(RichText::new(title).size(15.0).strong());
    });
}

fn device_settings(app: &mut App, ui: &mut egui::Ui) {
    let mut remove = None;
    settings_card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        settings_title(ui, Icon::Laptop, "Connected devices");
        ui.label(
            RichText::new("Add the computers and other devices connected to your displays.")
                .color(MUTED),
        );
        let name_width = (ui.available_width() - 202.0).clamp(74.0, 245.0);
        for source in &mut app.draft.devices {
            ui.push_id(source.id, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut source.name)
                            .desired_width(name_width)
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
        if ui
            .horizontal(|ui| ui.button("+ Add device"))
            .inner
            .clicked()
        {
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
    settings_card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        settings_title(ui, Icon::Keyboard, "Global shortcuts");
        let modifier = if cfg!(target_os = "macos") {
            "Option"
        } else {
            "Left Alt"
        };
        for index in 0..2 {
            ui.horizontal(|ui| {
                for (part, key) in ["Ctrl", modifier, if index == 0 { "1" } else { "2" }]
                    .into_iter()
                    .enumerate()
                {
                    if part > 0 {
                        ui.label(RichText::new("+").color(MUTED));
                    }
                    egui::Frame::new()
                        .fill(CONTROL)
                        .stroke(Stroke::new(1.0_f32, LINE))
                        .corner_radius(4)
                        .inner_margin(egui::Margin::symmetric(6, 3))
                        .show(ui, |ui| ui.label(RichText::new(key).size(12.0)));
                }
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
    settings_card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        settings_title(ui, Icon::Display, "Display bindings");
        ui.label(RichText::new("Choose an input for each device on each display.").color(MUTED));
        binding_controls(app, ui);
    });
}

fn binding_controls(app: &mut App, ui: &mut egui::Ui) {
    let selected_id = ui.id().with("binding-display");
    let mut selected = ui
        .data_mut(|data| data.get_temp::<String>(selected_id))
        .filter(|id| app.draft.monitors.contains_key(id))
        .or_else(|| app.draft.monitors.keys().next().cloned());
    ui.horizontal_wrapped(|ui| {
        if let Some(id) = &mut selected {
            egui::ComboBox::from_id_salt("binding-screen")
                .selected_text(&app.draft.monitors[id].name)
                .width(180.0)
                .show_ui(ui, |ui| {
                    for (key, monitor) in &app.draft.monitors {
                        ui.selectable_value(id, key.clone(), &monitor.name);
                    }
                });
        }
        if ui
            .add_enabled(
                !app.busy && app.draft.local == app.settings.local,
                egui::Button::new("Auto-configure current computer"),
            )
            .on_hover_text(
                "Reads the visible inputs. Save the selected local device before configuring it.",
            )
            .clicked()
        {
            app.auto_configure();
        }
    });
    let Some(id) = &mut selected else {
        ui.label("Refresh the desk to detect an external display.");
        return;
    };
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
    ui.separator();
    ui.vertical(|ui| {
        let name_width = (ui.available_width() - 220.0).clamp(90.0, 290.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Display name");
            ui.add(egui::TextEdit::singleline(&mut monitor.name).desired_width(name_width));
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
                    ui.allocate_ui_with_layout(
                        vec2(94.0, ui.spacing().interact_size.y),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(egui::Label::new(&source.name).truncate())
                                .on_hover_text(&source.name);
                        },
                    );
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
    if !app.screens.is_empty() {
        ui.separator();
    }
    ui.horizontal_wrapped(|ui| {
        for screen in &app.screens {
            let other = &screen.monitor.id;
            if !app.draft.monitors.contains_key(other) {
                continue;
            }
            let image = app.textures.get(&screen.monitor.model);
            let selected = other == id;
            let response = if let Some(texture) = image {
                ui.add(
                    egui::Button::image(
                        egui::Image::new((texture.id(), texture.size_vec2()))
                            .max_size(vec2(52.0, 35.0)),
                    )
                    .selected(selected),
                )
            } else {
                ui.selectable_label(selected, &screen.monitor.name)
            };
            if response.on_hover_text(&screen.monitor.name).clicked() {
                ui.data_mut(|data| data.insert_temp(selected_id, other.clone()));
            }
        }
    });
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
    settings_card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        settings_title(ui, Icon::Preferences, "Application & preferences");
        ui.add_enabled_ui(!app.dry_run, |ui| {
            toggle(ui, &mut app.startup_draft, "Start at login")
        });
        toggle(ui, &mut app.draft.web_photos, "Download monitor photos");
        toggle(
            ui,
            &mut app.draft.restore_layout,
            "Restore saved arrangement when displays return",
        );
    });
    settings_card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        settings_title(ui, Icon::Usb, "USB switch");
        toggle(
            ui,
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

fn toggle(ui: &mut egui::Ui, value: &mut bool, label: &str) {
    let text = ui.painter().layout(
        label.to_owned(),
        FontId::proportional(14.0),
        TEXT,
        (ui.available_width() - 45.0).max(80.0),
    );
    let (rect, mut response) = ui.allocate_exact_size(
        vec2(text.size().x + 43.0, text.size().y.max(22.0)),
        Sense::click(),
    );
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    let switch = Rect::from_min_size(pos2(rect.left(), rect.center().y - 8.0), vec2(31.0, 16.0));
    ui.painter().rect(
        switch,
        8,
        if *value { BLUE } else { CONTROL },
        Stroke::new(1.0_f32, if response.has_focus() { ACCENT } else { LINE }),
        StrokeKind::Inside,
    );
    ui.painter().circle_filled(
        pos2(
            switch.left() + if *value { 23.0 } else { 8.0 },
            switch.center().y,
        ),
        5.3,
        if *value { TEXT } else { MUTED },
    );
    ui.painter().galley(
        pos2(switch.right() + 10.0, rect.center().y - text.size().y * 0.5),
        text,
        TEXT,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *value, label)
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
