//! `ringer-game [--scene match|closeup] [--autoplay] [--seed N] [--time S] [--out DIR] [--size WxH]
//!  [--frames N] [--warm N] [--assets DIR] [--no-ink] [--data DIR|mem] [--tour] [--audio-out FILE]
//!  [--mute]`
//! On the web the same options come from the page URL: `?autoplay=1&seed=7&scene=closeup`.

#[cfg(not(target_arch = "wasm32"))]
use bevy::app::AppExit;
use ringer_game::{Config, SceneKind, run};

fn apply(cfg: &mut Config, key: &str, val: &str) {
    match key {
        "scene" => cfg.scene = if val == "closeup" { SceneKind::Closeup } else { SceneKind::Match },
        "time" => cfg.time = if val == "live" { None } else { val.parse().ok() },
        "out" => cfg.out = Some(val.to_string()),
        "size" => {
            if let Some((w, h)) = val.split_once('x') {
                cfg.width = w.parse().unwrap_or(cfg.width);
                cfg.height = h.parse().unwrap_or(cfg.height);
            }
        }
        "frames" => cfg.bench_frames = val.parse().unwrap_or(cfg.bench_frames),
        "warm" => cfg.warm_frames = val.parse().unwrap_or(cfg.warm_frames),
        "assets" => cfg.asset_root = val.to_string(),
        "ink" => cfg.ink = val != "0",
        "autoplay" => cfg.autoplay = val != "0",
        "seed" => cfg.seed = val.parse().unwrap_or(cfg.seed),
        "data" => cfg.data = Some(val.to_string()),
        "audio-out" => cfg.audio_out = Some(val.to_string()),
        "tour" => cfg.tour = val != "0",
        "mute" => cfg.audio = val == "0",
        _ => {}
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> AppExit {
    let mut cfg = Config::default();
    if let Ok(dir) = std::env::var("RINGER_ASSETS") {
        cfg.asset_root = dir;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `--mode race`: Marble Mountain (race_mode) instead of a ring match.
    let race = args.windows(2).any(|w| w[0] == "--mode" && w[1] == "race");
    // `--mode screens`: the economy and online screens tour (collection/tour.rs).
    let screens = args.windows(2).any(|w| w[0] == "--mode" && w[1] == "screens");
    // `--mode skin`: every skin widget in every colourway (skin/demo.rs).
    let skin = args.windows(2).any(|w| w[0] == "--mode" && w[1] == "skin");
    // `--mode hooks`: the profile, boards, mascot, coach, replay and stats tour (hooks/tour.rs).
    if args.windows(2).any(|w| w[0] == "--mode" && w[1] == "hooks") {
        cfg.tour = true;
        cfg.hooks_tour = true;
    }
    let mut i = 0;
    while i < args.len() {
        let key = args[i].trim_start_matches("--");
        match key {
            "no-ink" => cfg.ink = false,
            "autoplay" => cfg.autoplay = true,
            "tour" => cfg.tour = true,
            "mute" => cfg.audio = false,
            _ => {
                if let Some(val) = args.get(i + 1) {
                    apply(&mut cfg, key, val);
                }
                i += 1;
            }
        }
        i += 1;
    }
    if skin {
        ringer_game::skin::demo::run(cfg)
    } else if screens {
        ringer_game::collection::tour::run(cfg)
    } else if race {
        ringer_game::race_mode::run(cfg)
    } else {
        run(cfg)
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    let mut cfg = Config::default();
    let mut race = false;
    let mut screens = false;
    let mut skin = false;
    if let Some(search) = web_sys::window().and_then(|w| w.location().search().ok()) {
        if let Ok(params) = web_sys::UrlSearchParams::new_with_str(&search) {
            for key in ["scene", "time", "size", "ink", "autoplay", "seed", "data", "mute"] {
                if let Some(v) = params.get(key) {
                    apply(&mut cfg, key, &v);
                }
            }
            race = params.get("mode").is_some_and(|m| m == "race");
            screens = params.get("mode").is_some_and(|m| m == "screens");
            skin = params.get("mode").is_some_and(|m| m == "skin");
        }
    }
    if skin {
        ringer_game::skin::demo::run(cfg);
    } else if screens {
        ringer_game::collection::tour::run(cfg);
    } else if race {
        ringer_game::race_mode::run(cfg);
    } else {
        run(cfg);
    }
}
