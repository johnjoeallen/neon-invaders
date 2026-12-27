//! Smooth, glossy 3D models built from curved surfaces.
//!
//! Models are rotated in 3D, projected through a single camera centred on the
//! screen, lit per vertex and painted back to front. Model units are pixels
//! once multiplied by `Pose::unit`; y points down and negative z is towards
//! the viewer.

use crate::config;
use macroquad::prelude::*;
use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;

/// Distance from the camera to the gameplay plane. Smaller is more dramatic.
const CAMERA_DISTANCE: f32 = 900.0;
/// Largest single draw call, set up in the window configuration. Indices are
/// 16 bit, so this is close to the ceiling.
pub const MAX_BATCH_INDICES: usize = 60_000;

#[derive(Clone, Copy)]
struct Point {
    position: Vec3,
    normal: Vec3,
}

#[derive(Clone, Copy)]
struct Surface {
    color: Color,
    /// Strength of the specular highlight.
    gloss: f32,
    /// Thin sheets such as wings are visible from both sides.
    two_sided: bool,
    /// Lights up by itself, for eyes and power cores.
    emissive: bool,
    /// Wings fold about their root when the model flaps.
    wing: bool,
}

/// A patch of triangles that share a surface and, mostly, their corners.
struct Part {
    surface: Surface,
    points: Vec<Point>,
    triangles: Vec<[usize; 3]>,
}

#[derive(Default)]
pub struct Model {
    parts: Vec<Part>,
}

/// How a model is placed and posed.
#[derive(Clone, Copy)]
pub struct Pose {
    pub center: Vec2,
    /// Size of one model unit in screen pixels.
    pub unit: f32,
    /// Turn about the vertical axis.
    pub yaw: f32,
    /// Tip about the horizontal axis.
    pub pitch: f32,
    /// Spin in the plane of the screen.
    pub roll: f32,
    /// Wing beat: folds the wings towards or away from the camera.
    pub flap: f32,
    /// Blend towards white, for hit and fire flashes.
    pub flash: f32,
}

impl Pose {
    pub fn new(center: Vec2, unit: f32) -> Self {
        Self {
            center,
            unit,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            flap: 0.0,
            flash: 0.0,
        }
    }
}

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgba(r, g, b, 255)
}

fn red() -> Color {
    rgb(240, 36, 70)
}
fn gold() -> Color {
    rgb(255, 190, 30)
}
fn cyan() -> Color {
    rgb(20, 196, 255)
}
fn green() -> Color {
    rgb(30, 214, 128)
}
fn purple() -> Color {
    rgb(160, 66, 255)
}
fn white() -> Color {
    rgb(226, 232, 248)
}
fn dark() -> Color {
    rgb(16, 14, 34)
}

/// A point on a superellipsoid. `square` is 1 for an ellipsoid and tends
/// towards 0 for a box with rounded edges.
fn super_point(radii: Vec3, square: f32, lat: f32, lon: f32) -> Point {
    let power = |v: f32, e: f32| v.signum() * v.abs().powf(e);
    let dir = vec3(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin());
    let position = vec3(
        power(dir.x, square),
        power(dir.y, square),
        power(dir.z, square),
    ) * radii;
    let normal = vec3(
        power(dir.x, 2.0 - square),
        power(dir.y, 2.0 - square),
        power(dir.z, 2.0 - square),
    ) / radii;
    Point {
        position,
        normal: normal.normalize_or_zero(),
    }
}

