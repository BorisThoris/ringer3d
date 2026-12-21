//! Saved settings and progress, in the same JSON shapes the TS game stored
//! (`ringer3d.settings.v1`, `ringer3d.progress.v1`), so a save carried by Steam Cloud from the
//! Electron build loads in the native one. Missing fields take their defaults, as the TS
//! `{ ...fallback, ...saved }` did. Where the bytes are kept (a file, Steam Cloud,
//! localStorage on the web) is the game crate's business.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use crate::story::GuideMode;

pub const SETTINGS_KEY: &str = "ringer3d.settings.v1";
pub const PROGRESS_KEY: &str = "ringer3d.progress.v1";
pub const WALLET_KEY: &str = "ringer3d.wallet.v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Low,
    Medium,
    High,
}

/// 'p2p' needs no server, 'server' uses a lobby server, 'steam' Steam lobbies and P2P.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NetMode {
    P2p,
    Server,
    Steam,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub player_name: String,
    pub marble: String,
    pub quality: Quality,
    pub sfx: f64,
    pub music: f64,
    pub guide: GuideMode,
    pub haptics: bool,
    pub aim_sensitivity: f64,
    /// Picture brightness in exposure stops, -1 (darker) to +1 (brighter); 0 is the look as made.
    pub brightness: f64,
    pub lobby_url: String,
    pub net_mode: NetMode,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            player_name: "Player".into(),
            marble: "ember".into(),
            quality: Quality::High,
            sfx: 0.8,
            music: 0.35,
            guide: GuideMode::Full,
            haptics: true,
            aim_sensitivity: 1.0,
            brightness: 0.0,
            lobby_url: "wss://localhost:8787".into(),
            net_mode: NetMode::P2p,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub played: u64,
    pub won: u64,
    pub captured: u64,
    /// Wins in a row right now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streak: Option<u64>,
    /// The longest run of wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_streak: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TowerRun {
    pub fighter: String,
    pub stage: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub unlocked: Vec<String>,
    /// Fighters who have finished the tower.
    pub cleared: Vec<String>,
    /// Furthest stage reached per fighter.
    pub best: BTreeMap<String, usize>,
    /// Saved in-progress tower run.
    pub run: Option<TowerRun>,
    pub stats: Stats,
}

impl Default for Progress {
    fn default() -> Self {
        Progress { unlocked: ["ember", "tide", "pip", "jade"].map(String::from).to_vec(), cleared: Vec::new(), best: BTreeMap::new(), run: None, stats: Stats::default() }
    }
}

/// Parse a save like the TS `{ ...defaults, ...saved }`: every saved field that reads back is
/// kept, anything missing or unreadable (an unknown enum value from a newer build, a wrong type)
/// keeps its default on its own, without throwing the rest of the save away.
pub fn load<T: for<'a> Deserialize<'a> + Serialize + Default>(raw: Option<&str>) -> T {
    let Some(saved) = raw.and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok()) else { return T::default() };
    let serde_json::Value::Object(saved) = saved else { return T::default() };
    let Ok(serde_json::Value::Object(mut merged)) = serde_json::to_value(T::default()) else { return T::default() };
    for (k, v) in saved {
        let mut trial = merged.clone();
        trial.insert(k.clone(), v.clone());
        if serde_json::from_value::<T>(serde_json::Value::Object(trial)).is_ok() {
            merged.insert(k, v);
        }
    }
    serde_json::from_value(serde_json::Value::Object(merged)).unwrap_or_default()
}

/// The weaker of two guide settings: a Tower floor can tighten the player's own choice.
pub fn cap_guide(mode: GuideMode, cap: Option<GuideMode>) -> GuideMode {
    let rank = |g: GuideMode| match g {
        GuideMode::Off => 0,
        GuideMode::Short => 1,
        GuideMode::Full => 2,
    };
    match cap {
        Some(c) if rank(c) < rank(mode) => c,
        _ => mode,
    }
}

/// How long the aim guide line is (units).
pub fn guide_length(mode: GuideMode) -> f64 {
    match mode {
        GuideMode::Full => 9.0,
        GuideMode::Short => 2.2,
        GuideMode::Off => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn loads_a_ts_save_and_fills_gaps() {
        let s: Settings = load(Some(r#"{"playerName":"Vee","marble":"tide","quality":"medium","guide":"short","netMode":"steam"}"#));
        assert_eq!((s.player_name.as_str(), s.marble.as_str(), s.quality, s.guide, s.net_mode), ("Vee", "tide", Quality::Medium, GuideMode::Short, NetMode::Steam));
        assert_eq!(s.sfx, 0.8);
        let p: Progress = load(Some(r#"{"unlocked":["ember"],"best":{"ember":3},"run":{"fighter":"ember","stage":3},"stats":{"played":4,"won":2,"captured":20,"streak":1}}"#));
        assert_eq!(p.best["ember"], 3);
        assert_eq!(p.run.as_ref().unwrap().stage, 3);
        assert_eq!(p.stats.streak, Some(1));
        let back = serde_json::to_string(&p.stats).unwrap();
        assert_eq!(back, r#"{"played":4,"won":2,"captured":20,"streak":1}"#);
        let d: Progress = load(Some("not json"));
        assert_eq!(d.unlocked.len(), 4);
        // One field a newer build wrote differently must not reset the others.
        let s: Settings = load(Some(r#"{"playerName":"Vee","quality":"ultra","sfx":"loud","guide":"off"}"#));
        assert_eq!((s.player_name.as_str(), s.quality, s.sfx, s.guide), ("Vee", Quality::High, 0.8, GuideMode::Off));
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn guide_caps() {
        assert_eq!(cap_guide(GuideMode::Full, Some(GuideMode::Short)), GuideMode::Short);
        assert_eq!(cap_guide(GuideMode::Off, Some(GuideMode::Full)), GuideMode::Off);
        assert_eq!(cap_guide(GuideMode::Short, None), GuideMode::Short);
    }
}
