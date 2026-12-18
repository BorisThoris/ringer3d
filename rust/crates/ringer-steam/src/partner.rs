//! The Steamworks partner-site files, generated from [`crate::catalog`] so names can't drift:
//!
//! | file (`docs/steam/`) | what it is |
//! | --- | --- |
//! | `steamworks-setup.md` | achievements, stats, leaderboards, cloud, presence, input, items: what to create |
//! | `achievement-icons.txt` | the icon file per achievement (achieved + locked) and its art source |
//! | `achievements.json` | the achievement list the icon script reads |
//! | `rich_presence.vdf` | Localization > Rich Presence upload (English) |
//! | `game_actions_5915990.vdf` | Steam Input in-game actions for App 5915990 |
//! | `itemdefs-earned.json` | Inventory Service item definitions (earned marbles only) |
//!
//! `cargo test -p ringer-steam` fails while a file on disk differs from what this module makes;
//! `RINGER_STEAM_WRITE_DOCS=1 cargo test -p ringer-steam partner` rewrites them.

use std::fmt::Write as _;

use ringer_core::premium::earned_marbles;

use crate::BoardDisplay;
use crate::catalog::*;

/// `(file name under docs/steam/, contents)`.
pub fn files() -> Vec<(&'static str, String)> {
    vec![
        ("steamworks-setup.md", setup_md()),
        ("achievement-icons.txt", icons_txt()),
        ("achievements.json", achievements_json()),
        ("rich_presence.vdf", rich_presence_vdf()),
        ("game_actions_5915990.vdf", game_actions_vdf()),
        ("itemdefs-earned.json", itemdefs_json()),
    ]
}

