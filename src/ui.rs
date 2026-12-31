use crate::{
    app::App,
    model::{input_name, Computer},
    platform,
};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontFamily, FontId, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Vec2,
};

const BACKGROUND: Color32 = Color32::from_rgb(15, 17, 24);
const SURFACE: Color32 = Color32::from_rgb(30, 34, 48);
const BORDER: Color32 = Color32::from_rgb(46, 52, 70);
const TEXT: Color32 = Color32::from_rgb(236, 238, 242);
const MUTED: Color32 = Color32::from_rgb(166, 172, 189);
const BLUE: Color32 = Color32::from_rgb(76, 163, 255);
const PURPLE: Color32 = Color32::from_rgb(183, 123, 255);
const GREEN: Color32 = Color32::from_rgb(111, 211, 154);
const RED: Color32 = Color32::from_rgb(255, 138, 132);
const AMBER: Color32 = Color32::from_rgb(242, 192, 99);

pub fn install_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    #[cfg(windows)]
    {
        use std::path::PathBuf;
        if let Some(root) = std::env::var_os("SystemRoot") {
            let directory = PathBuf::from(root).join("Fonts");
            for (file, name, family) in [
                ("segoeui.ttf", "Segoe UI", FontFamily::Proportional),
                (
                    "SegUIVar.ttf",
                    "Segoe UI Variable",
                    FontFamily::Proportional,
                ),
                (
                    "seguisb.ttf",
                    "Segoe UI Semibold",
                    FontFamily::Name("semibold".into()),
                ),
                (
                    "SegoeIcons.ttf",
                    "Segoe Fluent Icons",
                    FontFamily::Name("icons".into()),
                ),
            ] {
                if let Ok(bytes) = std::fs::read(directory.join(file)) {
                    fonts
                        .font_data
                        .insert(name.into(), egui::FontData::from_owned(bytes).into());
                    fonts
                        .families
                        .entry(family)
                        .or_default()
                        .insert(0, name.into());
                }
            }
        }
    }
    for name in ["semibold", "icons"] {
        let fallback = fonts.families[&FontFamily::Proportional].clone();
        fonts
            .families
            .entry(FontFamily::Name(name.into()))
            .or_default()
            .extend(fallback);
    }
    ctx.set_fonts(fonts);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = SURFACE;
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    visuals.override_text_color = Some(TEXT);
    visuals.extreme_bg_color = Color32::from_rgb(45, 49, 60);
    visuals.selection.bg_fill = Color32::from_rgb(47, 95, 196);
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
    ] {
        widget.bg_fill = Color32::from_rgb(45, 49, 60);
        widget.weak_bg_fill = widget.bg_fill;
        widget.bg_stroke = Stroke::new(1.0_f32, BORDER);
        widget.corner_radius = 8.into();
    }
    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = vec2(10.0, 8.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(13.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(13.0));
        style.interaction.tooltip_delay = 0.12;
    });
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(BACKGROUND)
                .inner_margin(egui::Margin {
                    left: 20,
                    right: 20,
                    top: 12,
                    bottom: 20,
                }),
        )
        .show(ctx, |ui| {
            let activity = app.screens.iter().fold([0, 0], |mut result, screen| {
                if let Some(side) = app
                    .settings
                    .monitors
                    .get(&screen.monitor.id)
                    .and_then(|settings| {
                        screen
                            .monitor
                            .current
                            .as_ref()
                            .ok()
                            .and_then(|&input| settings.active(input))
                    })
                    .filter(|_| screen.reachable)
                {
                    result[usize::from(side == Computer::Pc)] += 1;
                }
                result
            });
            let canvas = ui.max_rect().expand2(vec2(20.0, 0.0));
            let canvas =
                Rect::from_min_max(canvas.min - vec2(0.0, 12.0), canvas.max + vec2(0.0, 20.0));
            let count = app.screens.len().max(1) as f32;
            for (index, fraction, color) in
                [(0, 0.2, rgb(43, 140, 255)), (1, 0.8, rgb(154, 91, 255))]
            {
                if activity[index] != 0 {
                    glow(
                        ui.painter(),
                        pos2(
                            canvas.left() + canvas.width() * fraction,
                            canvas.top() + 0.95 * canvas.height(),
                        ),
                        canvas.size() * vec2(0.75, 0.8),
                        color,
                        (26.0 * activity[index] as f32 / count) as u8,
                    );
                }
            }
            let spacing = ui.spacing().item_spacing.y;
            ui.spacing_mut().item_spacing.y = 0.0;
            header(app, ui);
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.y = spacing;
            if app.editing {
                settings(app, ui);
            } else {
                desk(app, ui, activity);
            }
        });
    confirm_test(app, ctx);
}

