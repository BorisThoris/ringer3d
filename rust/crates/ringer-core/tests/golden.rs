//! Replays the TypeScript game's recorded matches (tests/golden/*.json, written by the TS
//! repo's tests/golden-export.test.ts) and checks every shot ends exactly where it did there:
//! same layout bits, same hash, same scores, same number of steps and impacts.

use ringer_core::types::{PlayerInfo, PlayerKind, Shot, SurfaceParams};
use ringer_core::{Layout, Match, MatchConfig, MatchEvent, Phase, Piece};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoldenShot {
    shot: Shot,
    first: bool,
    player: usize,
    steps: u32,
    impacts: u32,
    impact_sum: f64,
    layout: Layout,
    hash: String,
    scores: Vec<u32>,
}

#[derive(Deserialize)]
struct Game {
    arena: String,
    difficulty: String,
    seed: u32,
    surface: SurfaceParams,
    pieces: Vec<Piece>,
    start: usize,
    shots: Vec<GoldenShot>,
}

#[derive(Deserialize)]
struct File {
    games: Vec<Game>,
}

fn player(id: &str, marble: &str) -> PlayerInfo {
    PlayerInfo { id: id.into(), name: id.into(), marble: marble.into(), kind: PlayerKind::Human, bot_profile: None }
}

/// Replays one game; returns (shots matched, first divergence).
fn replay(g: &Game) -> (usize, Option<String>) {
    let mut m = Match::new(MatchConfig { players: vec![player("a", "ember"), player("b", "tide")], seed: g.seed, surface: g.surface, pieces: g.pieces.clone(), target_score: None });
    if m.current != g.start {
        return (0, Some(format!("first player {} != {}", m.current, g.start)));
    }
    for (i, gs) in g.shots.iter().enumerate() {
        if m.phase != Phase::Aim {
            return (i, Some(format!("shot {i}: phase {:?}", m.phase)));
        }
        if m.current != gs.player || m.first_shot_of_turn != gs.first {
            return (i, Some(format!("shot {i}: turn state player {} first {} != {} {}", m.current, m.first_shot_of_turn, gs.player, gs.first)));
        }
        m.drain_events();
        assert!(m.shoot(&gs.shot));
        let mut steps = 0;
        while m.phase == Phase::Rolling {
            m.step();
            steps += 1;
        }
        let ev = m.drain_events();
        let impacts: Vec<f64> = ev.iter().filter_map(|e| if let MatchEvent::Impact { strength, .. } = e { Some(*strength) } else { None }).collect();
        let sum: f64 = impacts.iter().sum();
        let mut why = Vec::new();
        if steps != gs.steps {
            why.push(format!("steps {steps} != {}", gs.steps));
        }
        if impacts.len() as u32 != gs.impacts {
            why.push(format!("impacts {} != {}", impacts.len(), gs.impacts));
        } else if (sum - gs.impact_sum).abs() > 1e-6 * gs.impact_sum.abs().max(1.0) {
            why.push(format!("impact sum {sum} != {}", gs.impact_sum));
        }
        if m.hash() != gs.hash {
            why.push(format!("hash {} != {}", m.hash(), gs.hash));
        }
        if m.scores != gs.scores {
            why.push(format!("scores {:?} != {:?}", m.scores, gs.scores));
        }
        if m.layout != gs.layout {
            let worst = m
                .layout
                .targets
                .iter()
                .zip(&gs.layout.targets)
                .map(|(a, b)| ((a.x - b.x).abs()).max((a.z - b.z).abs()))
                .fold(0.0f64, f64::max);
            why.push(format!("layout differs (worst target {worst:.6})"));
        }
        if !why.is_empty() {
            return (i, Some(format!("shot {i}: {}", why.join("; "))));
        }
    }
    (g.shots.len(), None)
}

/// The golden files, compiled in so the same test runs natively and in wasm32.
const GOLDEN: &[(&str, &str)] = &[
    ("culdesac", include_str!("golden/culdesac.json")),
    ("desk", include_str!("golden/desk.json")),
    ("grass", include_str!("golden/grass.json")),
    ("gravel", include_str!("golden/gravel.json")),
    ("ice", include_str!("golden/ice.json")),
    ("minigolf", include_str!("golden/minigolf.json")),
    ("sand", include_str!("golden/sand.json")),
];

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn replays_the_typescript_games_exactly() {
    let mut total = 0;
    let mut matched = 0;
    let mut report = Vec::new();
    for (_, json) in GOLDEN {
        let file: File = serde_json::from_str(json).unwrap();
        for g in &file.games {
            let (ok, why) = replay(g);
            total += g.shots.len();
            matched += ok;
            report.push(format!("{:9} {:6} seed {}: {}/{} {}", g.arena, g.difficulty, g.seed, ok, g.shots.len(), why.unwrap_or_default()));
        }
    }
    println!("{}", report.join("\n"));
    println!("matched {matched}/{total} shots");
    assert_eq!(matched, total, "\n{}", report.join("\n"));
}