impl Model {
    /// Adds a rounded solid. `color` is sampled once per band, from -1 at the
    /// top to 1 at the bottom, so stripes stay crisp.
    #[allow(clippy::too_many_arguments)]
    fn blob(
        &mut self,
        center: Vec3,
        radii: Vec3,
        turn: f32,
        square: f32,
        (slices, stacks): (usize, usize),
        gloss: f32,
        color: impl Fn(f32) -> Color,
    ) {
        let rotation = Quat::from_rotation_z(turn);
        let place = |stack: usize, slice: usize| {
            let lat = (stack as f32 / stacks as f32 - 0.5) * PI;
            let lon = slice as f32 / slices as f32 * TAU;
            let p = super_point(radii, square, lat, lon);
            Point {
                position: center + rotation * p.position,
                normal: rotation * p.normal,
            }
        };
        for stack in 0..stacks {
            let surface = Surface {
                color: color((stack as f32 + 0.5) / stacks as f32 * 2.0 - 1.0),
                gloss,
                two_sided: false,
                emissive: false,
                wing: false,
            };
            // Lower ring first, then the upper one.
            let points = (stack..=stack + 1)
                .flat_map(|ring| (0..=slices).map(move |slice| (ring, slice)))
                .map(|(ring, slice)| place(ring, slice))
                .collect();
            let above = slices + 1;
            let mut triangles = Vec::with_capacity(slices * 2);
            for a in 0..slices {
                let (b, c, d) = (a + 1, a + 1 + above, a + above);
                // The rows touching a pole collapse to single triangles.
                if stack > 0 {
                    triangles.push([a, b, c]);
                }
                if stack + 1 < stacks {
                    triangles.push([a, c, d]);
                }
            }
            self.parts.push(Part {
                surface,
                points,
                triangles,
            });
        }
    }

    fn ball(&mut self, center: Vec3, radii: Vec3, color: Color) {
        // Tiny details get by with far fewer triangles.
        let detail = if radii.max_element() < 0.7 {
            (7, 4)
        } else {
            (11, 8)
        };
        self.blob(center, radii, 0.0, 1.0, detail, 0.7, |_| color);
    }

    /// A rounded rod between two points in the plane of the model.
    fn rod(&mut self, from: Vec3, to: Vec3, radius: f32, color: Color) {
        let along = to - from;
        let turn = along.y.atan2(along.x) - PI * 0.5;
        let radii = vec3(radius, along.length() * 0.5 + radius, radius);
        self.blob((from + to) * 0.5, radii, turn, 1.0, (6, 4), 0.5, |_| color);
    }

    /// A smooth, domed membrane through `outline`, with a lighter rim colour.
    fn wing(&mut self, outline: &[Vec2], z: f32, bulge: f32, inner: Color, outer: Color) {
        const STEPS: usize = 3;
        const RINGS: usize = 2;
        let n = outline.len();
        // Catmull-Rom smoothing of the closed outline.
        let mut edge = Vec::with_capacity(n * STEPS);
        for i in 0..n {
            let [p0, p1, p2, p3] = [n - 1, 0, 1, 2].map(|k| outline[(i + k) % n]);
            for step in 0..STEPS {
                let t = step as f32 / STEPS as f32;
                edge.push(
                    0.5 * (p1 * 2.0
                        + (p2 - p0) * t
                        + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t * t
                        + (p1 * 3.0 - p0 - p2 * 3.0 + p3) * t * t * t),
                );
            }
        }
        let middle = outline.iter().copied().sum::<Vec2>() / n as f32;
        let place = |ring: usize, i: usize| {
            let r = ring as f32 / RINGS as f32;
            let rim = edge[i % edge.len()] - middle;
            let p = middle + rim * r;
            let slope = 2.0 * bulge * r / rim.length().max(0.5);
            let tilt = rim.normalize_or_zero() * slope;
            Point {
                position: p.extend(z - bulge * (1.0 - r * r)),
                normal: vec3(tilt.x, tilt.y, -1.0).normalize(),
            }
        };
        for ring in 0..RINGS {
            let surface = Surface {
                color: if ring + 1 == RINGS { outer } else { inner },
                gloss: 0.9,
                two_sided: true,
                emissive: false,
                wing: true,
            };
            let count = edge.len() + 1;
            let points = (ring..=ring + 1)
                .flat_map(|r| (0..count).map(move |i| (r, i)))
                .map(|(r, i)| place(r, i))
                .collect();
            let mut triangles = Vec::with_capacity(edge.len() * 2);
            for a in 0..edge.len() {
                let (b, c, d) = (a + count, a + count + 1, a + 1);
                triangles.push([a, b, c]);
                if ring > 0 {
                    triangles.push([a, c, d]);
                }
            }
            self.parts.push(Part {
                surface,
                points,
                triangles,
            });
        }
    }

