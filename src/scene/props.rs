use super::{Camera, Desk, Layers, Panel, Point};
use crate::{app::App, model::DeviceId};
use eframe::egui::{self, pos2, Color32, Mesh, Painter, Shape, Stroke, Vec2};

const EDGE: Color32 = Color32::from_rgb(79, 83, 90);
const DARK_EDGE: Color32 = Color32::from_rgb(32, 36, 43);
const METAL: [Color32; 3] = [
    Color32::from_rgb(76, 81, 87),
    Color32::from_rgb(43, 47, 54),
    Color32::from_rgb(54, 59, 66),
];

fn round_rect(x: [f32; 2], z: [f32; 2], y: f32, radius: f32) -> Vec<Point> {
    let centers = [
        (x[1] - radius, z[0] + radius),
        (x[1] - radius, z[1] - radius),
        (x[0] + radius, z[1] - radius),
        (x[0] + radius, z[0] + radius),
    ];
    centers
        .into_iter()
        .enumerate()
        .flat_map(|(corner, (x, z))| {
            (0..=5).map(move |index| {
                let angle =
                    (corner as f32 - 1.0 + index as f32 / 5.0) * std::f32::consts::FRAC_PI_2;
                let (sin, cos) = angle.sin_cos();
                Point::new(x + cos * radius, y, z + sin * radius)
            })
        })
        .collect()
}

fn side_ring(
    layers: &mut Layers,
    top: &[Point],
    bottom: &[Point],
    light: Color32,
    shadow: Color32,
) {
    for (i, a) in top.iter().enumerate() {
        let j = (i + 1) % top.len();
        let edge = top[j];
        let delta = (edge.x - a.x).hypot(edge.z - a.z).max(0.001);
        let normal = Vec2::new((edge.z - a.z) / delta, (a.x - edge.x) / delta);
        let illumination = (0.52 + normal.dot(Vec2::new(-0.58, 0.45)) * 0.51).clamp(0.0, 1.0);
        let color = shadow.lerp_to_gamma(light, illumination);
        layers.surface(&[*a, edge, bottom[j], bottom[i]], color, Stroke::NONE);
    }
}

fn texture(painter: &Painter) -> egui::TextureHandle {
    let key = egui::Id::new("msplus-desk-surface");
    if let Some(texture) = painter
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(key))
    {
        return texture;
    }
    let mut pixels = Vec::with_capacity(384 * 192);
    for y in 0..192 {
        for x in 0..384 {
            let u = x as f32 / 383.0;
            let v = y as f32 / 191.0;
            let hash = (x as u32 * 31_337 + y as u32 * 98_173).wrapping_mul(2_654_435_761);
            let grain = (hash >> 28) as f32 / 15.0 - 0.5;
            let softness =
                (1.0 - ((u - 0.37) * 0.92).powi(2) - ((v - 0.29) * 0.65).powi(2)).max(0.0);
            let brushed = ((y as f32 * 1.7 + u * 6.0).sin() + (y as f32 * 0.69).sin()) * 0.6;
            let light = (29.0 + softness * 21.0 + grain * 6.0 + brushed) as u8;
            pixels.push(Color32::from_rgb(light, light + 2, light + 5));
        }
    }
    let texture = painter.ctx().load_texture(
        "Desk matte",
        egui::ColorImage {
            size: [384, 192],
            pixels,
        },
        egui::TextureOptions::LINEAR,
    );
    painter
        .ctx()
        .data_mut(|data| data.insert_temp(key, texture.clone()));
    texture
}

fn desk_top(painter: &Painter, camera: Camera, points: &[Point], desk: Desk) {
    let tile = texture(painter);
    let mut mesh = Mesh::with_texture(tile.id());
    for point in points {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: camera.project(*point),
            uv: pos2(
                (point.x + desk.width / 2.0) / desk.width,
                (point.z - desk.back) / (desk.front - desk.back),
            ),
            color: Color32::WHITE,
        });
    }
    for index in 1..points.len() as u32 - 1 {
        mesh.add_triangle(0, index, index + 1);
    }
    painter.add(Shape::mesh(mesh));
}

pub(super) fn foot_shadow(
    painter: &Painter,
    camera: Camera,
    x: f32,
    z: f32,
    size: Vec2,
    opacity: u8,
) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(
        camera.project(Point::new(x, 0.006, z)),
        Color32::from_black_alpha(opacity),
    );
    for ring in 1..=4 {
        let ratio = ring as f32 / 4.0;
        let alpha = (f32::from(opacity) * (1.0 - ratio).powi(2)) as u8;
        for n in 0..24 {
            let (sin, cos) = (n as f32 * std::f32::consts::TAU / 24.0).sin_cos();
            let point = Point::new(x + cos * size.x * ratio, 0.006, z + sin * size.y * ratio);
            mesh.colored_vertex(camera.project(point), Color32::from_black_alpha(alpha));
        }
        for i in 0..24 {
            let index = 1 + (ring - 1) * 24 + i;
            let next = 1 + (ring - 1) * 24 + (i + 1) % 24;
            if ring == 1 {
                mesh.add_triangle(0, index, next);
            } else {
                mesh.add_triangle(index - 24, index, next);
                mesh.add_triangle(index - 24, next, next - 24);
            }
        }
    }
    painter.add(Shape::mesh(mesh));
}

