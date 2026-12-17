//! Ringer 3D's truth: rules and deterministic physics, with no engine, no I/O and no clock.
//! The same shots give the same bits on every native target and in wasm32, and the same
//! results as the TypeScript game it was ported from (tests/golden.rs checks that).

pub mod arenas;
pub mod bot;
pub mod coach;
pub mod economy;
pub mod flex;
pub mod forge;
pub mod jsmath;
pub mod maps;
pub mod physics;
pub mod premium;
pub mod profile;
pub mod props;
pub mod story;
pub mod progression;
pub mod race;
pub mod rng;
pub mod rules;
pub mod save;
pub mod shot_check;
pub mod types;

pub use physics::{Layout, LayoutMarble, SHOOTER_ID, ShotSim, layout_hash, starting_layout};
pub use rules::{Match, MatchConfig, MatchSnapshot};
pub use types::*;