    /// The same wing on both sides, outline given for the right-hand one.
    fn wings(&mut self, outline: &[(f32, f32)], z: f32, bulge: f32, inner: Color, outer: Color) {
        for side in [-1.0, 1.0] {
            let points: Vec<Vec2> = outline.iter().map(|&(x, y)| vec2(x * side, y)).collect();
            self.wing(&points, z, bulge, inner, outer);
        }
    }

    /// A glowing lens, tilted by `turn`.
    fn eye(&mut self, center: Vec3, radii: Vec3, turn: f32, color: Color) {
        let first = self.parts.len();
        self.blob(center, radii, turn, 1.0, (10, 6), 1.0, |_| color);
        for part in &mut self.parts[first..] {
            part.surface.emissive = true;
        }
    }

    /// A tapering horn, claw or tentacle through `path`, mirrored on both sides.
    fn limbs(&mut self, path: &[(f32, f32)], z: f32, thick: f32, color: Color) {
        for side in [-1.0, 1.0] {
            let segments = path.len() - 1;
            for (i, pair) in path.windows(2).enumerate() {
                let [from, to] = [pair[0], pair[1]].map(|(x, y)| vec3(x * side, y, z));
                let radius = thick * (1.0 - 0.7 * i as f32 / segments as f32);
                self.rod(from, to, radius, color);
            }
        }
    }
}

/// Armoured overlord: horned crown, one great eye and scythe wings.
pub static WARDEN: LazyLock<Model> = LazyLock::new(|| {
    let mut m = Model::default();
    let blade = [
        (1.2, -0.6),
        (4.0, -1.8),
        (6.8, -5.0),
        (6.8, -5.0),
        (6.6, -0.6),
        (5.0, 2.4),
        (4.2, 0.8),
        (3.0, 2.6),
        (1.4, 1.0),
    ];
    m.wings(&blade, 0.6, 0.7, rgb(150, 20, 60), gold());
    m.limbs(
        &[(1.3, -2.2), (2.8, -3.4), (2.7, -4.8), (1.6, -5.4)],
        -0.2,
        0.55,
        gold(),
    );
    // Carapace over a narrow lower jaw.
    m.blob(
        vec3(0.0, -0.9, -0.4),
        vec3(2.7, 2.2, 2.0),
        0.0,
        0.75,
        (14, 8),
        1.0,
        |t| if t < 0.45 { gold() } else { rgb(120, 70, 20) },
    );
    m.blob(
        vec3(0.0, 2.0, -0.2),
        vec3(1.3, 2.0, 1.2),
        0.0,
        1.3,
        (10, 8),
        0.8,
        |_| rgb(150, 20, 60),
    );
    m.eye(vec3(0.0, -0.8, -2.2), vec3(1.25, 0.75, 0.6), 0.0, red());
    m.ball(vec3(0.0, -0.8, -2.75), vec3(0.16, 0.6, 0.16), dark());
    m.limbs(&[(1.4, 1.0), (2.4, 3.0), (1.0, 4.8)], -1.0, 0.5, gold());
    m
});

/// Predator: bat-like blades, a visor slit and hooked pincers.
pub static RAPTOR: LazyLock<Model> = LazyLock::new(|| {
    let mut m = Model::default();
    let wing = [
        (0.8, -1.4),
        (3.6, -2.0),
        (6.8, -4.0),
        (6.8, -4.0),
        (6.4, 0.4),
        (6.2, 3.8),
        (6.2, 3.8),
        (4.8, 0.8),
        (3.8, 2.4),
        (2.8, 0.6),
        (1.0, 1.8),
    ];
    m.wings(&wing, 0.5, 0.8, red(), rgb(96, 8, 48));
    // Pointed skull and tail.
    m.blob(
        vec3(0.0, -0.6, -0.4),
        vec3(1.9, 3.0, 1.7),
        0.0,
        1.35,
        (12, 10),
        1.0,
        |_| rgb(70, 28, 66),
    );
    m.blob(
        vec3(0.0, 2.6, 0.0),
        vec3(0.8, 2.4, 0.8),
        0.0,
        1.6,
        (8, 6),
        0.8,
        |_| red(),
    );
    for side in [-1.0, 1.0] {
        m.eye(
            vec3(side * 0.75, -0.9, -1.85),
            vec3(0.85, 0.3, 0.4),
            side * -0.45,
            rgb(255, 222, 40),
        );
    }
    m.limbs(&[(0.9, -2.6), (2.2, -4.0), (1.0, -5.0)], -0.6, 0.45, red());
    m
});

