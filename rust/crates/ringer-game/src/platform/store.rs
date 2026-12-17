//! Where saves live, behind a small trait so the shell's persistence (localStorage on the web,
//! a file natively) can plug in; [`MemStore`] keeps them in memory until it does.
//!
//! Every save is a key of `ringer_core::save` (`*_KEY`) holding JSON text and the time it last
//! changed (ms since the epoch), the shape Steam Cloud's keep-newest rule needs.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;
pub use ringer_steam::cloud::Saved;

pub trait SaveStore: Send + Sync {
    fn read(&self, key: &str) -> Option<Saved>;
    fn write(&mut self, key: &str, saved: Saved);
}

#[derive(Default, Clone, Debug)]
pub struct MemStore(pub BTreeMap<String, Saved>);

impl SaveStore for MemStore {
    fn read(&self, key: &str) -> Option<Saved> {
        self.0.get(key).cloned()
    }
    fn write(&mut self, key: &str, saved: Saved) {
        self.0.insert(key.into(), saved);
    }
}

/// The game's saves. `put` writes through to the store and marks the key for the cloud.
#[derive(Resource)]
pub struct Saves {
    pub store: Box<dyn SaveStore>,
    pub dirty: BTreeSet<String>,
    first_dirty: Option<f64>,
}

impl Saves {
    pub fn new(store: Box<dyn SaveStore>) -> Self {
        Saves { store, dirty: BTreeSet::new(), first_dirty: None }
    }
    pub fn read(&self, key: &str) -> Option<Saved> {
        self.store.read(key)
    }
    pub fn put(&mut self, key: &str, data: String, at: i64) {
        self.store.write(key, Saved { at, data });
        self.dirty.insert(key.into());
    }
    /// When the oldest unsent change happened (debounce clock, seconds of real time).
    pub fn dirty_since(&mut self, now: f64) -> f64 {
        if self.dirty.is_empty() {
            self.first_dirty = None;
            return now;
        }
        *self.first_dirty.get_or_insert(now)
    }
    pub(crate) fn sent(&mut self) {
        self.first_dirty = None;
    }
}
