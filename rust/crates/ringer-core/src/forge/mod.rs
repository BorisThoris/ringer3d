//! Marble Forge: the marble generator (packages/marble-forge/src, without its three.js
//! renderer), plus the game's named marbles and id lookup (src/game/marbles.ts). The same seed
//! or uid gives bit-for-bit the same marble as the TS game: tests/forge.rs checks it against
//! a golden file the TS wrote. Types serialize to the TS JSON shapes, so saved wallets and
//! collections load unchanged. The TS `rng.ts` is `crate::rng`.

pub mod body;
pub mod collectible;
pub mod flaws;
pub mod generate;
pub mod look;
pub mod marbles;

pub use body::{CloudColour, MarbleBody, describe_body, marble_body};
pub use collectible::*;
pub use flaws::{FLAWLESS_ODDS, SurfaceFlaws, describe_flaws, surface_flaws};
pub use generate::*;
pub use look::{MarbleCore, MarbleLook};
pub use marbles::{collectible_look, look_for, look_for_with, marbles, mib_looks, named_marble, ui_color};