/// Psychic drifter: swollen brain dome, three eyes and trailing tentacles.
pub static MEDUSA: LazyLock<Model> = LazyLock::new(|| {
    let mut m = Model::default();
    let fin = [
        (2.0, -2.6),
        (5.6, -3.4),
        (5.6, -3.4),
        (4.6, -0.8),
        (2.4, 0.0),
    ];
    m.wings(&fin, 0.6, 0.5, cyan(), purple());
    m.limbs(
        &[(2.0, 0.0), (3.8, 1.4), (3.4, 3.2), (4.8, 4.8)],
        0.0,
        0.5,
        purple(),
    );
    m.limbs(
        &[(0.8, 0.6), (1.6, 2.4), (0.6, 3.8), (1.6, 5.2)],
        -0.5,
        0.5,
        rgb(214, 90, 255),
    );
    m.blob(
        vec3(0.0, -1.6, -0.3),
        vec3(3.2, 2.9, 2.4),
        0.0,
        1.0,
        (16, 12),
        1.0,
        |t| {
            if t > 0.55 { rgb(70, 24, 120) } else { purple() }
        },
    );
    let lime = rgb(150, 255, 90);
    m.eye(vec3(0.0, -2.2, -2.65), vec3(0.6, 0.85, 0.4), 0.0, lime);
    for side in [-1.0, 1.0] {
        m.eye(
            vec3(side * 1.55, -0.8, -2.2),
            vec3(0.65, 0.38, 0.4),
            side * -0.5,
            lime,
        );
    }
    m
});

/// Foot soldier: a saucer-shaped crab with claws and a glowing core.
pub static DRONE: LazyLock<Model> = LazyLock::new(|| {
    let mut m = Model::default();
    let fin = [
        (1.6, -0.6),
        (4.4, -1.0),
        (6.6, 1.0),
        (6.6, 1.0),
        (4.2, 1.2),
        (2.0, 1.4),
    ];
    m.wings(&fin, 0.5, 0.5, green(), rgb(8, 92, 110));
    m.limbs(
        &[(2.4, -0.8), (4.8, -2.2), (4.6, -4.2), (3.0, -4.8)],
        -0.4,
        0.7,
        green(),
    );
    m.limbs(&[(1.4, 1.2), (2.4, 2.8), (1.8, 4.6)], -0.2, 0.55, cyan());
    m.blob(
        vec3(0.0, 0.0, -0.3),
        vec3(3.4, 2.0, 2.1),
        0.0,
        0.8,
        (16, 10),
        1.0,
        |t| {
            if t.abs() < 0.2 {
                rgb(10, 60, 70)
            } else {
                rgb(24, 150, 116)
            }
        },
    );
    m.eye(
        vec3(0.0, 0.0, -2.4),
        vec3(1.0, 1.0, 0.55),
        0.0,
        rgb(255, 70, 190),
    );
    for side in [-1.0, 1.0] {
        m.eye(
            vec3(side * 2.0, -0.6, -1.9),
            Vec3::splat(0.38),
            0.0,
            rgb(255, 222, 40),
        );
    }
    m
});

