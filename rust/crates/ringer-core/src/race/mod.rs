//! The downhill race, Marble Mountain: a port of the Roblox version's `RaceTrack`, `RaceSim`
//! and the pure parts of the server's `Race` (bots, medals, input-log verification).
//!
//! - [`track`]: the hand-designed course, sampled into banked [`Frame`]s for the sim and a
//!   renderer (positions, tangents, right/up, widths, walls/gaps/tunnel/boost, sections, the
//!   two branches with their fork and merge points).
//! - [`sim`]: the deterministic 60 Hz marble physics; [`State::step`] takes an [`Input`] and
//!   returns the marble's [`Pose`].
//! - [`log`]: change-encoded input logs, exact replay, validation.
//! - [`bot`]: the bot drivers.
//! - [`verify`]: medal times, rewards, and the server's check of a run.
//!
//! Units are Roblox studs and seconds, kept as they were in Luau (the race is its own sim, not
//! tied to the ring game's units). Everything is f64 with transcendentals from
//! [`crate::jsmath`], so native and wasm32 give identical bits.

pub mod bot;
pub mod log;
pub mod sim;
pub mod track;
pub mod verify;

pub use bot::{bot, run_bot};
pub use log::{InputLog, LogEntry, LogError, quantize, record, replay, valid_log};
pub use sim::{Event, Input, Pose, State};
pub use track::{Anchor, Course, Frame, Path, PathId, SegmentKind};
pub use verify::{FINISH_COINS, MEDALS, Medal, RunResult, VerifyError, medal_for, verify};
