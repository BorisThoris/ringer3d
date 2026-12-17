//! What the race keeps between runs: your best run (time and input log) per course version, how
//! many finishes you have had today (pay shares), and an optional rival ghost. Real save storage
//! implements [`RaceStore`]; until then [`MemoryStore`] keeps it for the session.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use ringer_core::race::InputLog;

/// A finished run worth keeping: the best on a course version.
#[derive(Clone, Debug, PartialEq)]
pub struct BestRun {
    /// Seconds (finish tick / 60).
    pub time: f64,
    pub finish_tick: u32,
    pub stars: u32,
    /// The run's input log: replayed as the "your best" ghost and for the splits.
    pub log: Arc<InputLog>,
}

/// A ghost to race against that isn't yours (a board rival, the record).
#[derive(Clone, Debug, PartialEq)]
pub struct RivalGhost {
    pub name: String,
    /// Its marble id (premium::look_for), for the ghost's colour.
    pub marble: String,
    pub time: f64,
    pub log: Arc<InputLog>,
}

/// Save storage for the race. Every method takes the course version
/// (`ringer_core::race::track::VERSION`): a best set on an old layout never stands on a new one.
pub trait RaceStore: Send + Sync + 'static {
    fn best(&self, version: u32) -> Option<BestRun>;
    fn save_best(&mut self, version: u32, run: BestRun);
    /// Finishes so far today (any version): the next finish is number `finishes_today() + 1`,
    /// which sets its pay share (`verify::pay_share`).
    fn finishes_today(&self) -> u32;
    fn note_finish(&mut self);
    /// Your rival's ghost, if storage has one (a leaderboard neighbour). `None` lets the race
    /// pick a built-in bot rival.
    fn rival(&self, _version: u32) -> Option<RivalGhost> {
        None
    }
}

/// Keeps everything for this session only.
#[derive(Default, Debug)]
pub struct MemoryStore {
    pub bests: HashMap<u32, BestRun>,
    pub finishes: u32,
}

impl RaceStore for MemoryStore {
    fn best(&self, version: u32) -> Option<BestRun> {
        self.bests.get(&version).cloned()
    }
    fn save_best(&mut self, version: u32, run: BestRun) {
        self.bests.insert(version, run);
    }
    fn finishes_today(&self) -> u32 {
        self.finishes
    }
    fn note_finish(&mut self) {
        self.finishes += 1;
    }
}

/// The store the race uses. Insert your own before (or after) adding the plugin:
/// `app.insert_resource(RaceSaves::new(MyStore::load()))`.
#[derive(Resource)]
pub struct RaceSaves(pub Box<dyn RaceStore>);

impl RaceSaves {
    pub fn new(store: impl RaceStore) -> Self {
        RaceSaves(Box::new(store))
    }
}

impl Default for RaceSaves {
    fn default() -> Self {
        RaceSaves::new(MemoryStore::default())
    }
}