pub(super) fn furniture(layers: &mut Layers, painter: &Painter, desk: Desk) {
    let left = -desk.width / 2.0;
    let right = desk.width / 2.0;
    let dark = [
        Color32::from_rgb(50, 54, 60),
        Color32::from_rgb(30, 33, 38),
        Color32::from_rgb(46, 49, 55),
    ];
    let xs = [left + 0.27, right - 0.43];
    let zs = [desk.back + 0.22, desk.front - 0.33];
    for x in xs {
        for z in zs {
            layers.cuboid(
                Point::new(x, -1.81, z),
                Point::new(x + 0.16, -0.16, z + 0.12),
                dark,
            );
            layers.cuboid(
                Point::new(x - 0.018, -1.84, z - 0.017),
                Point::new(x + 0.18, -1.79, z + 0.14),
                [DARK_EDGE; 3],
            );
            layers.line(
                Point::new(x + 0.007, -1.79, z + 0.121),
                Point::new(x + 0.007, -0.155, z + 0.121),
                Stroke::new(0.65_f32, EDGE.gamma_multiply(0.62)),
            );
            layers.cuboid(
                Point::new(x - 0.07, -0.26, z - 0.08),
                Point::new(x + 0.23, -0.14, z + 0.20),
                dark,
            );
        }
        layers.cuboid(
            Point::new(x, -0.35, zs[0]),
            Point::new(x + 0.15, -0.25, zs[1] + 0.1),
            dark,
        );
    }
    layers.cuboid(
        Point::new(xs[0] - 0.03, -0.33, zs[0]),
        Point::new(xs[1] + 0.19, -0.23, zs[0] + 0.10),
        dark,
    );
    layers.render(painter);
    let bottom = round_rect([left, right], [desk.back, desk.front], -0.143, 0.17);
    let lip = round_rect([left, right], [desk.back, desk.front], -0.028, 0.17);
    let top = round_rect(
        [left + 0.052, right - 0.052],
        [desk.back + 0.052, desk.front - 0.052],
        0.0,
        0.15,
    );
    side_ring(
        layers,
        &lip,
        &bottom,
        Color32::from_rgb(55, 57, 62),
        Color32::from_rgb(18, 21, 26),
    );
    side_ring(
        layers,
        &top,
        &lip,
        Color32::from_rgb(74, 78, 85),
        Color32::from_rgb(43, 47, 53),
    );
    layers.render(painter);
    desk_top(painter, layers.camera, &top, desk);
    layers.surface(
        &top,
        Color32::TRANSPARENT,
        Stroke::new(0.9_f32, Color32::from_rgb(65, 70, 78)),
    );

    let liner = round_rect([left + 0.36, right - 0.36], [-0.49, 0.80], 0.004, 0.08);
    layers.surface(
        &liner,
        Color32::from_rgba_unmultiplied(22, 26, 31, 82),
        Stroke::new(0.65_f32, Color32::from_rgb(78, 86, 94)),
    );
    layers.render(painter);
    let markings = Stroke::new(0.55_f32, Color32::from_rgba_unmultiplied(144, 159, 174, 36));
    for index in 0..=12 {
        let x = left + 0.56 + (desk.width - 1.12) * index as f32 / 12.0;
        layers.line(
            Point::new(x, 0.008, -0.41),
            Point::new(x, 0.008, 0.70),
            markings,
        );
    }
    for z in [-0.41, -0.13, 0.14, 0.42, 0.70] {
        layers.line(
            Point::new(left + 0.56, 0.008, z),
            Point::new(right - 0.56, 0.008, z),
            markings,
        );
    }
    layers.render(painter);
}

fn body(
    layers: &mut Layers,
    x: [f32; 2],
    z: [f32; 2],
    floor: f32,
    ceiling: f32,
    corner: f32,
    metal: [Color32; 3],
) {
    let band = (ceiling - floor).min(0.035) * 0.72;
    let top = round_rect(
        [x[0] + band, x[1] - band],
        [z[0] + band, z[1] - band],
        ceiling,
        corner * 0.7,
    );
    let seam = round_rect(x, z, ceiling - band, corner);
    let bottom = round_rect(x, z, floor, corner);
    side_ring(
        layers,
        &seam,
        &bottom,
        metal[1],
        metal[2].gamma_multiply(0.63),
    );
    side_ring(layers, &top, &seam, metal[0], metal[2]);
    layers.surface(
        &top,
        metal[0].gamma_multiply(0.77),
        Stroke::new(0.5_f32, metal[2]),
    );
}

