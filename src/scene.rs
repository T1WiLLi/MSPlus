//! The desk uses one perspective camera for the furniture, displays and
//! wiring. The projected screen quads are also the arrangement hit targets.

mod props;
use eframe::egui::{
    self, pos2, vec2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureId, Vec2,
};

use crate::{app::App, model::Placement};

#[derive(Clone, Copy)]
struct Point {
    x: f32,
    y: f32,
    z: f32,
}

impl Point {
    fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    fn mix(self, other: Self, amount: f32) -> Self {
        Self::new(
            self.x + (other.x - self.x) * amount,
            self.y + (other.y - self.y) * amount,
            self.z + (other.z - self.z) * amount,
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub struct View {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub pan: Vec2,
}

impl Default for View {
    fn default() -> Self {
        Self {
            yaw: -0.065,
            pitch: 0.27,
            zoom: 1.0,
            pan: Vec2::ZERO,
        }
    }
}

impl View {
    pub fn orbit(&mut self, delta: Vec2) {
        self.yaw = (self.yaw - delta.x * 0.005).clamp(-0.52, 0.52);
        self.pitch = (self.pitch + delta.y * 0.004).clamp(0.12, 0.50);
    }
}

#[derive(Clone, Copy)]
struct Camera {
    view: View,
    distance: f32,
    origin: Pos2,
    scale: f32,
}

impl Camera {
    fn new(view: View, area: Rect, desk: Desk) -> Self {
        let mut camera = Self {
            view,
            distance: 3.6 + desk.width * 0.62,
            origin: Pos2::ZERO,
            scale: 1.0,
        };
        let mut min = vec2(f32::MAX, f32::MAX);
        let mut max = vec2(f32::MIN, f32::MIN);
        for x in [-desk.width / 2.0, desk.width / 2.0] {
            for y in [-0.67, desk.top + 0.14] {
                for z in [desk.back, desk.front] {
                    let projected = camera.project(Point::new(x, y, z)).to_vec2();
                    min = min.min(projected);
                    max = max.max(projected);
                }
            }
        }
        let size = max - min;
        camera.scale =
            ((area.width() * 0.97 / size.x).min(area.height() * 1.12 / size.y)) * view.zoom;
        camera.origin = area.center() - (min + max) * (0.5 * camera.scale)
            + vec2(0.0, area.height() * 0.045)
            + view.pan;
        camera
    }

    fn rotate(self, point: Point) -> Point {
        let (yaw_s, yaw_c) = self.view.yaw.sin_cos();
        let (pitch_s, pitch_c) = self.view.pitch.sin_cos();
        let x = point.x * yaw_c - point.z * yaw_s;
        let z = point.z * yaw_c + point.x * yaw_s;
        Point::new(
            x,
            point.y * pitch_c - z * pitch_s,
            z * pitch_c + point.y * pitch_s,
        )
    }

    fn project(self, point: Point) -> Pos2 {
        let rotated = self.rotate(point);
        let perspective = self.distance / (self.distance - rotated.z).max(0.45);
        self.origin + vec2(rotated.x, -rotated.y) * (self.scale * perspective)
    }
}

#[derive(Clone, Copy)]
struct Desk {
    left: f32,
    bottom: f32,
    midpoint: f32,
    unit: f32,
    width: f32,
    top: f32,
    front: f32,
    back: f32,
}

impl Desk {
    fn new(positions: &[Placement]) -> Self {
        let left = positions
            .iter()
            .map(|p| p.x as f32)
            .fold(f32::MAX, f32::min);
        let right = positions
            .iter()
            .map(|p| p.x as f32 + p.width as f32)
            .fold(f32::MIN, f32::max);
        let top = positions
            .iter()
            .map(|p| p.y as f32)
            .fold(f32::MAX, f32::min);
        let bottom = positions
            .iter()
            .map(|p| p.y as f32 + p.height as f32)
            .fold(f32::MIN, f32::max);
        let unit = 1.0 / (bottom - top).max(1000.0);
        Self {
            left,
            bottom,
            midpoint: (right - left) * unit / 2.0,
            unit,
            width: ((right - left) * unit + 1.0).max(3.0),
            top: (bottom - top) * unit + 0.48,
            front: 1.1,
            back: -0.68,
        }
    }

    fn monitor(self, placement: &Placement) -> Panel {
        let width = (placement.width as f32 * self.unit - 0.065).max(0.20);
        let height = (placement.height as f32 * self.unit - 0.04).max(0.20);
        let x = (placement.x as f32 + placement.width as f32 / 2.0 - self.left) * self.unit
            - self.midpoint;
        let y = (self.bottom - placement.y as f32 - placement.height as f32) * self.unit + 0.43;
        Panel {
            width,
            height,
            center: Point::new(x, y + height / 2.0, -0.12),
            angle: (-x * 0.12).clamp(-0.22, 0.22),
        }
    }
}

#[derive(Clone, Copy)]
struct Panel {
    width: f32,
    height: f32,
    center: Point,
    angle: f32,
}

impl Panel {
    fn point(self, x: f32, y: f32, z: f32) -> Point {
        let (sine, cosine) = self.angle.sin_cos();
        Point::new(
            self.center.x + x * cosine + z * sine,
            self.center.y + y,
            self.center.z - x * sine + z * cosine,
        )
    }

    fn face(self, border: f32, z: f32) -> [Point; 4] {
        let x = self.width / 2.0 - border;
        let y = self.height / 2.0 - border;
        [
            self.point(-x, y, z),
            self.point(x, y, z),
            self.point(x, -y, z),
            self.point(-x, -y, z),
        ]
    }
}

struct Layers {
    camera: Camera,
    commands: Vec<(f32, Shape)>,
}

impl Layers {
    fn render(&mut self, painter: &Painter) {
        self.commands
            .sort_by(|left, right| left.0.total_cmp(&right.0));
        painter.extend(self.commands.drain(..).map(|(_, shape)| shape));
    }

    fn add(&mut self, points: &[Point], shape: Shape) {
        let z = points
            .iter()
            .map(|&point| self.camera.rotate(point).z)
            .sum::<f32>()
            / points.len() as f32;
        self.commands.push((z, shape));
    }

    fn surface(&mut self, points: &[Point], shade: Color32, stroke: Stroke) {
        let projected: Vec<_> = points
            .iter()
            .map(|&point| self.camera.project(point))
            .collect();
        if shade != Color32::TRANSPARENT {
            let mut mesh = Mesh::default();
            for &point in &projected {
                mesh.colored_vertex(point, shade);
            }
            for index in 1..projected.len() as u32 - 1 {
                mesh.add_triangle(0, index, index + 1);
            }
            self.add(points, Shape::mesh(mesh));
        }
        if stroke.width > 0.0 {
            self.add(points, Shape::closed_line(projected, stroke));
        }
    }

    fn line(&mut self, a: Point, b: Point, stroke: Stroke) {
        let segment = [self.camera.project(a), self.camera.project(b)];
        self.add(&[a, b], Shape::line_segment(segment, stroke));
    }

    fn cuboid(&mut self, min: Point, max: Point, shades: [Color32; 3]) {
        self.solid(
            |x, y, z| {
                Point::new(
                    if x { max.x } else { min.x },
                    if y { max.y } else { min.y },
                    if z { max.z } else { min.z },
                )
            },
            shades,
        );
    }

    fn solid(&mut self, vertex: impl Fn(bool, bool, bool) -> Point, shades: [Color32; 3]) {
        let a = vertex(false, false, false);
        let b = vertex(true, false, false);
        let c = vertex(true, false, true);
        let d = vertex(false, false, true);
        let e = vertex(false, true, false);
        let f = vertex(true, true, false);
        let g = vertex(true, true, true);
        let h = vertex(false, true, true);
        for (face, shade) in [
            ([a, b, c, d], shades[1].gamma_multiply(0.66)),
            ([e, f, g, h], shades[0]),
            ([a, b, f, e], shades[1].gamma_multiply(0.78)),
            ([d, c, g, h], shades[1]),
            ([a, d, h, e], shades[2]),
            ([b, c, g, f], shades[2].gamma_multiply(0.83)),
        ] {
            self.surface(&face, shade, Stroke::NONE);
        }
    }

    fn textured_screen(&mut self, panel: Panel, texture: TextureId, uv: [[f32; 2]; 4]) {
        let corners = panel.face(0.028, 0.064);
        let mut mesh = Mesh::with_texture(texture);
        const STEPS: u32 = 5;
        let point_uv = |index: usize| {
            let [u, v] = uv[index];
            pos2(u, v)
        };
        for y in 0..=STEPS {
            for x in 0..=STEPS {
                let u = x as f32 / STEPS as f32;
                let v = y as f32 / STEPS as f32;
                let position = corners[0]
                    .mix(corners[1], u)
                    .mix(corners[3].mix(corners[2], u), v);
                let uv = point_uv(0)
                    .lerp(point_uv(1), u)
                    .lerp(point_uv(3).lerp(point_uv(2), u), v);
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: self.camera.project(position),
                    uv,
                    color: Color32::WHITE,
                });
                if x != 0 && y != 0 {
                    let a = y * (STEPS + 1) + x;
                    mesh.add_triangle(a, a - 1, a - STEPS - 2);
                    mesh.add_triangle(a, a - STEPS - 2, a - STEPS - 1);
                }
            }
        }
        self.add(&corners, Shape::mesh(mesh));
    }

    fn cable(&mut self, segments: &[[Point; 4]], active: bool) {
        let mut samples = Vec::with_capacity(segments.len() * 25);
        for (segment, points) in segments.iter().enumerate() {
            for index in (if segment == 0 { 0 } else { 1 })..=24 {
                let t = index as f32 / 24.0;
                let a = points[0]
                    .mix(points[1], t)
                    .mix(points[1].mix(points[2], t), t);
                let b = points[1]
                    .mix(points[2], t)
                    .mix(points[2].mix(points[3], t), t);
                samples.push(a.mix(b, t));
            }
        }
        let path: Vec<_> = samples
            .iter()
            .map(|&point| self.camera.project(point))
            .collect();
        let shadow: Vec<_> = samples
            .iter()
            .map(|p| {
                self.camera
                    .project(Point::new(p.x + 0.012, 0.014, p.z + 0.015))
            })
            .collect();
        let highlight: Vec<_> = path.iter().map(|&point| point - vec2(0.18, 0.42)).collect();
        let casing = if active {
            Color32::from_rgb(42, 114, 151)
        } else {
            Color32::from_rgb(25, 30, 38)
        };
        let glint = if active {
            Color32::from_rgb(141, 205, 233)
        } else {
            Color32::from_rgb(78, 85, 96)
        };
        self.add(
            &samples,
            Shape::Vec(vec![
                Shape::line(shadow, Stroke::new(3.9_f32, Color32::from_black_alpha(104))),
                Shape::line(
                    path.clone(),
                    Stroke::new(3.7_f32, Color32::from_rgb(9, 12, 16)),
                ),
                Shape::line(path, Stroke::new(2.45_f32, casing)),
                Shape::line(highlight, Stroke::new(0.65_f32, glint)),
            ]),
        );
    }
}

pub struct Hit {
    pub id: String,
    quad: [Pos2; 4],
    depth: f32,
    x_axis: Vec2,
    y_axis: Vec2,
}

impl Hit {
    pub fn rotate_handle(&self, area: Rect) -> Rect {
        let bounds = area.shrink(16.0);
        let corner = self.quad[1] + vec2(4.0, -5.0);
        Rect::from_center_size(corner.clamp(bounds.min, bounds.max), vec2(26.0, 26.0))
    }