fn header(app: &mut App, ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let settings_pos = pos2(rect.right() - 19.0, rect.center().y);
    let refresh_pos = settings_pos - vec2(46.0, 0.0);
    let dot = if app.busy {
        BLUE
    } else if app.status.starts_with("Could not") || app.status.contains("do not answer") {
        RED
    } else {
        GREEN
    };
    ui.painter()
        .circle_filled(rect.left_center() + vec2(6.5, 0.0), 4.5, dot);
    let status = if app.dry_run {
        format!("{} · Dry run", app.status)
    } else {
        app.status.clone()
    };
    let text_rect = Rect::from_min_max(
        rect.min + vec2(22.0, 0.0),
        pos2(refresh_pos.x - 50.0, rect.bottom()),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.add(egui::Label::new(RichText::new(status).size(14.0).color(MUTED)).truncate());
        },
    );
    let (label, glyph, fallback) = if app.editing {
        ("Back", '\u{e72b}', "‹")
    } else {
        ("Settings", '\u{e713}', "⚙")
    };
    if icon_button(ui, settings_pos, label, glyph, fallback, !app.busy) {
        if app.editing {
            app.editing = false;
        } else {
            app.begin_settings();
        }
    }
    if icon_button(
        ui,
        refresh_pos,
        "Look for the monitors again",
        '\u{e72c}',
        "↻",
        !app.busy,
    ) {
        app.scan(true, false);
    }
    if let Some(warning) = &app.warning {
        info(ui, refresh_pos - vec2(38.0, 0.0), warning.clone(), AMBER);
    }
    ui.add_space(6.0);
    let (progress, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.0), Sense::hover());
    if app.usb_learning || (app.busy && app.status != "Ready") {
        let x = (ui.input(|input| input.time) * 0.85).fract() as f32;
        let start = progress.left() + x * progress.width() * 0.75;
        ui.painter().rect_filled(
            Rect::from_min_size(
                pos2(start, progress.top()),
                vec2(progress.width() * 0.25, 2.0),
            ),
            1,
            BLUE,
        );
    }
}