fn arm(layers: &mut Layers, start: Point, end: Point, width: f32) {
    let direction = Vec2::new(end.x - start.x, end.z - start.z).normalized();
    let side = Vec2::new(-direction.y, direction.x);
    layers.solid(
        |right, top, far| {
            let base = if far { end } else { start };
            let offset = side * width * if right { 0.5 } else { -0.5 };
            Point::new(
                base.x + offset.x,
                base.y + if top { 0.018 } else { -0.018 },
                base.z + offset.y,
            )
        },
        METAL,
    );
}

pub(super) fn stand(layers: &mut Layers, panel: Panel, index: usize, model: Option<&str>) {
    let x = panel.center.x;
    let width = panel.width.clamp(0.52, 1.65);
    let mount = panel.point(0.0, -panel.height * 0.20, -0.11);
    let three_feet = match model {
        Some(model) if model.contains("QG240Y") => true,
        Some(model) if model.contains("GW2480") || model.contains("MP241X") => false,
        _ => index % 3 == 1,
    };
    if three_feet {
        let base = Point::new(x, 0.105, -0.25);
        for foot in [
            Point::new(x - width * 0.38, 0.037, 0.29),
            Point::new(x + width * 0.38, 0.037, 0.29),
            Point::new(x, 0.034, -0.46),
        ] {
            arm(layers, base, foot, 0.071);
            body(
                layers,
                [foot.x - 0.065, foot.x + 0.065],
                [foot.z - 0.064, foot.z + 0.067],
                0.015,
                0.036,
                0.028,
                [DARK_EDGE; 3],
            );
        }
        body(
            layers,
            [x - 0.073, x + 0.073],
            [-0.36, -0.17],
            0.08,
            mount.y,
            0.044,
            METAL,
        );
    } else {
        let half = width * if index.is_multiple_of(3) { 0.29 } else { 0.27 };
        body(
            layers,
            [x - half, x + half],
            [-0.35, 0.28],
            0.015,
            0.081,
            0.10,
            METAL,
        );
        body(
            layers,
            [x - 0.102, x + 0.102],
            [-0.345, -0.145],
            0.078,
            0.128,
            0.044,
            METAL,
        );
        body(
            layers,
            [x - 0.071, x + 0.071],
            [-0.315, -0.168],
            0.12,
            mount.y,
            0.029,
            METAL,
        );
        layers.line(
            Point::new(x - 0.046, 0.125, -0.163),
            Point::new(x - 0.046, mount.y, -0.163),
            Stroke::new(0.65_f32, Color32::from_rgb(91, 96, 105)),
        );
    }
    arm(layers, Point::new(x, mount.y - 0.025, -0.29), mount, 0.17);
    body(
        layers,
        [mount.x - 0.13, mount.x + 0.13],
        [mount.z - 0.04, mount.z + 0.05],
        (mount.y - 0.12).max(0.12),
        mount.y + 0.12,
        0.023,
        METAL,
    );
}

