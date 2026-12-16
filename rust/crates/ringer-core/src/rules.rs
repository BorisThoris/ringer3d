//! Ringer rules, independent of rendering and networking (port of the TS `Match`).
//!
//! - The shooter knuckles down anywhere on the ring line for the first shot of a turn.
//! - Every target knocked fully out of the ring is kept by the shooter.
//! - Capture something and stay inside the ring: shoot again from where the shooter stopped.
//! - Miss, or let the shooter leave the ring: the turn passes. Marbles knocked out still count.
//! - The game ends when the ring is empty or the leader can no longer be caught.

use serde::{Deserialize, Serialize};

use crate::physics::{Layout, ShotSim, is_outside_ring, layout_hash, quantize_shot, starting_layout};
use crate::rng::Rng;
use crate::types::{MatchEvent, Phase, Piece, PlayerInfo, Shot, SurfaceParams, Vec3};

/// After this many shots in a row without a capture, the ring is called and the leader wins.
pub const DRY_SHOTS_LIMIT: u32 = 40;

#[derive(Clone, Debug)]
pub struct MatchConfig {
    pub players: Vec<PlayerInfo>,
    pub seed: u32,
    pub surface: SurfaceParams,
    pub pieces: Vec<Piece>,
    /// If set, the first player to reach this score wins immediately.
    pub target_score: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchSnapshot {
    pub layout: Layout,
    pub scores: Vec<u32>,
    pub captured: Vec<Vec<u32>>,
    pub current: usize,
    pub first_shot_of_turn: bool,
    pub shots_taken: u32,
    #[serde(default)]
    pub dry_shots: u32,
    pub phase: Phase,
    pub winners: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShotLogEntry {
    pub n: u32,
    pub player: usize,
    pub shot: Shot,
    pub before: String,
    pub first: bool,
    pub after: Option<String>,
}

pub struct Match {
    pub config: MatchConfig,
    pub layout: Layout,
    pub scores: Vec<u32>,
    pub captured: Vec<Vec<u32>>,
    pub current: usize,
    pub first_shot_of_turn: bool,
    pub shots_taken: u32,
    pub dry_shots: u32,
    pub phase: Phase,
    pub winners: Vec<usize>,
    /// The in-flight simulation while phase == Rolling.
    pub sim: Option<ShotSim>,
    pub last_shot: Option<Shot>,
    /// Every shot with the layout it was taken from: a replay record and a desync detective.
    pub shot_log: Vec<ShotLogEntry>,
    /// Events since the caller last drained them.
    pub events: Vec<MatchEvent>,
}

impl Match {
    pub fn new(config: MatchConfig) -> Self {
        let n = config.players.len();
        // "Lagging" for first shot is resolved with the shared seed so every peer agrees.
        let current = Rng::new(config.seed).int(n);
        Match {
            layout: starting_layout(),
            scores: vec![0; n],
            captured: vec![Vec::new(); n],
            current,
            first_shot_of_turn: true,
            shots_taken: 0,
            dry_shots: 0,
            phase: Phase::Aim,
            winners: Vec::new(),
            sim: None,
            last_shot: None,
            shot_log: Vec::new(),
            events: Vec::new(),
            config,
        }
    }

    pub fn start(&mut self) {
        self.events.push(MatchEvent::TurnStart { player: self.current });
    }

    pub fn drain_events(&mut self) -> Vec<MatchEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn remaining(&self) -> usize {
        self.layout.targets.len()
    }

    /// Seat angle: where a player knuckles down by default.
    pub fn seat_angle(&self, player: usize) -> f64 {
        let n = self.config.players.len() as f64;
        std::f64::consts::PI / 2.0 + (player as f64 / n) * std::f64::consts::PI * 2.0
    }

    /// Begin a shot. Returns false if it is not a legal moment to shoot.
    pub fn shoot(&mut self, raw: &Shot) -> bool {
        if self.phase != Phase::Aim {
            return false;
        }
        let shot = quantize_shot(raw);
        if shot.power <= 0.0 {
            return false;
        }
        self.last_shot = Some(shot);
        self.shot_log.push(ShotLogEntry { n: self.shots_taken, player: self.current, shot, before: layout_hash(&self.layout), first: self.first_shot_of_turn, after: None });
        self.sim = Some(ShotSim::new(&self.layout, &self.config.surface, Some(&shot), self.first_shot_of_turn, &self.config.pieces));
        self.phase = Phase::Rolling;
        self.shots_taken += 1;
        self.events.push(MatchEvent::Shot { player: self.current, shot });
        true
    }

    /// Advance the in-flight shot by one fixed step. Call at the fixed-step cadence.
    pub fn step(&mut self) {
        if self.phase != Phase::Rolling {
            return;
        }
        let Some(sim) = self.sim.as_mut() else { return };
        for imp in sim.step() {
            self.events.push(MatchEvent::Impact { strength: imp.strength, pos: imp.pos, kind: imp.kind });
        }
        for &pi in &sim.broke {
            let p = &sim.props[pi];
            let t = sim.world.bodies[p.body].translation();
            self.events.push(MatchEvent::Break {
                piece: p.i,
                skin: p.piece.skin().unwrap_or(p.piece.kind()).to_string(),
                pos: Vec3 { x: t.x as f64, y: t.y as f64, z: t.z as f64 },
            });
        }
        if sim.done {
            self.resolve();
        }
    }

    /// Instantly finish the in-flight shot (fast-forward, network catch-up, headless runs).
    pub fn finish_shot(&mut self) {
        while self.phase == Phase::Rolling {
            self.step();
        }
    }

    fn resolve(&mut self) {
        let sim = self.sim.take().expect("rolling without a sim");
        let mut after = sim.result_layout();
        if let Some(log) = self.shot_log.last_mut() {
            log.after = Some(layout_hash(&after));
        }
        // Holed marbles are reported in a pocket; celebrate them at their cup instead.
        let cups = sim.holed.clone();
        drop(sim);

        let p = self.current;
        self.dry_shots += 1;
        let (captured_now, kept): (Vec<_>, Vec<_>) = after.targets.into_iter().partition(|t| is_outside_ring(t.x, t.z));
        after.targets = kept;
        for t in &captured_now {
            self.dry_shots = 0;
            self.scores[p] += 1;
            self.captured[p].push(t.id);
            let pos = match cups.iter().find(|c| c.0 == t.id) {
                Some(&(_, x, z)) => Vec3 { x, y: 0.0, z },
                None => Vec3 { x: t.x, y: t.y, z: t.z },
            };
            self.events.push(MatchEvent::Capture { player: p, marble_id: t.id, pos });
        }

        let shooter_out = match &after.shooter {
            None => true,
            Some(s) => is_outside_ring(s.x, s.z),
        };
        if shooter_out {
            self.events.push(MatchEvent::ShooterOut { player: p });
        }
        self.layout = after;

        if self.check_game_over() {
            return;
        }
        if !captured_now.is_empty() && !shooter_out {
            self.first_shot_of_turn = false;
            self.phase = Phase::Aim;
            self.events.push(MatchEvent::ShootAgain { player: p });
            return;
        }
        // Turn passes: the shooter is picked up.
        self.layout.shooter = None;
        self.first_shot_of_turn = true;
        self.current = (self.current + 1) % self.config.players.len();
        self.phase = Phase::Aim;
        self.events.push(MatchEvent::TurnStart { player: self.current });
    }

    fn check_game_over(&mut self) -> bool {
        let remaining = self.layout.targets.len() as i64;
        let best = *self.scores.iter().max().unwrap_or(&0);
        let leaders: Vec<usize> = (0..self.scores.len()).filter(|&i| self.scores[i] == best).collect();
        let second_best = (0..self.scores.len()).filter(|i| !leaders.contains(i)).map(|i| self.scores[i] as i64).max();
        let locked = leaders.len() == 1 && second_best.is_none_or(|s| best as i64 > s + remaining);
        let reached = self.config.target_score.is_some_and(|t| best >= t);
        // The ring is called: a marble nobody can shift must not keep a match going forever.
        let called = self.dry_shots >= DRY_SHOTS_LIMIT;
        if remaining == 0 || locked || reached || called {
            self.phase = Phase::GameOver;
            self.winners = leaders.clone();
            self.layout.shooter = None;
            self.events.push(MatchEvent::GameOver { winners: leaders });
            return true;
        }
        false
    }

    /// Where the shooter will be shot from (None on a turn's first shot: it depends on placeAngle).
    pub fn shooter_rest_position(&self) -> Option<(f64, f64)> {
        if self.first_shot_of_turn {
            return None;
        }
        self.layout.shooter.as_ref().map(|s| (s.x, s.z))
    }

    pub fn hash(&self) -> String {
        let scores: Vec<String> = self.scores.iter().map(|s| s.to_string()).collect();
        format!("{}:{}:{}", layout_hash(&self.layout), scores.join(","), self.current)
    }

    pub fn snapshot(&self) -> MatchSnapshot {
        MatchSnapshot {
            layout: self.layout.clone(),
            scores: self.scores.clone(),
            captured: self.captured.clone(),
            current: self.current,
            first_shot_of_turn: self.first_shot_of_turn,
            shots_taken: self.shots_taken,
            dry_shots: self.dry_shots,
            phase: if self.phase == Phase::Rolling { Phase::Aim } else { self.phase },
            winners: self.winners.clone(),
        }
    }

    /// Restore from a snapshot (host to late joiner, or reconnect).
    pub fn restore(&mut self, s: &MatchSnapshot) {
        self.sim = None;
        self.layout = s.layout.clone();
        self.scores = s.scores.clone();
        self.captured = s.captured.clone();
        self.current = s.current;
        self.first_shot_of_turn = s.first_shot_of_turn;
        self.shots_taken = s.shots_taken;
        self.dry_shots = s.dry_shots;
        self.phase = s.phase;
        self.winners = s.winners.clone();
    }
}