fn icon_button(
    ui: &mut egui::Ui,
    center: Pos2,
    label: &str,
    glyph: char,
    fallback: &str,
    enabled: bool,
) -> bool {
    let rect = Rect::from_center_size(center, Vec2::splat(38.0));
    let response = ui.interact(
        rect,
        ui.id().with(label),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    ui.painter().circle_filled(
        center,
        19.0,
        if response.hovered() && enabled {
            rgb(47, 49, 56)
        } else {
            rgb(27, 29, 36)
        },
    );
    icon(
        ui.painter(),
        center,
        glyph,
        fallback,
        16.0,
        if enabled { rgb(198, 203, 216) } else { MUTED },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    response
        .on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn icon(
    painter: &egui::Painter,
    center: Pos2,
    glyph: char,
    fallback: &str,
    size: f32,
    color: Color32,
) {
    let family = FontFamily::Name("icons".into());
    let font = FontId::new(size, family);
    let available = painter.ctx().fonts(|fonts| fonts.has_glyph(&font, glyph));
    let (text, font) = if available {
        (glyph.to_string(), font)
    } else {
        (fallback.to_owned(), FontId::proportional(size))
    };
    painter.text(center, Align2::CENTER_CENTER, text, font, color);
}

fn info(ui: &mut egui::Ui, at: Pos2, text: String, color: Color32) {
    let rect = Rect::from_center_size(at, Vec2::splat(18.0));
    let response = ui.interact(
        rect,
        ui.id().with(("info", at.x as i32, at.y as i32)),
        Sense::hover(),
    );
    if response.hovered() {
        ui.painter().circle_filled(at, 8.0, BLUE);
    }
    ui.painter()
        .circle_stroke(at, 8.0, Stroke::new(1.3_f32, color));
    ui.painter().text(
        at,
        Align2::CENTER_CENTER,
        "i",
        semibold(11.0),
        if response.hovered() { TEXT } else { color },
    );
    response
        .on_hover_text(text)
        .on_hover_cursor(egui::CursorIcon::Help);
}

fn desk(app: &mut App, ui: &mut egui::Ui, activity: [usize; 2]) {
    if let Some(note) = platform::desktop_note() {
        ui.label(RichText::new(note).color(MUTED));
    }
    let mut action = None;
    let width = ui.available_width();
    egui::ScrollArea::both().show(ui, |ui| {
        let count = app.screens.len().max(1);
        let width = width.max(136.0 * count as f32);
        let (desk, _) = ui.allocate_exact_size(vec2(width, 429.0), Sense::hover());
        let painter = ui.painter().clone();
        let buttons = [Computer::Laptop, Computer::Pc].map(|side| {
            let left = desk.left()
                + if side == Computer::Pc {
                    (width + 16.0) / 2.0
                } else {
                    0.0
                };
            Rect::from_min_size(
                pos2(left, desk.top() + 333.0),
                vec2((width - 16.0) / 2.0, 96.0),
            )
        });
        let slot = width / count as f32;
        let mut cables = Vec::with_capacity(count * 2);
        let time = ui.input(|input| input.time);
        let moving = ui.input(|input| {
            input.viewport().focused.unwrap_or(false)
                && input
                    .pointer
                    .hover_pos()
                    .is_some_and(|point| desk.contains(point))
                && input.pointer.delta() != Vec2::ZERO
        });
        let activity_id = ui.id().with("desk-activity");
        let last_motion = ui.data_mut(|data| {
            if moving {
                data.insert_temp(activity_id, time);
            }
            data.get_temp::<f64>(activity_id)
        });
        let animate = ui.input(|input| input.viewport().focused.unwrap_or(false))
            && last_motion.is_some_and(|last| time - last < 1.5);
        for (index, screen) in app.screens.iter().enumerate() {
            let monitor = &screen.monitor;
            let Some(settings) = app.settings.monitors.get(&monitor.id) else {
                continue;
            };
            let x = desk.left() + slot * (index as f32 + 0.5);
            let tile = Rect::from_center_size(pos2(x, desk.top() + 95.0), vec2(slot - 16.0, 190.0));
            let active = monitor
                .current
                .as_ref()
                .ok()
                .and_then(|&input| settings.active(input))
                .filter(|_| screen.reachable);
            let color = active
                .map(side_color)
                .unwrap_or(Color32::from_rgb(90, 98, 120));
            let target = active.unwrap_or(app.this_computer()).other();
            let label = format!("Switch to {}", app.settings.label(target));
            let response = ui.interact(
                tile,
                ui.id().with(&monitor.id),
                if screen.reachable && !app.busy {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    screen.reachable && !app.busy,
                    &label,
                )
            });
            glow(&painter, tile.center(), tile.size() * 0.54, color, 25);
            let picture = tile.shrink(10.0);
            let scale = if response.hovered() && screen.reachable {
                1.04
            } else {
                1.0
            };
            if let Some(texture) = app.textures.get(&monitor.model) {
                let dim = texture.size_vec2();
                let size = dim * (picture.width() / dim.x).min(picture.height() / dim.y) * scale;
                painter.image(
                    texture.id(),
                    Rect::from_center_size(picture.center(), size),
                    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                    Color32::from_white_alpha(if screen.reachable { 255 } else { 102 }),
                );
            } else {
                let size =
                    vec2(240.0, 180.0) * ((tile.width() - 40.0) / 240.0).min(158.0 / 180.0) * scale;
                draw_monitor(&painter, Rect::from_center_size(picture.center(), size));
            }
            if response.hovered() || response.has_focus() {
                let hint = if screen.reachable {
                    label.as_str()
                } else {
                    "Not reachable from here"
                };
                let galley = painter.layout(
                    hint.into(),
                    semibold(13.0),
                    TEXT,
                    (tile.width() - 30.0).max(58.0),
                );
                let bounds =
                    Rect::from_center_size(tile.center(), galley.size() + vec2(28.0, 12.0));
                painter.rect(
                    bounds,
                    15,
                    Color32::from_rgba_unmultiplied(20, 24, 36, 230),
                    Stroke::new(1.0_f32, Color32::from_white_alpha(89)),
                    StrokeKind::Inside,
                );
                painter.galley(bounds.center() - galley.size() / 2.0, galley, TEXT);
            }
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                action = Some((target, Some(monitor.id.clone())));
            }
            let name = painter.layout(
                settings.name.clone(),
                semibold(15.0),
                TEXT,
                (slot - 60.0).max(65.0),
            );
            let left = x - (name.size().x + 40.0) / 2.0;
            let title_y = desk.top() + 205.0;
            painter.circle_filled(
                pos2(left + 4.0, title_y),
                4.0,
                if !screen.reachable {
                    MUTED
                } else if monitor.current.is_err() {
                    RED
                } else {
                    GREEN
                },
            );
            let name_width = name.size().x;
            painter.galley(pos2(left + 16.0, title_y - name.size().y / 2.0), name, TEXT);
            let summary = monitor_details(app, screen, settings, active);
            info(
                ui,
                pos2(left + 32.0 + name_width, title_y),
                summary.clone(),
                MUTED,
            );
            let port = if !screen.reachable {
                "Not reachable".to_owned()
            } else {
                monitor
                    .current
                    .as_ref()
                    .map(|input| port_name(*input))
                    .unwrap_or_else(|_| "No answer".into())
            };
            let text = painter.layout_no_wrap(port, semibold(13.0), TEXT);
            let chip = Rect::from_center_size(
                pos2(x, desk.top() + 236.0),
                vec2(text.size().x + 24.0, 25.0),
            );
            painter.rect(
                chip,
                11,
                SURFACE,
                Stroke::new(1.5_f32, color),
                StrokeKind::Inside,
            );
            painter.galley(chip.center() - text.size() / 2.0, text, TEXT);
            ui.interact(chip, ui.id().with((&monitor.id, "port")), Sense::hover())
                .on_hover_text(summary);
            for side in [Computer::Laptop, Computer::Pc] {
                let button = buttons[usize::from(side == Computer::Pc)];
                let start = button.center_top()
                    + vec2((index as f32 - (count - 1) as f32 / 2.0) * 26.0, 0.0);
                let end = chip.center_bottom();
                let mid = (start.y + end.y) / 2.0;
                cables.push((
                    [start, pos2(start.x, mid), pos2(end.x, mid), end],
                    side,
                    active == Some(side),
                ));
            }
        }
        for lit in [false, true] {
            for &(points, side, active) in &cables {
                if active == lit {
                    draw_cable(
                        &painter,
                        points,
                        side_color(side),
                        active,
                        if animate { time } else { 0.0 },
                    );
                }
            }
        }
        if animate && cables.iter().any(|(_, _, active)| *active) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        for (index, side) in [Computer::Laptop, Computer::Pc].into_iter().enumerate() {
            let label = app.settings.label(side);
            let rect = buttons[index];
            let response = ui.interact(
                rect,
                ui.id().with(side == Computer::Pc),
                if app.screens.iter().any(|screen| screen.reachable) && !app.busy {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let on = !app.screens.is_empty() && activity[index] == app.screens.len();
            let fill = if side == Computer::Laptop {
                [rgb(43, 140, 255), rgb(59, 91, 219)]
            } else {
                [rgb(154, 91, 255), rgb(192, 64, 143)]
            };
            painter.rect(
                rect,
                14,
                SURFACE,
                Stroke::new(1.0_f32, BORDER),
                StrokeKind::Inside,
            );
            if on {
                rounded_gradient(&painter, rect, fill);
            }
            if response.hovered() || response.has_focus() {
                painter.rect_filled(rect, 14, Color32::from_white_alpha(23));
            }
            let modifier = if cfg!(target_os = "macos") {
                "Control+Option"
            } else {
                "Ctrl+Alt"
            };
            let note = format!(
                "{modifier}+{}{}",
                index + 1,
                if side == app.this_computer() {
                    ", this computer"
                } else {
                    ""
                }
            );
            let label_text =
                painter.layout(label.into(), semibold(16.0), TEXT, rect.width() - 70.0);
            let note_text = painter.layout(
                note,
                FontId::proportional(13.0),
                TEXT.gamma_multiply(0.8),
                rect.width() - 70.0,
            );
            let block = 52.0 + label_text.size().x.max(note_text.size().x);
            let left = rect.center().x - block / 2.0;
            icon(
                &painter,
                pos2(left + 18.0, rect.center().y),
                if index == 0 { '\u{e7f8}' } else { '\u{e977}' },
                if index == 0 { "▱" } else { "▣" },
                36.0,
                TEXT,
            );
            let text_height = label_text.size().y + note_text.size().y + 3.0;
            let y = rect.center().y - text_height / 2.0;
            let title_height = label_text.size().y;
            painter.galley(pos2(left + 52.0, y), label_text, TEXT);
            painter.galley(pos2(left + 52.0, y + title_height + 3.0), note_text, TEXT);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, !app.busy, label)
            });
            if response
                .on_hover_text(format!("Switch every monitor to {label}"))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                action = Some((side, None));
            }
        }
    });
    if let Some((side, screen)) = action {
        app.switch(side, screen.as_deref(), false);
    }
}