pub static FIGHTER: LazyLock<Model> = LazyLock::new(|| {
    let mut m = Model::default();
    let main_wing = [
        (0.8, -0.8),
        (3.0, 1.4),
        (6.4, 2.6),
        (6.4, 5.0),
        (4.0, 4.2),
        (0.8, 4.4),
    ];
    let canard = [(0.6, -3.0), (2.8, -1.4), (2.6, -0.4), (0.8, -0.8)];
    m.wings(&main_wing, 0.3, 0.6, white(), red());
    m.wings(&canard, 0.0, 0.3, white(), red());
    // Fuselage, nose spike and canopy.
    m.blob(
        vec3(0.0, 0.6, 0.0),
        vec3(1.5, 4.8, 1.6),
        0.0,
        1.0,
        (18, 14),
        1.0,
        |_| white(),
    );
    m.rod(vec3(0.0, -6.2, 0.0), vec3(0.0, -3.4, 0.0), 0.28, white());
    m.ball(vec3(0.0, -0.6, -1.3), vec3(0.85, 1.9, 0.8), cyan());
    for side in [-1.0, 1.0] {
        // Engine pods and wingtip cannons.
        m.blob(
            vec3(side * 2.3, 3.0, -0.4),
            vec3(0.95, 2.4, 1.0),
            0.0,
            0.8,
            (14, 10),
            0.9,
            |t| if t < -0.45 { red() } else { white() },
        );
        m.ball(vec3(side * 2.3, 5.3, -0.4), vec3(0.6, 0.4, 0.6), gold());
        m.rod(
            vec3(side * 6.2, 0.6, 0.2),
            vec3(side * 6.2, 4.4, 0.2),
            0.36,
            red(),
        );
    }
    m
});

pub static MISSILE: LazyLock<Model> = LazyLock::new(|| {
    let mut m = Model::default();
    m.blob(
        Vec3::ZERO,
        vec3(0.85, 3.2, 0.85),
        0.0,
        1.0,
        (10, 10),
        1.0,
        |t| if t < -0.5 { cyan() } else { white() },
    );
    for side in [-1.0, 1.0] {
        m.rod(
            vec3(side * 0.6, 0.8, 0.0),
            vec3(side * 1.4, 2.8, 0.0),
            0.3,
            red(),
        );
    }
    m
});

pub static STINGER: LazyLock<Model> = LazyLock::new(|| {
    let mut m = Model::default();
    m.blob(
        Vec3::ZERO,
        vec3(1.1, 2.8, 1.1),
        0.0,
        1.4,
        (10, 10),
        0.8,
        |t| if t.abs() < 0.3 { gold() } else { red() },
    );
    m
});

pub static ORB: LazyLock<Model> = LazyLock::new(|| {
    let mut m = Model::default();
    m.blob(Vec3::ZERO, Vec3::splat(2.2), 0.0, 1.0, (16, 12), 1.0, |t| {
        if t.abs() < 0.2 { white() } else { gold() }
    });
    m
});

#[derive(Clone, Copy)]
struct Corner {
    screen: Vec2,
    color: Color,
    depth: f32,
    visible: bool,
}

#[derive(Clone, Copy)]
struct Face {
    corners: [Vec2; 3],
    colors: [Color; 3],
    depth: f32,
}

/// Collects triangles, then paints them far to near.
#[derive(Default)]
pub struct Scene {
    faces: Vec<Face>,
    /// Scratch space for the part being added.
    corners: Vec<Corner>,
}

fn eye() -> Vec3 {
    vec3(
        config::WINDOW_WIDTH * 0.5,
        config::WINDOW_HEIGHT * 0.5,
        -CAMERA_DISTANCE,
    )
}

fn project(point: Vec3) -> Vec2 {
    let eye = eye().truncate();
    let scale = CAMERA_DISTANCE / (CAMERA_DISTANCE + point.z).max(1.0);
    eye + (point.truncate() - eye) * scale
}

/// Key light, soft fill, a sharp highlight and a cool rim light.
fn shade(surface: Surface, normal: Vec3, view: Vec3, flash: f32) -> Color {
    let key = vec3(-0.45, -0.65, -0.62).normalize();
    let fill = vec3(0.7, 0.2, -0.4).normalize();
    let diffuse = 0.34 + 0.72 * normal.dot(key).max(0.0) + 0.16 * normal.dot(fill).max(0.0);
    let half = (key + view).normalize();
    let shine = normal.dot(half).max(0.0).powi(24) * surface.gloss * 0.85;
    let rim = (1.0 - normal.dot(view).abs()).powi(3) * 0.55;
    let base = surface.color;
    if surface.emissive {
        // Hottest where the surface faces the viewer.
        let heat = normal.dot(view).max(0.0).powi(3) * 0.75;
        let channel = |c: f32| c + (1.0 - c) * heat.max(flash);
        return Color::new(channel(base.r), channel(base.g), channel(base.b), 1.0);
    }
    let channel = |c: f32, rim_tint: f32| {
        let lit = (c * diffuse + shine + rim * rim_tint).min(1.0);
        lit + (1.0 - lit) * flash
    };
    Color::new(
        channel(base.r, 0.35),
        channel(base.g, 0.7),
        channel(base.b, 1.0),
        1.0,
    )
}

