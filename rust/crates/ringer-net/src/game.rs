//! From a wire config to a `ringer_core::Match`, the way the TS `GameSession` builds it, so
//! every peer (TS or Rust) starts from the same bits.

use ringer_core::arenas::{arena, arena_id};
use ringer_core::maps::{Difficulty, MapSpec, generate_map};
use ringer_core::{Match, MatchConfig};

use crate::wire::{OnlineMatchConfig, WireMap};

/// The match seed as the core uses it (JS `seed >>> 0`).
pub fn match_seed(c: &OnlineMatchConfig) -> u32 {
    c.seed as u32
}

/// The host's generated map, as it goes on the wire.
pub fn wire_map(arena_name: &str, difficulty: Difficulty, seed: u32) -> WireMap {
    let a = arena_id(Some(arena_name));
    let m = generate_map(MapSpec { arena: a, difficulty, seed });
    WireMap { arena: a.id().into(), difficulty, seed, name: m.name, pieces: m.pieces }
}

/// session.ts: play the map as sent when it belongs to the match's field; otherwise generate
/// the medium map from the match seed (older hosts that sent no map).
pub fn build_match(c: &OnlineMatchConfig) -> Match {
    let a = arena_id(Some(&c.arena));
    let seed = match_seed(c);
    let pieces = match &c.map {
        Some(m) if arena_id(Some(&m.arena)) == a => m.pieces.clone(),
        _ => generate_map(MapSpec { arena: a, difficulty: Difficulty::Medium, seed }).pieces,
    };
    Match::new(MatchConfig { players: c.players.clone(), seed, surface: arena(a).surface.clone(), pieces, target_score: None })
}