    pub fn contains(&self, point: Pos2) -> bool {
        let mut sides = (false, false);
        for index in 0..4 {
            let origin = self.quad[index];
            let edge = self.quad[(index + 1) % 4] - origin;
            let target = point - origin;
            let side = edge.x * target.y - edge.y * target.x;
            sides.0 |= side > 0.01;
            sides.1 |= side < -0.01;
        }
        !(sides.0 && sides.1)
    }

    pub fn desktop_delta(&self, delta: Vec2) -> Vec2 {
        let a = self.x_axis;
        let b = self.y_axis;
        let det = a.x * b.y - a.y * b.x;
        if det.abs() < 0.000_001 {
            return Vec2::ZERO;
        }
        vec2(
            (delta.x * b.y - delta.y * b.x) / det,
            (a.x * delta.y - a.y * delta.x) / det,
        )
    }
}

pub fn paint(
    painter: &Painter,
    area: Rect,
    app: &App,
    positions: &[Placement],
    reference: &[Placement],
    view: View,
    selected: Option<&str>,
) -> Vec<Hit> {
    if positions.is_empty() {
        return Vec::new();
    }
    let desk = Desk::new(reference);
    let camera = Camera::new(view, area, desk);
    let mut layers = Layers {
        camera,
        commands: Vec::new(),
    };
    let mut cabinets = Layers {
        camera,
        commands: Vec::new(),
    };

    let mut backdrop = Mesh::default();
    let center = area.center() - vec2(0.0, area.height() * 0.16);
    let corners = [
        area.left_top(),
        area.right_top(),
        area.right_bottom(),
        area.left_bottom(),
    ];
    backdrop.colored_vertex(center, Color32::from_rgb(39, 47, 59));
    for corner in corners {
        backdrop.colored_vertex(corner, Color32::from_rgb(20, 23, 28));
    }
    for triangle in [[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 1]] {
        backdrop.add_triangle(triangle[0], triangle[1], triangle[2]);
    }
    painter.add(Shape::mesh(backdrop));
    props::furniture(&mut layers, painter, desk);
    props::foot_shadow(painter, camera, 0.04, 0.66, vec2(0.56, 0.26), 95);
    for position in positions {
        let panel = desk.monitor(position);
        props::foot_shadow(
            painter,
            camera,
            panel.center.x + 0.12,
            0.03,
            vec2(panel.width * 0.43, 0.44),
            126,
        );
    }
    let mut hits = Vec::new();
    for (index, position) in positions.iter().enumerate() {
        let screen = app
            .screens
            .iter()
            .find(|screen| screen.monitor.desktop_id == position.id);
        let settings = screen.and_then(|screen| app.settings.monitors.get(&screen.monitor.id));
        let active = screen.and_then(|screen| app.active_source(screen));
        let panel = desk.monitor(position);
        let highlight = selected == Some(position.id.as_str());
        let stand = screen.map(|screen| screen.monitor.model.as_str());
        props::stand(&mut layers, panel, index, stand);
        if let Some(settings) = settings {
            for (wire, &source) in settings.bindings.keys().enumerate() {
                props::route(
                    &mut layers,
                    app,
                    panel,
                    source,
                    wire,
                    active == Some(source),
                );
            }
        }
        let features = props::display(
            camera,
            app,
            screen,
            panel,
            position.orientation(),
            highlight,
        );
        cabinets.add(&[panel.center], Shape::Vec(features));
        let x_axis = (camera.project(Point::new(
            panel.center.x + desk.unit * 100.0,
            panel.center.y,
            panel.center.z,
        )) - camera.project(panel.center))
            / 100.0;
        let y_axis = (camera.project(Point::new(
            panel.center.x,
            panel.center.y - desk.unit * 100.0,
            panel.center.z,
        )) - camera.project(panel.center))
            / 100.0;
        hits.push(Hit {
            id: position.id.clone(),
            quad: panel.face(0.0, 0.052).map(|p| camera.project(p)),
            depth: camera.rotate(panel.center).z,
            x_axis,
            y_axis,
        });
    }

    layers.render(painter);
    cabinets.render(painter);
    props::dock(&mut layers);
    layers.render(painter);
    hits.sort_by(|left, right| right.depth.total_cmp(&left.depth));
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_quad_preserves_world_orientation_and_hit_coordinates() {
        let portrait = Placement {
            id: "left".into(),
            x: -1080,
            y: -200,
            width: 1080,
            height: 1920,
            rotation: None,
        };
        let landscape = Placement {
            id: "center".into(),
            x: 0,
            y: 0,
            width: 2560,
            height: 1440,
            rotation: None,
        };
        let desk = Desk::new(&[portrait.clone(), landscape]);
        let panel = desk.monitor(&portrait);
        assert!(panel.height > panel.width);
        let camera = Camera::new(
            View::default(),
            Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 500.0)),
            desk,
        );
        let hit = Hit {
            id: portrait.id,
            quad: panel.face(0.0, 0.04).map(|p| camera.project(p)),
            depth: 0.0,
            x_axis: vec2(2.0, 1.0),
            y_axis: vec2(0.0, 2.0),
        };
        assert!(hit.contains(camera.project(panel.center)));
        assert!(!hit.contains(Pos2::ZERO));
        assert_eq!(hit.desktop_delta(vec2(20.0, 30.0)), vec2(10.0, 10.0));
    }
}