fn monitor_details(
    app: &App,
    screen: &crate::app::Screen,
    settings: &crate::model::MonitorSettings,
    active: Option<Computer>,
) -> String {
    let inputs = settings
        .inputs
        .iter()
        .map(|&input| port_name(input))
        .collect::<Vec<_>>()
        .join(", ");
    let showing = active
        .map(|side| app.settings.label(side))
        .unwrap_or("Unknown");
    let ret = match settings.can_return {
        Some(true) => "This computer can bring it back",
        Some(false) => "Use the monitor’s own button to return",
        None => "Not tested yet",
    };
    let mut details =
        format!("Showing     {showing}\nInputs         {inputs}\nReturn        {ret}");
    if !screen.reachable {
        details.push_str("\n\nUse the monitor’s own Input Source menu.");
    } else if screen.monitor.current.is_err() {
        details.push_str("\n\nTurn on DDC/CI in the monitor’s own menu.");
    }
    details
}

fn draw_monitor(painter: &egui::Painter, rect: Rect) {
    let unit = rect.width() / 240.0;
    let display = Rect::from_min_size(rect.min, vec2(240.0, 140.0) * unit);
    painter.rect(
        display,
        5,
        rgb(10, 12, 18),
        Stroke::new(1.5_f32, rgb(74, 82, 104)),
        StrokeKind::Inside,
    );
    let inner = display.shrink(5.0 * unit);
    rounded_gradient(painter, inner, [rgb(42, 51, 82), rgb(22, 26, 40)]);
    painter.rect_filled(
        Rect::from_center_size(
            rect.center_bottom() - vec2(0.0, 24.0 * unit),
            vec2(26.0, 32.0) * unit,
        ),
        0,
        rgb(58, 65, 87),
    );
    painter.rect_filled(
        Rect::from_center_size(
            rect.center_bottom() - vec2(0.0, 4.0 * unit),
            vec2(96.0, 8.0) * unit,
        ),
        4,
        rgb(74, 82, 104),
    );
}

