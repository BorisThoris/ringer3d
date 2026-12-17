//! Lobby metadata and list queries. The keys are the TS `steamMatchmaker.ts` ones (plus `mode`),
//! so the two builds see each other's rooms when their protocol versions match. The protocol
//! version itself belongs to ringer-net and comes in as a number.
//!
//! P2P is transport only: [`crate::Platform::send`] puts bytes on a channel to a lobby peer and
//! `PlatformEvent::Message` brings them back out. [`broadcast`] sends to every other member.

use crate::catalog::{GAME, lobby_keys as k};
use crate::{LobbyKind, Platform};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyMode {
    /// A ring match.
    Ring,
    /// Marble Mountain together.
    Race,
}

impl LobbyMode {
    pub fn as_str(self) -> &'static str {
        match self {
            LobbyMode::Ring => "ring",
            LobbyMode::Race => "race",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ring" => Some(LobbyMode::Ring),
            "race" => Some(LobbyMode::Race),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbyMeta {
    pub mode: LobbyMode,
    /// `ringer_core::maps::ArenaId::id()` (or "mountain" for races).
    pub arena: String,
    /// ringer-net's protocol version.
    pub version: u32,
    pub name: String,
    pub host: String,
    pub started: bool,
}

impl LobbyMeta {
    pub fn pairs(&self) -> Vec<(&'static str, String)> {
        vec![
            (k::GAME, GAME.into()),
            (k::VERSION, self.version.to_string()),
            (k::MODE, self.mode.as_str().into()),
            (k::ARENA, self.arena.clone()),
            (k::NAME, self.name.clone()),
            (k::HOST, self.host.clone()),
            (k::STARTED, if self.started { "1" } else { "0" }.into()),
        ]
    }

    /// Read lobby data back; None when it isn't a Ringer lobby. A TS-era lobby has no `mode`: a ring match.
    pub fn read(get: impl Fn(&str) -> Option<String>) -> Option<Self> {
        if get(k::GAME).as_deref() != Some(GAME) {
            return None;
        }
        Some(LobbyMeta {
            mode: get(k::MODE).as_deref().and_then(LobbyMode::parse).unwrap_or(LobbyMode::Ring),
            arena: get(k::ARENA).unwrap_or_else(|| "desk".into()),
            version: get(k::VERSION)?.parse().ok()?,
            name: get(k::NAME).unwrap_or_else(|| "Ringer room".into()),
            host: get(k::HOST).unwrap_or_default(),
            started: get(k::STARTED).as_deref() == Some("1"),
        })
    }
}

/// Which public lobbies to list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LobbyQuery {
    pub version: u32,
    pub mode: Option<LobbyMode>,
    /// Hide matches already under way.
    pub open_only: bool,
    pub max_results: u32,
}

impl LobbyQuery {
    pub fn new(version: u32) -> Self {
        LobbyQuery { version, mode: None, open_only: true, max_results: 50 }
    }

    /// Whether a lobby's meta passes (Steam filters game/version/mode server-side too; this keeps
    /// the null platform and late changes honest).
    pub fn accepts(&self, m: &LobbyMeta) -> bool {
        m.version == self.version && self.mode.is_none_or(|x| x == m.mode) && !(self.open_only && m.started)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbySummary {
    pub id: u64,
    pub meta: LobbyMeta,
    pub members: usize,
    pub max: usize,
}

/// Write every meta key (owner only on Steam).
pub fn publish(p: &dyn Platform, lobby: u64, meta: &LobbyMeta) -> bool {
    meta.pairs().iter().all(|(key, v)| p.lobby_set_data(lobby, key, v))
}

pub fn read(p: &dyn Platform, lobby: u64) -> Option<LobbyMeta> {
    LobbyMeta::read(|key| p.lobby_data(lobby, key))
}

/// Send bytes to every other member of a lobby; how many sends Steam took.
pub fn broadcast(p: &dyn Platform, lobby: u64, me: u64, channel: u32, data: &[u8], reliable: bool) -> usize {
    p.lobby_members(lobby).into_iter().filter(|&m| m != me).filter(|&m| p.send(m, channel, data, reliable)).count()
}

/// Lobby kind for a room: private rooms join by invite only.
pub fn kind_for(private: bool) -> LobbyKind {
    if private { LobbyKind::Private } else { LobbyKind::Public }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn meta() -> LobbyMeta {
        LobbyMeta { mode: LobbyMode::Ring, arena: "ice".into(), version: 2, name: "Vee's room".into(), host: "Vee".into(), started: false }
    }

    #[test]
    fn meta_round_trips_and_rejects_other_games() {
        let m = meta();
        let map: HashMap<&str, String> = m.pairs().into_iter().collect();
        assert_eq!(LobbyMeta::read(|key| map.get(key).cloned()), Some(m));
        assert_eq!(LobbyMeta::read(|_| None), None);
        // A TS-era lobby (no mode) reads as a ring match.
        let ts: HashMap<&str, &str> = [("game", "ringer3d"), ("version", "2"), ("arena", "desk")].into();
        assert_eq!(LobbyMeta::read(|key| ts.get(key).map(|s| s.to_string())).unwrap().mode, LobbyMode::Ring);
    }

    #[test]
    fn query_filters_version_mode_and_started() {
        let q = LobbyQuery::new(2);
        assert!(q.accepts(&meta()));
        assert!(!q.accepts(&LobbyMeta { version: 3, ..meta() }));
        assert!(!q.accepts(&LobbyMeta { started: true, ..meta() }));
        assert!(!LobbyQuery { mode: Some(LobbyMode::Race), ..q }.accepts(&meta()));
    }
}
