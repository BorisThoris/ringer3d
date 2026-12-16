//! The downhill race, Marble Mountain: a port of the Roblox version's `RaceTrack`, `RaceSim`
//! and the pure parts of the server's `Race` and the playthrough report, as of the
//! `origin/play-store` branch (course [`track::VERSION`] 2: the Summit Drop rollers, the River
//! Leap finale, physical banking, stars, ghosts with splits).
//!
//! - [`track`]: the hand-designed course, sampled into banked [`Frame`]s for the sim and a
//!   renderer (positions, tangents, right/up, widths, walls/gaps/tunnel/boost, sections, the
//!   two branches with their fork and merge points, the stars, where walls open at a branch).
//! - [`sim`]: the deterministic 60 Hz marble physics; [`State::step`] takes an [`Input`] and
//!   returns the marble's [`Pose`]; star pickups; the chase camera.
//! - [`log`]: change-encoded input logs, the log [`Player`] behind replays and ghosts, splits,
//!   validation.
//! - [`bot`]: the bot drivers and the playthrough profiles.
//! - [`verify`]: medal times, rewards, boards, and the server's check of a run.
//!
//! Units are Roblox studs and seconds, kept as they were in Luau (the race is its own sim, not
//! tied to the ring game's units). Everything is f64 with transcendentals from
//! [`crate::jsmath`] (and `libm::atan`), so native and wasm32 give identical bits.

pub mod bot;
pub mod log;
pub mod sim;
pub mod track;
pub mod verify;

pub use bot::{Driver, PROFILES, Profile, bot, run_bot};
pub use log::{
    InputLog, LogEntry, LogError, Player, Splits, quantize, record, replay, split, valid_log,
};
pub use sim::{Event, Input, Pose, State};
pub use track::{Anchor, Course, Frame, Path, PathId, SegmentKind, Star};
pub use verify::{
    BoardEntry, FINISH_COINS, MEDALS, Medal, RunResult, VerifyError, coins_for, medal_for,
    pay_share, rank_in, rival_for, verify, week, week_prize,
};