fn draw_cable(painter: &egui::Painter, points: [Pos2; 4], color: Color32, active: bool, time: f64) {
    let stroke = |width, color| {
        painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
            points,
            false,
            Color32::TRANSPARENT,
            Stroke::new(width, color),
        ));
    };
    if !active {
        stroke(1.5_f32, rgb(53, 60, 78));
        return;
    }
    stroke(10.0_f32, alpha(color, 14));
    stroke(3.0_f32, color);
    let curve = egui::epaint::CubicBezierShape::from_points_stroke(
        points,
        false,
        Color32::TRANSPARENT,
        Stroke::NONE,
    );
    let path = curve.flatten(Some(0.35));
    let mut distance = (16.0 - (time * 19.0) as f32 % 16.0) % 16.0;
    for edge in path.windows(2) {
        let length = edge[0].distance(edge[1]);
        if length <= 0.001 {
            continue;
        }
        while distance <= length {
            painter.circle_filled(
                edge[0].lerp(edge[1], distance / length),
                1.5,
                Color32::WHITE,
            );
            distance += 16.0;
        }
        distance -= length;
    }
}

fn glow(painter: &egui::Painter, origin: Pos2, radius: Vec2, color: Color32, opacity: u8) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(origin, alpha(color, opacity));
    for step in 0..=32 {
        let angle = step as f32 * std::f32::consts::TAU / 32.0;
        mesh.colored_vertex(origin + Vec2::angled(angle) * radius, alpha(color, 0));
        if step != 0 {
            mesh.add_triangle(0, step, step + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn rounded_gradient(painter: &egui::Painter, rect: Rect, colors: [Color32; 2]) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), colors[0].lerp_to_gamma(colors[1], 0.5));
    let radius = 13.0_f32.min(rect.height() / 4.0);
    for (corner, center) in [
        rect.right_top() + vec2(-radius, radius),
        rect.right_bottom() - Vec2::splat(radius),
        rect.left_bottom() + vec2(radius, -radius),
        rect.left_top() + Vec2::splat(radius),
    ]
    .into_iter()
    .enumerate()
    {
        for step in 0..=8 {
            let angle = (corner as f32 - 1.0 + step as f32 / 8.0) * std::f32::consts::FRAC_PI_2;
            let point = center + Vec2::angled(angle) * radius;
            let offset = ((point.x - rect.left()) / rect.width()
                + (point.y - rect.top()) / rect.height())
                / 2.0;
            mesh.colored_vertex(point, colors[0].lerp_to_gamma(colors[1], offset));
            let index = mesh.vertices.len() as u32 - 1;
            if index > 1 {
                mesh.add_triangle(0, index - 1, index);
            }
        }
    }
    mesh.add_triangle(0, mesh.vertices.len() as u32 - 1, 1);
    painter.add(egui::Shape::mesh(mesh));
}

