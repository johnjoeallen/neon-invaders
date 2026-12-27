//! Chunky pixel-art sprites extruded into 3D voxel models.
//!
//! Models are rotated in 3D, projected through a single camera centred on the
//! screen, flat shaded and painted back to front. The front face of an
//! unrotated model sits on the gameplay plane, so hitboxes line up with it.

use crate::config;
use macroquad::prelude::*;

/// Distance from the camera to the gameplay plane. Smaller is more dramatic.
const CAMERA_DISTANCE: f32 = 900.0;
/// macroquad clips any single draw call above 5000 indices.
const MAX_BATCH_INDICES: usize = 4800;

pub struct Model {
    rows: &'static [&'static str],
}

pub const WARDEN: Model = Model {
    rows: &[
        "Y.....Y.....Y",
        "YY...YYY...YY",
        ".YY.YYRYY.YY.",
        "..YYYRRRYYY..",
        "BB.YWKYKWY.BB",
        "BBBYYYYYYYBBB",
        "BBBBRYYYRBBBB",
        ".BB.RRYRR.BB.",
        "....R.R.R....",
        "...R..R..R...",
    ],
};

pub const RAPTOR: Model = Model {
    rows: &[
        "...Y.....Y...",
        "....Y...Y....",
        "R...RRRRR...R",
        "RR.RWKRKWR.RR",
        "RRRRRRRRRRRRR",
        "RRRBBYYYBBRRR",
        "RR.BBRRRBB.RR",
        "R...BYYYB...R",
        ".....RRR.....",
        "......Y......",
    ],
};

pub const WASP: Model = Model {
    rows: &[
        "....C...C....",
        ".....C.C.....",
        "BB...PPP...BB",
        "BBB.WKPKW.BBB",
        ".BBBPPPPPBBB.",
        "..BBYYYYYBB..",
        "...BPPPPPB...",
        "..BB.YYY.BB..",
        "..B..PPP..B..",
        "......P......",
    ],
};

pub const DRONE: Model = Model {
    rows: &[
        "...R.....R...",
        "....Y...Y....",
        ".....GGG.....",
        "CC..WKGKW..CC",
        "CCC.GGGGG.CCC",
        "CCCCYYYYYCCCC",
        ".CCCGGGGGCCC.",
        "..C.YYYYY.C..",
        ".....GGG.....",
        "....Y...Y....",
    ],
};

pub const FIGHTER: Model = Model {
    rows: &[
        "......W......",
        "......W......",
        ".....WWW.....",
        ".....WRW.....",
        "..R..WRW..R..",
        "..R.WWBWW.R..",
        "..W.WBBBW.W..",
        "W.WWWWBWWWW.W",
        "WWWWRWWWRWWWW",
        "WWWRRWRWRRWWW",
        "WW.RR.R.RR.WW",
        "W.....Y.....W",
    ],
};

pub const MISSILE: Model = Model {
    rows: &[".W.", ".W.", "CWC", "CWC", "RYR", "R.R"],
};

pub const STINGER: Model = Model {
    rows: &[".R.", "RYR", "YWY", "RYR", ".R.", ".R."],
};

pub const ORB: Model = Model {
    rows: &[".YYY.", "YYWYY", "YWWWY", "YYWYY", ".YYY."],
};

fn palette(code: u8) -> Option<Color> {
    let (r, g, b) = match code {
        b'R' => (255, 48, 64),
        b'Y' => (255, 224, 48),
        b'B' => (52, 108, 255),
        b'C' => (40, 208, 255),
        b'G' => (58, 232, 130),
        b'P' => (178, 82, 255),
        b'W' => (240, 244, 255),
        b'K' => (20, 14, 40),
        _ => return None,
    };
    Some(Color::from_rgba(r, g, b, 255))
}

/// How a model is placed and posed.
#[derive(Clone, Copy)]
pub struct Pose {
    pub center: Vec2,
    /// Edge length of one voxel in screen pixels.
    pub voxel: f32,
    /// Turn about the vertical axis.
    pub yaw: f32,
    /// Tip about the horizontal axis.
    pub pitch: f32,
    /// Spin in the plane of the screen.
    pub roll: f32,
    /// Wing beat: folds the outer columns towards or away from the camera.
    pub flap: f32,
    /// Blend towards white, for hit and fire flashes.
    pub flash: f32,
}

impl Pose {
    pub fn new(center: Vec2, voxel: f32) -> Self {
        Self {
            center,
            voxel,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            flap: 0.0,
            flash: 0.0,
        }
    }
}

struct Face {
    corners: [Vec2; 4],
    depth: f32,
    color: Color,
}

/// Collects faces, then paints them far to near.
#[derive(Default)]
pub struct Scene {
    faces: Vec<Face>,
}

const NORMALS: [Vec3; 6] = [
    Vec3::NEG_Z,
    Vec3::Z,
    Vec3::NEG_X,
    Vec3::X,
    Vec3::NEG_Y,
    Vec3::Y,
];

/// Corner indices per face, in the same order as `NORMALS`. Corner bits are
/// x = 1, y = 2, z = 4.
const FACE_CORNERS: [[usize; 4]; 6] = [
    [0, 1, 3, 2],
    [4, 6, 7, 5],
    [0, 2, 6, 4],
    [1, 5, 7, 3],
    [0, 4, 5, 1],
    [2, 3, 7, 6],
];