impl Scene {
    pub fn model(&mut self, model: &Model, pose: Pose) {
        let rotation = Quat::from_rotation_z(pose.roll)
            * Quat::from_rotation_y(pose.yaw)
            * Quat::from_rotation_x(pose.pitch);
        let origin = pose.center.extend(0.0);
        for part in &model.parts {
            let surface = part.surface;
            self.add_part(part, pose.flash, |p| {
                let mut position = p.position;
                let mut normal = p.normal;
                if surface.wing && position.x.abs() > 1.0 {
                    let side = position.x.signum();
                    let fold = Quat::from_rotation_y(side * pose.flap);
                    let root = vec3(side, position.y, position.z);
                    position = root + fold * (position - root);
                    normal = fold * normal;
                }
                (
                    origin + rotation * (position * pose.unit),
                    rotation * normal,
                )
            });
        }
    }

    /// Lights and projects each corner once, then adds the visible triangles.
    fn add_part(&mut self, part: &Part, flash: f32, place: impl Fn(Point) -> (Vec3, Vec3)) {
        let eye = eye();
        let surface = part.surface;
        self.corners.clear();
        self.corners.extend(part.points.iter().map(|&point| {
            let (world, mut normal) = place(point);
            let view = (eye - world).normalize();
            let facing = normal.dot(view) > 0.0;
            if surface.two_sided && !facing {
                normal = -normal;
            }
            Corner {
                screen: project(world),
                color: shade(surface, normal, view, flash),
                depth: world.z,
                visible: surface.two_sided || facing,
            }
        }));
        for indices in &part.triangles {
            let corners = indices.map(|i| self.corners[i]);
            if corners.iter().all(|c| !c.visible) {
                continue;
            }
            self.faces.push(Face {
                corners: corners.map(|c| c.screen),
                colors: corners.map(|c| c.color),
                depth: corners.iter().map(|c| c.depth).sum::<f32>() / 3.0,
            });
        }
    }

    /// A rounded, axis-aligned block whose front covers `rect`.
    pub fn block(&mut self, rect: Rect, depth: f32, color: Color) {
        const SLICES: usize = 8;
        const STACKS: usize = 4;
        let radii = vec3(rect.w * 0.5, rect.h * 0.5, depth * 0.5);
        let mut model = Model::default();
        model.blob(Vec3::ZERO, radii, 0.0, 0.45, (SLICES, STACKS), 0.6, |_| {
            color
        });
        let center = rect.center().extend(depth * 0.5);
        for part in &model.parts {
            self.add_part(part, 0.0, |p| (center + p.position, p.normal));
        }
    }

    pub fn draw(mut self) {
        self.faces.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        let mut mesh = Mesh {
            vertices: Vec::new(),
            indices: Vec::new(),
            texture: None,
        };
        for batch in self.faces.chunks(MAX_BATCH_INDICES / 3) {
            mesh.vertices.clear();
            mesh.indices.clear();
            for face in batch {
                for (corner, color) in face.corners.into_iter().zip(face.colors) {
                    mesh.indices.push(mesh.vertices.len() as u16);
                    mesh.vertices
                        .push(Vertex::new(corner.x, corner.y, 0.0, 0.0, 0.0, color));
                }
            }
            draw_mesh(&mesh);
        }
    }
}

/// Draws a single model on its own.
pub fn draw_model(model: &Model, pose: Pose) {
    let mut scene = Scene::default();
    scene.model(model, pose);
    scene.draw();
}
