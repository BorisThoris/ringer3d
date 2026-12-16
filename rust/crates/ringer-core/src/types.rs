//! The game's plain data: what peers exchange, what saves and golden files hold. Field names
//! and JSON shapes match the TypeScript game's, so its saves and fixtures load unchanged.

use serde::{Deserialize, Serialize};

/// World units: 1 unit ≈ 4 cm. Nothing in the core touches wall-clock time or OS randomness.
pub mod world {
    /// Radius of the chalk ring.
    pub const RING_RADIUS: f64 = 5.5;
    /// Radius of the small target marbles ("mibs").
    pub const TARGET_RADIUS: f64 = 0.16;
    /// Radius of the shooter marble ("taw").
    pub const SHOOTER_RADIUS: f64 = 0.21;
    /// Distance between neighbouring marbles in the starting cross.
    pub const TARGET_SPACING: f64 = 0.5;
    /// Invisible kerb that keeps flying marbles in the play area.
    pub const BOUNDARY_RADIUS: f64 = 13.0;
    pub const GRAVITY: f64 = -30.0;
    /// Fixed physics step. Never derived from frame time.
    pub const DT: f64 = 1.0 / 120.0;
    /// Shooter speed at 100% power.
    pub const MAX_SHOT_SPEED: f64 = 27.0;
    /// Hard cap on one shot's simulation time, in steps.
    pub const MAX_SHOT_STEPS: u32 = 120 * 16;
    /// A body counts as at rest below these speeds.
    pub const REST_LINEAR: f64 = 0.035;
    pub const REST_ANGULAR: f64 = 0.25;
    /// Consecutive resting steps needed before a shot is resolved.
    pub const REST_STEPS: u32 = 24;
}

/// Number of target marbles in classic Ringer.
pub const TARGET_COUNT: usize = 13;

/// How precisely shot parameters travel over the network (and are applied locally).
pub mod quant {
    pub const ANGLE: f64 = 1e-4;
    pub const POWER: f64 = 1e-4;
    pub const SPIN: f64 = 1e-3;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Everything needed to reproduce a shot: the only thing peers exchange during play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shot {
    /// First shot of a turn only: where on the ring line the player knuckles down (radians).
    pub place_angle: f64,
    /// Direction of travel on the ground (radians, 0 = +X, counter-clockwise from above).
    pub aim_angle: f64,
    /// 0..1
    pub power: f64,
    /// -1 (backspin, "stick") .. 0 (stun) .. 1 (topspin, "follow").
    pub spin: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bumps {
    pub amp: f64,
    pub scale: f64,
    pub stretch: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camber {
    pub x: f64,
    pub z: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    pub restitution: f64,
    pub friction: f64,
}

/// How a field plays (see the TS `SurfaceParams` for the meaning of each).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurfaceParams {
    pub linear_damping: f64,
    pub angular_damping: f64,
    pub friction: f64,
    pub marble_restitution: f64,
    pub roll_decel: f64,
    pub bumps: Bumps,
    pub camber: Camber,
    pub hop: f64,
    pub edge: Edge,
}

pub const DEFAULT_SURFACE: SurfaceParams = SurfaceParams {
    linear_damping: 0.08,
    angular_damping: 0.3,
    friction: 0.6,
    marble_restitution: 0.93,
    roll_decel: 11.0,
    bumps: Bumps { amp: 0.0, scale: 1.0, stretch: 1.0 },
    camber: Camber { x: 0.0, z: 0.0 },
    hop: 0.0,
    edge: Edge { restitution: 0.5, friction: 0.2 },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZoneEffect {
    Sticky,
    Slick,
    Boost,
}

/// One thing placed on a map (see the TS `Piece`). `skin` only changes how it looks, except
/// for props (core/props), whose skin decides whether they slide or break.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Piece {
    Wall { x: f64, z: f64, len: f64, thick: f64, h: f64, a: f64, #[serde(default, skip_serializing_if = "Option::is_none")] skin: Option<String> },
    Post { x: f64, z: f64, r: f64, h: f64, #[serde(default, skip_serializing_if = "Option::is_none")] skin: Option<String> },
    Bumper { x: f64, z: f64, r: f64, #[serde(default, skip_serializing_if = "Option::is_none")] skin: Option<String> },
    Bump { x: f64, z: f64, r: f64, sink: f64, #[serde(default, skip_serializing_if = "Option::is_none")] skin: Option<String> },
    Ridge { x1: f64, z1: f64, x2: f64, z2: f64, r: f64, #[serde(default, skip_serializing_if = "Option::is_none")] skin: Option<String> },
    Zone { x: f64, z: f64, r: f64, effect: ZoneEffect, a: f64, #[serde(default, skip_serializing_if = "Option::is_none")] k: Option<f64>, #[serde(default, skip_serializing_if = "Option::is_none")] skin: Option<String> },
    Hole { x: f64, z: f64, r: f64, #[serde(default, skip_serializing_if = "Option::is_none")] skin: Option<String> },
}

impl Piece {
    pub fn skin(&self) -> Option<&str> {
        match self {
            Piece::Wall { skin, .. }
            | Piece::Post { skin, .. }
            | Piece::Bumper { skin, .. }
            | Piece::Bump { skin, .. }
            | Piece::Ridge { skin, .. }
            | Piece::Zone { skin, .. }
            | Piece::Hole { skin, .. } => skin.as_deref(),
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Piece::Wall { .. } => "wall",
            Piece::Post { .. } => "post",
            Piece::Bumper { .. } => "bumper",
            Piece::Bump { .. } => "bump",
            Piece::Ridge { .. } => "ridge",
            Piece::Zone { .. } => "zone",
            Piece::Hole { .. } => "hole",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImpactKind {
    Marble,
    Kerb,
    Bumper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Aim,
    Rolling,
    GameOver,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerInfo {
    pub id: String,
    pub name: String,
    /// Marble cosmetic id.
    pub marble: String,
    pub kind: PlayerKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_profile: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerKind {
    Human,
    Bot,
    Remote,
}

/// What happens during a match, for the picture, the sound and the network.
#[derive(Clone, Debug, PartialEq)]
pub enum MatchEvent {
    Shot { player: usize, shot: Shot },
    Impact { strength: f64, pos: Vec3, kind: ImpactKind },
    Capture { player: usize, marble_id: u32, pos: Vec3 },
    /// A breakable prop (map piece `piece`) was smashed.
    Break { piece: usize, skin: String, pos: Vec3 },
    ShooterOut { player: usize },
    ShootAgain { player: usize },
    TurnStart { player: usize },
    GameOver { winners: Vec<usize> },
}