pub(super) fn display(
    camera: Camera,
    app: &App,
    screen: Option<&crate::app::Screen>,
    panel: Panel,
    selected: bool,
) -> Vec<Shape> {
    let mut layers = Layers {
        camera,
        commands: Vec::new(),
    };
    let frame = [
        Color32::from_rgb(74, 79, 87),
        Color32::from_rgb(34, 38, 44),
        Color32::from_rgb(51, 57, 65),
    ];
    let outer = panel.face(0.0, 0.034);
    let edge = panel.face(0.011, 0.055);
    let rear = panel.face(0.023, -0.082);
    layers.surface(&rear, frame[1], Stroke::NONE);
    for side in 0..4 {
        let next = (side + 1) % 4;
        let shade = if side == 0 {
            frame[0]
        } else if side == 2 {
            frame[1]
        } else {
            frame[2]
        };
        layers.surface(
            &[rear[side], rear[next], outer[next], outer[side]],
            shade.gamma_multiply(0.83),
            Stroke::NONE,
        );
        layers.surface(
            &[outer[side], outer[next], edge[next], edge[side]],
            shade,
            Stroke::NONE,
        );
    }
    let fill = panel.face(0.010, 0.055);
    let edge_stroke = if selected {
        Stroke::new(1.4_f32, Color32::from_rgb(122, 209, 246))
    } else {
        Stroke::new(0.68_f32, Color32::from_rgb(91, 97, 107))
    };
    if selected {
        layers.surface(
            &fill,
            Color32::TRANSPARENT,
            Stroke::new(4.0_f32, Color32::from_rgba_unmultiplied(87, 175, 233, 42)),
        );
    }
    layers.surface(&fill, Color32::from_rgb(14, 18, 24), edge_stroke);
    let screen_uv = screen.and_then(|screen| app.screen_uv.get(&screen.monitor.model).copied());
    if let Some(texture) = screen.and_then(|screen| app.textures.get(&screen.monitor.model)) {
        let mut uv = screen_uv.unwrap_or([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        if panel.height > panel.width && texture.aspect_ratio() > 1.0 {
            uv.rotate_right(1);
        }
        layers.textured_screen(panel, texture.id(), uv);
    } else {
        layers.surface(
            &panel.face(0.03, 0.064),
            Color32::from_rgb(30, 44, 60),
            Stroke::NONE,
        );
    }
    let chin = -panel.height / 2.0 + 0.016;
    let led = panel.point(panel.width / 2.0 - 0.06, chin, 0.063);
    layers.add(
        &[led],
        Shape::circle_filled(
            layers.camera.project(led),
            1.1,
            Color32::from_rgb(144, 205, 173),
        ),
    );
    for offset in 0..4 {
        let x = panel.width / 2.0 - 0.155 - offset as f32 * 0.04;
        layers.line(
            panel.point(x, chin, 0.063),
            panel.point(x - 0.016, chin, 0.063),
            Stroke::new(0.6_f32, Color32::from_rgb(73, 81, 90)),
        );
    }
    layers
        .commands
        .into_iter()
        .map(|(_, shape)| shape)
        .collect()
}

pub(super) fn dock(layers: &mut Layers) {
    let x = [-0.36, 0.36];
    let z = [0.49, 0.80];
    body(
        layers,
        x,
        z,
        0.016,
        0.106,
        0.055,
        [
            Color32::from_rgb(84, 91, 100),
            Color32::from_rgb(38, 42, 49),
            Color32::from_rgb(52, 58, 65),
        ],
    );
    layers.cuboid(
        Point::new(-0.12, 0.102, 0.60),
        Point::new(0.12, 0.114, 0.735),
        METAL,
    );
    for index in 0..6 {
        let x = -0.27 + index as f32 * 0.092;
        let port = [
            Point::new(x - 0.028, 0.041, 0.802),
            Point::new(x + 0.028, 0.041, 0.802),
            Point::new(x + 0.028, 0.080, 0.802),
            Point::new(x - 0.028, 0.080, 0.802),
        ];
        layers.surface(
            &port,
            Color32::from_rgb(14, 19, 24),
            Stroke::new(0.55_f32, EDGE),
        );
        layers.line(
            Point::new(x - 0.017, 0.062, 0.807),
            Point::new(x + 0.012, 0.062, 0.807),
            Stroke::new(0.6_f32, Color32::from_rgb(119, 140, 160)),
        );
    }
    layers.line(
        Point::new(-0.10, 0.115, 0.647),
        Point::new(-0.001, 0.115, 0.647),
        Stroke::new(1.4_f32, Color32::from_rgb(111, 196, 236)),
    );
}

pub(super) fn route(
    layers: &mut Layers,
    app: &App,
    panel: Panel,
    source: DeviceId,
    wire: usize,
    active: bool,
) {
    let lane = app
        .settings
        .devices
        .iter()
        .position(|device| device.id == source)
        .unwrap_or(0);
    let lanes = app.settings.devices.len().max(1) as f32;
    let end = (lane as f32 + 0.5) / lanes * 0.5 - 0.25;
    let direction = if panel.center.x > 0.0 { 1.0 } else { -1.0 };
    let port = panel.point(
        direction * (panel.width * 0.27 + wire as f32 * 0.021),
        -panel.height * 0.43,
        -0.08,
    );
    let sway = port.x + direction * (0.27 + 0.037 * (wire % 4) as f32);
    let bend = Point::new(
        sway * 0.83 + end * 0.17,
        0.019,
        0.27 + 0.025 * (wire % 4) as f32,
    );
    let just_before = Point::new(sway + direction * 0.08, 0.021, 0.20);
    let just_after = Point::new(
        2.0 * bend.x - just_before.x,
        0.019,
        2.0 * bend.z - just_before.z,
    );
    layers.cable(
        &[
            [
                port,
                Point::new(sway, port.y - 0.02, -0.48),
                just_before,
                bend,
            ],
            [
                bend,
                just_after,
                Point::new(end + direction * 0.28, 0.021, 0.374),
                Point::new(end, 0.047, 0.498),
            ],
        ],
        active,
    );
    layers.cuboid(
        Point::new(end - 0.018, 0.024, 0.424),
        Point::new(end + 0.018, 0.057, 0.505),
        [
            Color32::from_rgb(59, 66, 75),
            Color32::from_rgb(22, 29, 36),
            Color32::from_rgb(40, 48, 56),
        ],
    );
}