fn project(point: Vec3) -> Vec2 {
    let eye = vec2(config::WINDOW_WIDTH, config::WINDOW_HEIGHT) * 0.5;
    let scale = CAMERA_DISTANCE / (CAMERA_DISTANCE + point.z).max(1.0);
    eye + (point.truncate() - eye) * scale
}

fn shade(color: Color, normal: Vec3) -> Color {
    let light = vec3(-0.35, -0.6, -0.72).normalize();
    let level = 0.5 + 0.7 * normal.dot(light).max(0.0);
    let lit = |c: f32| (c * level).min(1.0);
    Color::new(lit(color.r), lit(color.g), lit(color.b), color.a)
}

impl Scene {
    /// Adds a box given its eight corners in world space. `hidden` marks faces
    /// that are covered by a neighbour.
    fn add_box(&mut self, corners: [Vec3; 8], rotation: Quat, color: Color, hidden: [bool; 6]) {
        let screen = corners.map(project);
        for (face, indices) in FACE_CORNERS.iter().enumerate() {
            if hidden[face] {
                continue;
            }
            let quad = indices.map(|i| screen[i]);
            // Signed area is positive only for faces turned towards the camera.
            let area = (quad[2] - quad[0]).perp_dot(quad[3] - quad[1]);
            if area <= 0.0 {
                continue;
            }
            let depth = indices.iter().map(|&i| corners[i].z).sum::<f32>() * 0.25;
            self.faces.push(Face {
                corners: quad,
                depth,
                color: shade(color, rotation * NORMALS[face]),
            });
        }
    }

    /// An axis-aligned block whose front face covers `rect`.
    pub fn block(&mut self, rect: Rect, depth: f32, color: Color) {
        let corners = std::array::from_fn(|i| {
            vec3(
                if i & 1 == 0 { rect.x } else { rect.x + rect.w },
                if i & 2 == 0 { rect.y } else { rect.y + rect.h },
                if i & 4 == 0 { 0.0 } else { depth },
            )
        });
        self.add_box(corners, Quat::IDENTITY, color, [false; 6]);
    }

    pub fn model(&mut self, model: &Model, pose: Pose) {
        let rows = model.rows;
        let height = rows.len();
        let width = rows[0].len();
        let half_w = width as f32 * 0.5;
        let half_h = height as f32 * 0.5;
        let rotation = Quat::from_rotation_z(pose.roll)
            * Quat::from_rotation_y(pose.yaw)
            * Quat::from_rotation_x(pose.pitch);
        let cell = |col: isize, row: isize| -> Option<Color> {
            let row = rows.get(usize::try_from(row).ok()?)?;
            palette(*row.as_bytes().get(usize::try_from(col).ok()?)?)
        };
        // Bodies are thicker than wing tips.
        let thickness = |col: isize| -> f32 {
            let from_center = (col as f32 + 0.5 - half_w).abs();
            if from_center < half_w * 0.3 { 2.6 } else { 1.4 }
        };

        for row in 0..height as isize {
            for col in 0..width as isize {
                let Some(color) = cell(col, row) else {
                    continue;
                };
                let color = Color::new(
                    color.r + (1.0 - color.r) * pose.flash,
                    color.g + (1.0 - color.g) * pose.flash,
                    color.b + (1.0 - color.b) * pose.flash,
                    1.0,
                );
                let thick = thickness(col);
                let corners = std::array::from_fn(|i| {
                    let x = col as f32 + (i & 1) as f32 - half_w;
                    let y = row as f32 + ((i >> 1) & 1) as f32 - half_h;
                    let wing = (x.abs() - 1.5).max(0.0);
                    let z = if i & 4 == 0 { -0.5 } else { 0.5 } * thick - wing * pose.flap.sin();
                    let x = x.signum() * (x.abs() - wing * (1.0 - pose.flap.cos()));
                    pose.center.extend(0.0) + rotation * (vec3(x, y, z) * pose.voxel)
                });
                let covered = |dc: isize, dr: isize| {
                    cell(col + dc, row + dr).is_some() && thickness(col + dc) >= thick
                };
                let hidden = [
                    false,
                    false,
                    covered(-1, 0),
                    covered(1, 0),
                    covered(0, -1),
                    covered(0, 1),
                ];
                self.add_box(corners, rotation, color, hidden);
            }
        }
    }

    pub fn draw(mut self) {
        self.faces.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        let mut mesh = Mesh {
            vertices: Vec::new(),
            indices: Vec::new(),
            texture: None,
        };
        for face in &self.faces {
            if mesh.indices.len() + 6 > MAX_BATCH_INDICES {
                draw_mesh(&mesh);
                mesh.vertices.clear();
                mesh.indices.clear();
            }
            let base = mesh.vertices.len() as u16;
            for corner in face.corners {
                mesh.vertices
                    .push(Vertex::new(corner.x, corner.y, 0.0, 0.0, 0.0, face.color));
            }
            mesh.indices
                .extend([0, 1, 2, 0, 2, 3].map(|i: u16| base + i));
        }
        if !mesh.indices.is_empty() {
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
