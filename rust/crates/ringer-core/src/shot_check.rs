//! The replay check (port of the Roblox `Replay.luau` + `Stats.luau` fingerprint): every shot
//! is played again from the table it was taken on, on the same deterministic physics, and where
//! everything came to rest is fingerprinted (`layout_hash`) and compared with what the match
//! recorded. Roblox compared the client's replay with the server's; here the match's own record
//! (`Match::shot_log`) is the reference, and online the host's hash can be (ringer-net).
//!
//! The same record drives the instant replay: [`ShotRecord::sim`] is a fresh `ShotSim` the game
//! steps and draws, never the match's own.

use crate::physics::{Layout, ShotSim, layout_hash};
use crate::rules::Match;
use crate::types::{Phase, Piece, Shot, SurfaceParams};

/// One shot, with everything needed to play it again.
#[derive(Clone, Debug, PartialEq)]
pub struct ShotRecord {
    /// Which shot of the match (0-based, `shot_log` index).
    pub n: usize,
    pub player: usize,
    pub layout: Layout,
    pub shot: Shot,
    pub first: bool,
    pub surface: SurfaceParams,
    pub pieces: Vec<Piece>,
    /// `layout_hash` of `layout`, as the match logged it.
    pub before: String,
}

impl ShotRecord {
    /// The shot the match has just started: call while it is rolling, before it has resolved
    /// (`Match::layout` is still the table it was shot from). None at any other time, or if the
    /// table doesn't fingerprint to what the match logged.
    pub fn capture(m: &Match) -> Option<ShotRecord> {
        if m.phase != Phase::Rolling {
            return None;
        }
        let log = m.shot_log.last()?;
        let before = layout_hash(&m.layout);
        if before != log.before {
            return None;
        }
        Some(ShotRecord { n: m.shot_log.len() - 1, player: log.player, layout: m.layout.clone(), shot: log.shot, first: log.first, surface: m.config.surface, pieces: m.config.pieces.clone(), before })
    }

    /// A fresh simulation of this shot (the instant replay steps it).
    pub fn sim(&self) -> ShotSim {
        ShotSim::new(&self.layout, &self.surface, Some(&self.shot), self.first, &self.pieces)
    }

    /// What the match recorded once the shot resolved (`shot_log[n].after`).
    pub fn recorded_after(&self, m: &Match) -> Option<String> {
        m.shot_log.get(self.n).filter(|l| l.before == self.before && l.shot == self.shot).and_then(|l| l.after.clone())
    }
}

/// A replay check's result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub n: usize,
    pub steps: u32,
    /// This replay's fingerprint.
    pub hash: String,
    /// The match's.
    pub expected: String,
    pub ok: bool,
}

/// A replay played a slice at a time (the web build has no threads: a whole shot in one frame is
/// a visible hitch).
pub struct Verifier {
    pub record: ShotRecord,
    pub sim: ShotSim,
}

impl Verifier {
    pub fn new(record: ShotRecord) -> Self {
        let sim = record.sim();
        Verifier { record, sim }
    }
    /// Step up to `steps` physics steps; the fingerprint once the shot has come to rest.
    pub fn advance(&mut self, steps: u32) -> Option<String> {
        for _ in 0..steps {
            if self.sim.done {
                break;
            }
            self.sim.step();
        }
        self.sim.done.then(|| layout_hash(&self.sim.result_layout()))
    }
    /// Compare with the match's record (None while the match hasn't resolved the shot yet).
    pub fn check(&self, hash: &str, expected: Option<String>) -> Option<Check> {
        let expected = expected?;
        Some(Check { n: self.record.n, steps: self.sim.steps, ok: hash == expected, hash: hash.to_string(), expected })
    }
}

/// Short form for the overlay: the first 8 characters.
pub fn short_hash(h: &str) -> &str {
    &h[..h.len().min(8)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arenas::arena;
    use crate::maps::{ArenaId, Difficulty, MapSpec, generate_map};
    use crate::rules::MatchConfig;
    use crate::types::{PlayerInfo, PlayerKind};

    fn new_match(arena_id: ArenaId) -> Match {
        let map = generate_map(MapSpec { arena: arena_id, difficulty: Difficulty::Medium, seed: 11 });
        let p = |id: &str| PlayerInfo { id: id.into(), name: id.into(), marble: "ember".into(), kind: PlayerKind::Human, bot_profile: None };
        let mut m = Match::new(MatchConfig { players: vec![p("a"), p("b")], seed: 11, surface: arena(arena_id).surface, pieces: map.pieces, target_score: None });
        m.start();
        m
    }

    fn shot_for(m: &Match) -> Shot {
        Shot { place_angle: m.seat_angle(m.current), aim_angle: -std::f64::consts::FRAC_PI_2, power: 0.8, spin: 0.1 }
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn a_replayed_shot_matches_the_match_bit_for_bit() {
        for a in [ArenaId::Desk, ArenaId::Minigolf] {
            let mut m = new_match(a);
            for _ in 0..3 {
                if m.phase == Phase::GameOver {
                    break;
                }
                assert!(m.shoot(&shot_for(&m)));
                let rec = ShotRecord::capture(&m).expect("rolling");
                // Sliced replay while the match plays its own copy.
                let mut v = Verifier::new(rec.clone());
                let mut hash = None;
                while hash.is_none() {
                    hash = v.advance(37);
                }
                assert!(v.check(hash.as_deref().unwrap(), rec.recorded_after(&m)).is_none(), "not resolved yet");
                m.finish_shot();
                let c = v.check(hash.as_deref().unwrap(), rec.recorded_after(&m)).unwrap();
                assert!(c.ok, "{a:?}: {} vs {}", c.hash, c.expected);
                assert!(c.steps > 0);
                assert!(ShotRecord::capture(&m).is_none(), "nothing rolling");
            }
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn a_different_shot_is_caught() {
        let mut m = new_match(ArenaId::Desk);
        assert!(m.shoot(&shot_for(&m)));
        let mut rec = ShotRecord::capture(&m).unwrap();
        m.finish_shot();
        let good = rec.recorded_after(&m).unwrap();
        rec.shot.power *= 0.5;
        let mut v = Verifier::new(rec.clone());
        let h = loop {
            if let Some(h) = v.advance(500) {
                break h;
            }
        };
        assert_ne!(h, good);
        assert_eq!(rec.recorded_after(&m), None, "the record no longer matches the log");
        assert!(!v.check(&h, Some(good)).unwrap().ok);
        assert_eq!(short_hash("abcdef0123"), "abcdef01");
    }
}
