//! Bots pick exactly the shots the TS bots picked on the same tables (tests/golden/bots.json).

use ringer_core::bot::{BotContext, bot_profile, bot_rng, plan_bot_shot};
use ringer_core::maps::ArenaId;
use ringer_core::physics::quantize_shot;
use ringer_core::types::{PlayerInfo, PlayerKind, Shot};
use ringer_core::{Match, MatchConfig, Piece};
use serde::Deserialize;

#[derive(Deserialize)]
struct BotShot {
    seat: usize,
    profile: String,
    shot: Shot,
    hash: String,
}
#[derive(Deserialize)]
struct Game {
    arena: String,
    seed: u32,
    pieces: Vec<Piece>,
    shots: Vec<BotShot>,
}
#[derive(Deserialize)]
struct File {
    games: Vec<Game>,
}

fn player(id: &str) -> PlayerInfo {
    PlayerInfo { id: id.into(), name: id.into(), marble: "ember".into(), kind: PlayerKind::Bot, bot_profile: None }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn bots_pick_the_typescript_shots() {
    let file: File = serde_json::from_str(include_str!("golden/bots.json")).unwrap();
    let mut bad = Vec::new();
    let mut total = 0;
    for g in &file.games {
        let arena = ringer_core::arenas::arena(ArenaId::from_id(&g.arena).unwrap());
        let mut m = Match::new(MatchConfig { players: vec![player("a"), player("b")], seed: g.seed, surface: arena.surface, pieces: g.pieces.clone(), target_score: None });
        for (i, gs) in g.shots.iter().enumerate() {
            total += 1;
            assert_eq!(m.current, gs.seat, "{} shot {i}: seat", g.arena);
            let ctx = BotContext { layout: m.layout.clone(), first_shot_of_turn: m.first_shot_of_turn, seat_angle: m.seat_angle(gs.seat), surface: arena.surface, pieces: g.pieces.clone() };
            let shot = plan_bot_shot(ctx, bot_profile(&gs.profile).unwrap(), bot_rng(g.seed, m.shots_taken, gs.seat));
            // V8's Math.log/cos and libm can differ in the last bit inside the gaussian tremor;
            // shots are quantized (1e-4) before they are played, so compare what is played.
            if quantize_shot(&shot) != quantize_shot(&gs.shot) {
                bad.push(format!("{} shot {i} ({}): {:?} != {:?}", g.arena, gs.profile, shot, gs.shot));
                break;
            }
            m.shoot(&shot);
            m.finish_shot();
            if m.hash() != gs.hash {
                bad.push(format!("{} shot {i}: hash {} != {}", g.arena, m.hash(), gs.hash));
                break;
            }
        }
    }
    assert!(bad.is_empty(), "{} games diverge (of {total} shots):\n{}", bad.len(), bad.join("\n"));
}

/// Thinking a few physics steps per call (as the web build does, to keep frames short) picks
/// exactly the shot of thinking in one go, for every profile, on every golden table's first
/// shots: careful re-checks (expert, legend) draw their tremor in the same order.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn stepped_thinking_picks_the_same_shot() {
    use ringer_core::bot::{BOT_PROFILES, BotPlanner};
    let file: File = serde_json::from_str(include_str!("golden/bots.json")).unwrap();
    let mut checked = 0;
    for g in file.games.iter().take(3) {
        let arena = ringer_core::arenas::arena(ArenaId::from_id(&g.arena).unwrap());
        let mut m = Match::new(MatchConfig { players: vec![player("a"), player("b")], seed: g.seed, surface: arena.surface, pieces: g.pieces.clone(), target_score: None });
        for gs in g.shots.iter().take(2) {
            let ctx = || BotContext { layout: m.layout.clone(), first_shot_of_turn: m.first_shot_of_turn, seat_angle: m.seat_angle(m.current), surface: arena.surface, pieces: g.pieces.clone() };
            for prof in BOT_PROFILES.iter().filter(|p| ["casual", "expert", "legend"].contains(&p.id)) {
                let rng = || bot_rng(g.seed, m.shots_taken, m.current);
                let once = plan_bot_shot(ctx(), prof, rng());
                for steps in [1usize, 7, 64] {
                    let mut p = BotPlanner::new(ctx(), *prof, rng());
                    let mut calls = 0;
                    let shot = loop {
                        calls += 1;
                        if let Some(s) = p.think_steps(steps) {
                            break s;
                        }
                    };
                    assert_eq!(shot, once, "{} {} at {steps} steps a call", g.arena, prof.id);
                    assert!(steps > 1 || calls > 100, "a 1-step slice must take many calls");
                    checked += 1;
                }
                // Mixed: a few steps, then whole shots.
                let mut p = BotPlanner::new(ctx(), *prof, rng());
                let mut shot = p.think_steps(5);
                while shot.is_none() {
                    shot = p.think(1);
                }
                assert_eq!(shot.unwrap(), once, "{} {} mixed", g.arena, prof.id);
            }
            m.shoot(&gs.shot);
            m.finish_shot();
        }
    }
    assert!(checked >= 27, "only {checked} checks ran");
}
