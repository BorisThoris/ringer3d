//! `ringer-game [--scene match|closeup] [--autoplay] [--seed N] [--time S] [--out DIR] [--size WxH]
//!  [--frames N] [--warm N] [--assets DIR] [--no-ink]`
//! On the web the same options come from the page URL: `?autoplay=1&seed=7&scene=closeup`.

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
        _ => {}
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let mut cfg = Config::default();
    if let Ok(dir) = std::env::var("RINGER_ASSETS") {
        cfg.asset_root = dir;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let key = args[i].trim_start_matches("--");
        match key {
            "no-ink" => cfg.ink = false,
            "autoplay" => cfg.autoplay = true,
            _ => {
                if let Some(val) = args.get(i + 1) {
                    apply(&mut cfg, key, val);
                }
                i += 1;
            }
        }
        i += 1;
    }
    run(cfg);
}

#[cfg(target_arch = "wasm32")]
fn main() {
    let mut cfg = Config::default();
    if let Some(search) = web_sys::window().and_then(|w| w.location().search().ok()) {
        if let Ok(params) = web_sys::UrlSearchParams::new_with_str(&search) {
            for key in ["scene", "time", "size", "ink", "autoplay", "seed"] {
                if let Some(v) = params.get(key) {
                    apply(&mut cfg, key, &v);
                }
            }
        }
    }
    run(cfg);
}
