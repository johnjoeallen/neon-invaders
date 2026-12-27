//! The selectable visual styles and the drawing calls they share.

use crate::{solid, voxel};
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// Chunky extruded pixel sprites.
    Blocks,
    /// The same sprites as dark glass carrying neon tubes.
    Neon,
    /// Curved, glossy models.
    Smooth,
}

impl Look {
    pub const ALL: [Self; 3] = [Self::Blocks, Self::Neon, Self::Smooth];

    pub fn name(self) -> &'static str {
        match self {
            Self::Blocks => "Galaxian Blocks",
            Self::Neon => "Neon Tubes",
            Self::Smooth => "Smooth 3D",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Blocks => Self::Neon,
            Self::Neon => Self::Smooth,
            Self::Smooth => Self::Blocks,
        }
    }
}

/// Everything that gets drawn as a model, whatever the look.
#[derive(Clone, Copy)]
pub enum Kind {
    Warden,
    Raptor,
    Medusa,
    Drone,
    Fighter,
    Missile,
    Stinger,
    Orb,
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

/// A batch of models and blocks painted together in one look.
pub enum Scene {
    Voxel(voxel::Scene),
    Solid(solid::Scene),
}

impl Scene {
    pub fn new(look: Look) -> Self {
        match look {
            Look::Blocks => Self::Voxel(voxel::Scene::new(false)),
            Look::Neon => Self::Voxel(voxel::Scene::new(true)),
            Look::Smooth => Self::Solid(solid::Scene::default()),
        }
    }

    pub fn model(&mut self, kind: Kind, pose: Pose) {
        match self {
            Self::Voxel(scene) => scene.model(voxel::model(kind), pose),
            Self::Solid(scene) => scene.model(solid::model(kind), pose),
        }
    }

    /// A block whose front covers `rect`. `joins` links neon tubes with the
    /// blocks above and below.
    pub fn block(&mut self, rect: Rect, depth: f32, color: Color, joins: [bool; 2]) {
        match self {
            Self::Voxel(scene) => scene.block(rect, depth, color, joins),
            Self::Solid(scene) => scene.block(rect, depth, color),
        }
    }

    pub fn draw(self) {
        match self {
            Self::Voxel(scene) => scene.draw(),
            Self::Solid(scene) => scene.draw(),
        }
    }
}

/// Draws a single model on its own.
pub fn draw_model(look: Look, kind: Kind, pose: Pose) {
    let mut scene = Scene::new(look);
    scene.model(kind, pose);
    scene.draw();
}