fn side_color(side: Computer) -> Color32 {
    if side == Computer::Laptop {
        BLUE
    } else {
        PURPLE
    }
}
fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}
fn alpha(color: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
}

fn port_name(input: u8) -> String {
    match input {
        1 => "VGA1",
        2 => "VGA2",
        3 => "DVI1",
        4 => "DVI2",
        15 => "DP1",
        16 => "DP2",
        17 => "HDMI1",
        18 => "HDMI2",
        27 => "USB-C",
        _ => return format!("Input {input}"),
    }
    .into()
}

fn settings(app: &mut App, ui: &mut egui::Ui) {
    let mut requested_test = None;
    let mut requested_photo = None;
    let mut learn = false;
    let mut redetect = false;
    let mut save = false;
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.label(RichText::new("Computers").color(MUTED));
        ui.columns(2, |columns| {
            columns[0].add_sized([columns[0].available_width(), 30.0], egui::TextEdit::singleline(&mut app.draft.laptop_name))
                .on_hover_text("Name of the left computer");
            columns[1].add_sized([columns[1].available_width(), 30.0], egui::TextEdit::singleline(&mut app.draft.pc_name))
                .on_hover_text("Name of the right computer");
        });
        ui.add_space(10.0);
        ui.label(RichText::new("Monitors and their input for each computer").color(MUTED))
            .on_hover_text("Click a picture to try another photo. Test checks if this computer can bring back the monitor.");
        for screen in &app.screens {
            let id = &screen.monitor.id;
            let Some(monitor) = app.draft.monitors.get_mut(id) else { continue };
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 52.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let input_width = ((ui.available_width() - 294.0) / 2.0).clamp(94.0, 130.0);
                let name_width = (ui.available_width() - 194.0 - 2.0 * input_width).max(94.0);
                let response = if let Some(texture) = app.textures.get(&screen.monitor.model) {
                    let size = texture.size_vec2();
                    let size = size * (70.0 / size.x).min(44.0 / size.y);
                    ui.add_sized([84.0, 52.0], egui::Button::image(egui::Image::new((texture.id(), size))))
                } else {
                    ui.add_sized([84.0, 52.0], egui::Button::new("▣"))
                };
                if response.on_hover_text("Try another photo").clicked() && !app.dry_run {
                    requested_photo = Some(screen.monitor.model.clone());
                }
                ui.add_sized([name_width, 30.0], egui::TextEdit::singleline(&mut monitor.name))
                    .on_hover_text("Name shown for this monitor");
                input_control(ui, (id, "laptop"), &mut monitor.laptop, &monitor.inputs, &app.draft.laptop_name, input_width);
                input_control(ui, (id, "pc"), &mut monitor.pc, &monitor.inputs, &app.draft.pc_name, input_width);
                if ui.add_enabled(!app.busy && screen.reachable,
                    egui::Button::new("Test").min_size(vec2(62.0, 31.0)))
                    .on_hover_text("Switches this monitor away and checks if this computer can bring it back.").clicked() {
                    requested_test = Some(id.clone());
                }
            });
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("This computer is").on_hover_text("Used by the USB switch and hands-off detection.");
            let automatic = format!("Automatic ({})", app.settings.label(app.this_computer()));
            let selected = app.draft.this_computer.map(|side| app.draft.label(side)).unwrap_or(&automatic).to_owned();
            let width = ui.available_width();
            egui::ComboBox::from_id_salt("this-computer").selected_text(selected).width(width).show_ui(ui, |ui| {
                ui.selectable_value(&mut app.draft.this_computer, None, automatic);
                ui.selectable_value(&mut app.draft.this_computer, Some(Computer::Laptop), &app.draft.laptop_name);
                ui.selectable_value(&mut app.draft.this_computer, Some(Computer::Pc), &app.draft.pc_name);
            });
        });
        ui.add_space(8.0);
        ui.columns(2, |columns| {
            columns[0].horizontal(|ui| {
                toggle(ui, &mut app.draft.follow_usb, "Follow a USB switch", true)
                    .on_hover_text("Switches the monitors when the learned USB devices move between computers.");
                if !app.draft.usb_ids.is_empty() && !app.usb_learning {
                    learn = ui.small_button("↻").on_hover_text("Learn the USB switch again").clicked();
                }
            });
            toggle(&mut columns[1], &mut app.startup_draft,
                if cfg!(windows) { "Start with Windows" } else { "Start at login" },
                !app.dry_run && platform::desktop_note().is_none())
                .on_hover_text("Starts in the tray.");
        });
        toggle(ui, &mut app.draft.web_photos, "Monitor photos from the web", true)
            .on_hover_text("Searches Bing with the monitor model name and stores the image locally.");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            save = ui.add_sized([110.0, 34.0], egui::Button::new("Save").fill(rgb(49, 109, 235)).corner_radius(14)).clicked();
            redetect = ui.add_enabled(!app.busy, egui::Button::new("Re-detect").min_size(vec2(88.0, 34.0)).corner_radius(14))
                .on_hover_text("Forgets the monitors shown here and sets them up again.").clicked();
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

