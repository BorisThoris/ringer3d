//! The map generator lays out every golden map exactly as the TS generator did.

use ringer_core::Piece;
use ringer_core::maps::{ArenaId, Difficulty, MapSpec, generate_map};
use serde::Deserialize;

#[derive(Deserialize)]
struct Game {
    arena: String,
    difficulty: Difficulty,
    surface: ringer_core::SurfaceParams,
    pieces: Vec<Piece>,
}
#[derive(Deserialize)]
struct File {
    games: Vec<Game>,
}

const GOLDEN: &[&str] = &[
    include_str!("golden/culdesac.json"),
    include_str!("golden/desk.json"),
    include_str!("golden/grass.json"),
    include_str!("golden/gravel.json"),
    include_str!("golden/ice.json"),
    include_str!("golden/minigolf.json"),
    include_str!("golden/sand.json"),
];

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn generates_the_typescript_maps() {
    let mut bad = Vec::new();
    let mut n = 0;
    for json in GOLDEN {
        let file: File = serde_json::from_str(json).unwrap();
        for g in &file.games {
            n += 1;
            // The golden games were all generated with map seed 7.
            let map = generate_map(MapSpec { arena: ArenaId::from_id(&g.arena).unwrap(), difficulty: g.difficulty, seed: 7 });
            if ringer_core::arenas::arena(map.spec.arena).surface != g.surface {
                bad.push(format!("{} surface differs", g.arena));
            }
            if map.pieces != g.pieces {
                let first = map.pieces.iter().zip(&g.pieces).position(|(a, b)| a != b);
                bad.push(format!("{} {:?}: {} pieces vs {}, first difference at {:?}", g.arena, g.difficulty, map.pieces.len(), g.pieces.len(), first));
            }
        }
    }
    assert!(bad.is_empty(), "{} of {n} maps differ:\n{}", bad.len(), bad.join("\n"));
}

#[derive(Deserialize)]
struct BotGame {
    arena: String,
    pieces: Vec<Piece>,
}
#[derive(Deserialize)]
struct BotFile {
    games: Vec<BotGame>,
}

/// The bot goldens were played on medium maps with seed 11: a second seed for every field.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn generates_the_seed_11_maps() {
    let file: BotFile = serde_json::from_str(include_str!("golden/bots.json")).unwrap();
    for g in &file.games {
        let map = generate_map(MapSpec { arena: ArenaId::from_id(&g.arena).unwrap(), difficulty: Difficulty::Medium, seed: 11 });
        assert_eq!(map.pieces, g.pieces, "{} medium seed 11", g.arena);
    }
}