fn yes(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

pub fn setup_md() -> String {
    let mut s = String::new();
    let w = &mut s;
    let _ = writeln!(w, "# Steamworks partner-site setup (generated)\n");
    let _ = writeln!(w, "Generated from `rust/crates/ringer-steam/src/catalog.rs` by `ringer_steam::partner`; edit the catalog, then run");
    let _ = writeln!(w, "`RINGER_STEAM_WRITE_DOCS=1 cargo test -p ringer-steam partner`. API names must match exactly. Everything below");
    let _ = writeln!(w, "was created on the partner site for App 5915990 on 2026-12-19; a catalog change needs the same change there,");
    let _ = writeln!(w, "then a Steamworks publish (testing on App 480 uses Spacewar's own names).\n");

    let _ = writeln!(w, "## Achievements ({})\n", ACHIEVEMENTS.len());
    let _ = writeln!(w, "Stats & Achievements > Achievements. Icons: 256x256 JPG/PNG, achieved and locked (see `achievement-icons.txt`).");
    let _ = writeln!(w, "Where a progress stat is given, set it as the achievement's progress stat (min 0, max as shown).\n");
    let _ = writeln!(w, "| API name | Display name | Description | Hidden | Progress stat |");
    let _ = writeln!(w, "| --- | --- | --- | --- | --- |");
    for a in &ACHIEVEMENTS {
        let prog = a.progress.map(|p| format!("`{}` 0..{}", p.stat, p.max)).unwrap_or_else(|| "-".into());
        let _ = writeln!(w, "| `{}` | {} | {} | {} | {} |", a.api, a.name, a.desc, yes(a.hidden), prog);
    }

    let _ = writeln!(w, "\n## Stats ({})\n", STATS.len());
    let _ = writeln!(w, "Stats & Achievements > Stats. Set by the game client (\"SetBy: client\"), default 0, no max change limit.\n");
    let _ = writeln!(w, "| API name | Type | Display name | Increment only | Notes |");
    let _ = writeln!(w, "| --- | --- | --- | --- | --- |");
    for st in &STATS {
        let ty = match st.kind {
            StatKind::Int => "INT",
            StatKind::Float => "FLOAT",
        };
        let _ = writeln!(w, "| `{}` | {} | {} | {} | {} |", st.api, ty, st.name, yes(st.increment_only), st.desc);
    }

    let _ = writeln!(w, "\n## Leaderboards ({})\n", BOARDS.len());
    let _ = writeln!(w, "Stats & Achievements > Leaderboards. Community name = the title; writes: \"trusted\" is not needed (client");
    let _ = writeln!(w, "uploads). The game creates a missing board on first submit with these settings if the app allows it.\n");
    let _ = writeln!(w, "| Name | Title | Sort | Display | Upload | Details (in order) |");
    let _ = writeln!(w, "| --- | --- | --- | --- | --- | --- |");
    for b in &BOARDS {
        let display = match b.spec.display {
            BoardDisplay::Numeric => "Numeric",
            BoardDisplay::TimeSeconds => "Time (seconds)",
            BoardDisplay::TimeMilliseconds => "Time (milliseconds)",
        };
        let sort = if b.spec.ascending { "Ascending" } else { "Descending" };
        let up = if b.keep_best { "keep best" } else { "force update" };
        let _ = writeln!(w, "| `{}` | {} | {} | {} | {} | {} |", b.api, b.title, sort, display, up, b.details.join("; "));
    }

    let _ = writeln!(w, "\n## Steam Cloud\n");
    let _ = writeln!(w, "Enable Steam Cloud; byte quota 1 MB, 10 files. Files (in the game's Remote Storage, no Auto-Cloud paths):\n");
    for (key, file) in &CLOUD_FILES {
        let _ = writeln!(w, "- `{file}` ← save key `{key}` (envelope `{{\"at\": ms, \"data\": ...}}`, newest wins)");
    }

    let _ = writeln!(w, "\n## Rich presence\n");
    let _ = writeln!(w, "Upload `rich_presence.vdf` (Localization > Rich Presence). Tokens: {}.", PRESENCE_TOKENS.iter().map(|(t, _)| format!("`{t}`")).collect::<Vec<_>>().join(", "));

    let _ = writeln!(w, "\n## Steam Input\n");
    let _ = writeln!(w, "`game_actions_5915990.vdf` declares the action sets. Default bindings per");
    let _ = writeln!(w, "controller type are made in Steam's configurator and published as the official config (owner step).\n");
    for set in &ACTION_SETS {
        let acts: Vec<String> = set.actions.iter().map(|a| format!("`{}`", a.name)).collect();
        let _ = writeln!(w, "- `{}` ({}): {}", set.name, set.title, acts.join(", "));
    }

    let _ = writeln!(w, "\n## Inventory (earned cosmetics only)\n");
    let _ = writeln!(w, "Upload `itemdefs-earned.json` (Inventory Service > Item Definitions) after setting `appid` and the icon URLs.");
    let _ = writeln!(w, "Nothing is sold, nothing is random, nothing is tradable or marketable. Every promo rule is `ach:<API>`: the game");
    let _ = writeln!(w, "asks with AddPromoItem and Steam grants the item only if that achievement is unlocked, so a client claim is");
    let _ = writeln!(w, "never trusted. The call is compiled in only with the `inventory-grants` feature.\n");
    let _ = writeln!(w, "| itemdef | Marble | Promo rule | How it is earned |");
    let _ = writeln!(w, "| --- | --- | --- | --- |");
    for e in &EARNED_ITEMS {
        let m = earned_marbles().into_iter().find(|m| m.look.id == e.marble);
        let (name, earn) = m.map(|m| (m.look.name.clone(), m.earn.unwrap_or(""))).unwrap_or_default();
        let _ = writeln!(w, "| {} | {} | `{}` | {} |", e.def, name, e.promo, earn);
    }
    s
}

pub fn icons_txt() -> String {
    let mut s = String::from(
        "# Achievement icons: 256x256 JPG, unlocked + locked (greyed), in project-media/steam-achievements/.\n# Made by `python3 scripts/achievement-icons/build.py` (reads achievements.json beside this file).\n# icon <- what is inside the frame\n",
    );
    for a in &ACHIEVEMENTS {
        let src = a.art.map(|p| format!("Roblox badge {p}")).unwrap_or_else(|| "drawn by script".into());
        let _ = writeln!(s, "{0}.jpg, {0}_locked.jpg <- {1}", a.api, src);
    }
    s
}

/// The achievement list for the icon script (scripts/achievement-icons/build.py).
pub fn achievements_json() -> String {
    let list: Vec<serde_json::Value> = ACHIEVEMENTS
        .iter()
        .map(|a| serde_json::json!({ "api": a.api, "name": a.name, "desc": a.desc, "hidden": a.hidden, "art": a.art }))
        .collect();
    let mut out = serde_json::to_string_pretty(&list).unwrap();
    out.push('\n');
    out
}

pub fn rich_presence_vdf() -> String {
    let mut s = String::from("\"lang\"\n{\n\t\"english\"\n\t{\n\t\t\"tokens\"\n\t\t{\n");
    for (t, text) in PRESENCE_TOKENS.iter().map(|(t, x)| (t.to_string(), *x)).chain(arena_tokens()) {
        let _ = writeln!(s, "\t\t\t\"{t}\"\t\"{text}\"");
    }
    s.push_str("\t\t}\n\t}\n}\n");
    s
}

pub fn game_actions_vdf() -> String {
    let mut s = String::from("\"In Game Actions\"\n{\n\t\"actions\"\n\t{\n");
    let mut loc: Vec<(String, &str)> = Vec::new();
    for set in &ACTION_SETS {
        let set_token = format!("Set_{}", set.name);
        let _ = writeln!(s, "\t\t\"{}\"\n\t\t{{\n\t\t\t\"title\"\t\"#{}\"", set.name, set_token);
        loc.push((set_token, set.title));
        let sticks: Vec<_> = set.actions.iter().filter_map(|a| if let ActionKind::Stick(m) = a.kind { Some((a, m)) } else { None }).collect();
        if !sticks.is_empty() {
            s.push_str("\t\t\t\"StickPadGyro\"\n\t\t\t{\n");
            for (a, mode) in sticks {
                let _ = writeln!(s, "\t\t\t\t\"{}\"\n\t\t\t\t{{\n\t\t\t\t\t\"title\"\t\"#Action_{}\"\n\t\t\t\t\t\"input_mode\"\t\"{}\"\n\t\t\t\t}}", a.name, a.name, mode);
            }
            s.push_str("\t\t\t}\n");
        }
        for (section, kind) in [("AnalogTrigger", ActionKind::Trigger), ("Button", ActionKind::Button)] {
            let acts: Vec<_> = set.actions.iter().filter(|a| a.kind == kind).collect();
            if acts.is_empty() {
                continue;
            }
            let _ = writeln!(s, "\t\t\t\"{section}\"\n\t\t\t{{");
            for a in acts {
                let _ = writeln!(s, "\t\t\t\t\"{}\"\t\"#Action_{}\"", a.name, a.name);
            }
            s.push_str("\t\t\t}\n");
        }
        s.push_str("\t\t}\n");
        for a in set.actions {
            let t = format!("Action_{}", a.name);
            if !loc.iter().any(|(k, _)| *k == t) {
                loc.push((t, a.title));
            }
        }
    }
    s.push_str("\t}\n\t\"localization\"\n\t{\n\t\t\"english\"\n\t\t{\n");
    for (k, v) in loc {
        let _ = writeln!(s, "\t\t\t\"{k}\"\t\"{v}\"");
    }
    s.push_str("\t\t}\n\t}\n}\n");
    s
}

pub fn itemdefs_json() -> String {
    let items: Vec<serde_json::Value> = EARNED_ITEMS
        .iter()
        .map(|e| {
            let m = earned_marbles().into_iter().find(|m| m.look.id == e.marble).expect("every earned item is an earned marble");
            let colour = m.look.ui.clone().unwrap_or_default().trim_start_matches('#').to_string();
            serde_json::json!({
                "itemdefid": e.def,
                "type": "item",
                "name": m.look.name,
                "display_type": format!("{} marble (earned)", m.rarity.as_str()),
                "description": format!("{}. Earned in play: {}. Never sold.", m.tagline, m.earn.unwrap_or("")),
                "background_color": "1d1638",
                "name_color": colour,
                "icon_url": "",
                "icon_url_large": "",
                "tradable": false,
                "marketable": false,
                "store_hidden": true,
                "promo": e.promo,
                "granted_manually": false,
                "tags": format!("type:earned;marble:{}", e.marble),
            })
        })
        .collect();
    let mut out = serde_json::to_string_pretty(&serde_json::json!({ "appid": 0, "items": items })).unwrap();
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::path::PathBuf;

    fn docs() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/steam")
    }

    #[test]
    fn partner_files_match_the_catalog() {
        let write = std::env::var("RINGER_STEAM_WRITE_DOCS").is_ok_and(|v| v == "1");
        let mut stale = Vec::new();
        for (name, want) in files() {
            let path = docs().join(name);
            if write {
                std::fs::write(&path, &want).unwrap();
            } else if std::fs::read_to_string(&path).ok().as_deref() != Some(want.as_str()) {
                stale.push(name);
            }
        }
        assert!(stale.is_empty(), "docs/steam is stale: {stale:?}; run RINGER_STEAM_WRITE_DOCS=1 cargo test -p ringer-steam partner");
    }

    #[test]
    fn catalog_names_are_unique_and_valid() {
        let mut seen = HashSet::new();
        for a in &ACHIEVEMENTS {
            assert!(seen.insert(a.api), "duplicate {}", a.api);
            assert!(a.api.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'));
            if let Some(p) = a.progress {
                assert!(stat(p.stat).is_some_and(|s| s.kind == StatKind::Int), "{} progress stat {} missing", a.api, p.stat);
            }
        }
        // The TS game's 17, unchanged.
        for ts in ["FIRST_WIN", "CLEAN_SWEEP", "ONLINE_WIN", "STREAK_5", "TOWER_CLEARED", "FIRST_BAG", "LEGENDARY_PULL", "MYTHIC_PULL", "SHINY_PULL", "PHENOMENON_PULL", "MINT_PULL", "TRADE_UP", "BOOK_SET", "COLLECTOR_25", "DAILY_7", "FULL_SWEEP", "QUEST_DONE"] {
            assert!(achievement(ts).is_some(), "{ts}");
        }
        for ts in ["games_played", "games_won", "marbles_captured", "bags_opened", "marbles_owned"] {
            assert!(stat(ts).is_some(), "{ts}");
        }
        let boards: HashSet<_> = BOARDS.iter().map(|b| b.api).collect();
        assert_eq!(boards.len(), BOARDS.len());
        assert!(BOARDS.iter().all(|b| b.details.len() <= 64 && b.api.len() <= 128));
        assert!(BOARD_RACE.api.ends_with(&format!("_v{}", ringer_core::race::track::VERSION)), "the race board is named after the course version");
        for set in &ACTION_SETS {
            let names: HashSet<_> = set.actions.iter().map(|a| a.name).collect();
            assert_eq!(names.len(), set.actions.len(), "duplicate action in {}", set.name);
            // A name shared by sets ("pause") must be the same kind: Steam keys handles by name.
            for a in set.actions {
                assert!(ACTION_SETS.iter().flat_map(|s| s.actions).filter(|b| b.name == a.name).all(|b| b.kind == a.kind));
            }
        }
        assert_eq!(TARGET_COUNT_IN_TEXT, ringer_core::TARGET_COUNT);
    }

    const TARGET_COUNT_IN_TEXT: usize = 13; // FULL_SWEEP's description

    #[test]
    fn earned_items_are_the_four_earned_marbles_and_never_for_sale() {
        let earned: Vec<String> = earned_marbles().into_iter().map(|m| m.look.id).collect();
        assert_eq!(EARNED_ITEMS.iter().map(|e| e.marble.to_string()).collect::<Vec<_>>(), earned);
        let v: serde_json::Value = serde_json::from_str(&itemdefs_json()).unwrap();
        for it in v["items"].as_array().unwrap() {
            assert_eq!((it["tradable"].as_bool(), it["marketable"].as_bool()), (Some(false), Some(false)));
            assert!(it.get("price").is_none() && it.get("price_category").is_none() && it.get("bundle").is_none() && it.get("exchange").is_none());
            let promo = it["promo"].as_str().unwrap();
            // Never `manual`: Steam must check the unlock, not trust the client.
            assert!(promo.strip_prefix("ach:").is_some_and(|a| achievement(a).is_some()), "{promo}");
        }
        assert!(achievement(FULL_SWEEP).unwrap().desc.contains(&TARGET_COUNT_IN_TEXT.to_string()));
    }
}