fn toggle(ui: &mut egui::Ui, enabled: &mut bool, label: &str, editable: bool) -> egui::Response {
    let text = ui.painter().layout_no_wrap(
        label.into(),
        FontId::proportional(13.0),
        if editable { TEXT } else { MUTED },
    );
    let (bounds, mut response) = ui.allocate_exact_size(
        vec2(50.0 + text.size().x, 22.0),
        if editable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if response.clicked() {
        *enabled = !*enabled;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, editable, *enabled, label)
    });
    let track = Rect::from_min_size(bounds.min, vec2(40.0, 22.0));
    ui.painter().rect_filled(
        track,
        11,
        if *enabled {
            rgb(59, 123, 240)
        } else {
            rgb(60, 66, 80)
        },
    );
    ui.painter().circle_filled(
        track.left_center() + vec2(if *enabled { 29.0 } else { 11.0 }, 0.0),
        8.0,
        TEXT,
    );
    ui.painter().galley(
        bounds.left_center() + vec2(50.0, -text.size().y / 2.0),
        text,
        TEXT,
    );
    response
}

fn input_control(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    input: &mut u8,
    options: &[u8],
    computer: &str,
    width: f32,
) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(port_name(*input))
        .width(width)
        .show_ui(ui, |ui| {
            for &value in options {
                ui.selectable_value(input, value, port_name(value))
                    .on_hover_text(input_name(value));
            }
            ui.horizontal(|ui| {
                ui.label("Input number");
                ui.add(egui::DragValue::new(input).range(1..=255));
            });
        })
        .response
        .on_hover_text(format!("Input for {computer}"));
}

fn confirm_test(app: &mut App, ctx: &egui::Context) {
    let Some(id) = app.confirm_test.clone() else {
        return;
    };
    egui::Modal::new(egui::Id::new("return-test")).show(ctx, |ui| {
        ui.set_max_width(380.0);
        ui.heading("Test one monitor");
        ui.label("This sends the selected monitor to the other input and tries to bring it back.");
        ui.label("If the screen stays black, use the monitor’s own Input Source menu to return.");
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!app.busy, egui::Button::new("Switch and test"))
                .clicked()
            {
                app.confirm_test = None;
                app.start_test(id);
            }
            if ui.button("Cancel").clicked() {
                app.confirm_test = None;
            }
        });
    });
}
