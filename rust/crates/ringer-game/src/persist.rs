//! Where saves live on this device: the backends behind `platform::Saves` (a
//! [`SaveStore`](crate::platform::SaveStore)), and the player's settings.
//!
//! The JSON shapes and keys are ringer-core's (`save::SETTINGS_KEY`, `PROGRESS_KEY`,
//! `WALLET_KEY`; `save::load` merges like the TS `{ ...defaults, ...saved }`), so a save from the
//! Electron or web build loads unchanged.
//!
//! - native, [`FileStore`]: `<data dir>/<key>.json` holds the JSON text exactly as the TS game
//!   kept it, written through a temp file; `<key>.at` holds when it changed (ms since the epoch,
//!   for Steam Cloud's keep-newest rule). The data dir is the OS one (Windows
//!   `%APPDATA%\Ringer3D`, macOS `~/Library/Application Support/Ringer3D`, else
//!   `$XDG_DATA_HOME/ringer3d` or `~/.local/share/ringer3d`), or `--data DIR`.
//! - web, [`WebStore`]: `localStorage[key]` (the TS game's own entry) and `localStorage[key + ".at"]`.
//! - `--data mem`, and every offscreen/autoplay/tour run unless `--data` is given: memory only
//!   ([`MemStore`](crate::platform::MemStore)), so automated runs never touch a player's saves.
//!
//! Settings: [`GameSettings`] is loaded at start-up; screens change it and call
//! [`GameSettings::changed`], and it is written back once at the end of the frame.

use std::path::PathBuf;

use bevy::prelude::*;
use ringer_core::save::{self, SETTINGS_KEY, Settings};

use crate::platform::{MemStore, SaveStore, Saved, Saves};

/// One file per key in a directory.
pub struct FileStore(pub PathBuf);

impl SaveStore for FileStore {
    fn read(&self, key: &str) -> Option<Saved> {
        let data = std::fs::read_to_string(self.0.join(format!("{key}.json"))).ok()?;
        let at = std::fs::read_to_string(self.0.join(format!("{key}.at"))).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        Some(Saved { at, data })
    }
    fn write(&mut self, key: &str, saved: Saved) {
        let d = &self.0;
        let res = std::fs::create_dir_all(d).and_then(|_| {
            let tmp = d.join(format!("{key}.json.tmp"));
            std::fs::write(&tmp, &saved.data)?;
            std::fs::rename(&tmp, d.join(format!("{key}.json")))?;
            std::fs::write(d.join(format!("{key}.at")), saved.at.to_string())
        });
        if let Err(e) = res {
            warn!("ringer: could not save {key} in {}: {e}", d.display());
        }
    }
}

/// localStorage, as the TS game used it.
#[cfg(target_arch = "wasm32")]
pub struct WebStore;

#[cfg(target_arch = "wasm32")]
impl SaveStore for WebStore {
    fn read(&self, key: &str) -> Option<Saved> {
        let s = web_sys::window()?.local_storage().ok()??;
        let data = s.get_item(key).ok()??;
        let at = s.get_item(&format!("{key}.at")).ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(0);
        Some(Saved { at, data })
    }
    fn write(&mut self, key: &str, saved: Saved) {
        if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
            let _ = s.set_item(key, &saved.data);
            let _ = s.set_item(&format!("{key}.at"), &saved.at.to_string());
        }
    }
}

/// The store for this run, from `--data`: "mem", a directory, or (None) the platform's own;
/// automated runs default to memory.
pub fn store_for(data: Option<&str>, automated: bool) -> Box<dyn SaveStore> {
    match data {
        Some("mem") => Box::new(MemStore::default()),
        Some(dir) => Box::new(FileStore(PathBuf::from(dir))),
        None if automated => Box::new(MemStore::default()),
        None => platform_store(),
    }
}

#[cfg(target_arch = "wasm32")]
fn platform_store() -> Box<dyn SaveStore> {
    Box::new(WebStore)
}

#[cfg(not(target_arch = "wasm32"))]
fn platform_store() -> Box<dyn SaveStore> {
    match data_dir() {
        Some(d) => {
            info!("ringer: saves in {}", d.display());
            Box::new(FileStore(d))
        }
        None => Box::new(MemStore::default()),
    }
}

/// The OS data directory for the game, by the usual conventions (no extra crate).
#[cfg(not(target_arch = "wasm32"))]
pub fn data_dir() -> Option<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "windows") {
        env("APPDATA").map(|p| p.join("Ringer3D"))
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|p| p.join("Library/Application Support/Ringer3D"))
    } else {
        env("XDG_DATA_HOME").or_else(|| env("HOME").map(|h| h.join(".local/share"))).map(|p| p.join("ringer3d"))
    }
}

/// Milliseconds since the Unix epoch (save stamps).
pub fn epoch_ms() -> i64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as i64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
    }
}

/// The player's settings (`ringer3d.settings.v1`).
#[derive(Resource, Clone, Debug, Default)]
pub struct GameSettings {
    pub s: Settings,
    dirty: bool,
}

impl GameSettings {
    pub fn changed(&mut self) {
        self.dirty = true;
    }
}

/// A record of `T` from the saves (defaults when missing or unreadable).
pub fn read_record<T: for<'a> serde::Deserialize<'a> + serde::Serialize + Default>(saves: &Saves, key: &str) -> T {
    save::load(saves.read(key).map(|s| s.data).as_deref())
}

pub fn write_record<T: serde::Serialize>(saves: &mut Saves, key: &str, v: &T) {
    if let Ok(j) = serde_json::to_string(v) {
        saves.put(key, j, epoch_ms());
    }
}

pub struct PersistPlugin;

impl Plugin for PersistPlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<Saves>() {
            app.insert_resource(Saves::new(Box::new(MemStore::default())));
        }
        let s: Settings = read_record(app.world().resource::<Saves>(), SETTINGS_KEY);
        app.insert_resource(GameSettings { s, dirty: false }).add_systems(Last, write_settings).add_systems(PostUpdate, apply_brightness);
    }
}

/// Every camera's exposure as made (`view.rs`, `race_mode/view.rs`), in EV100.
pub const BASE_EV100: f32 = -1.0;

/// The settings' brightness, -1..1 stops (0 when unset or not finite).
pub fn brightness(s: &Settings) -> f32 {
    if s.brightness.is_finite() { s.brightness.clamp(-1.0, 1.0) as f32 } else { 0.0 }
}

/// The brightness setting on every 3D camera: one stop brighter is one EV lower.
fn apply_brightness(g: Res<GameSettings>, mut cams: Query<&mut bevy::camera::Exposure>) {
    let ev = BASE_EV100 - brightness(&g.s);
    for mut e in &mut cams {
        if (e.ev100 - ev).abs() > 1e-4 {
            e.ev100 = ev;
        }
    }
}

fn write_settings(mut g: ResMut<GameSettings>, mut saves: ResMut<Saves>) {
    if g.dirty {
        g.dirty = false;
        write_record(&mut saves, SETTINGS_KEY, &g.s);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn a_file_store_keeps_ts_json_and_its_stamp() {
        let dir = std::env::temp_dir().join(format!("ringer-persist-{}", std::process::id()));
        let mut st = FileStore(dir.clone());
        st.write(SETTINGS_KEY, Saved { at: 42, data: r#"{"playerName":"Vee","guide":"short","sfx":0.5}"#.into() });
        let saves = Saves::new(Box::new(FileStore(dir.clone())));
        let s: Settings = read_record(&saves, SETTINGS_KEY);
        assert_eq!((s.player_name.as_str(), s.guide, s.sfx, s.music), ("Vee", save::GuideMode::Short, 0.5, 0.35));
        assert_eq!(saves.read(SETTINGS_KEY).unwrap().at, 42);
        assert_eq!(std::fs::read_to_string(dir.join(format!("{SETTINGS_KEY}.json"))).unwrap(), r#"{"playerName":"Vee","guide":"short","sfx":0.5}"#);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod brightness_tests {
    use super::*;

    #[test]
    fn brightness_is_clamped_and_safe() {
        let mut s = Settings::default();
        assert_eq!(brightness(&s), 0.0);
        s.brightness = 3.0;
        assert_eq!(brightness(&s), 1.0);
        s.brightness = -0.5;
        assert_eq!(brightness(&s), -0.5);
        s.brightness = f64::NAN;
        assert_eq!(brightness(&s), 0.0);
        // Old saves without the field load as 0.
        let old: Settings = serde_json::from_str(r#"{"playerName":"A"}"#).unwrap();
        assert_eq!(old.brightness, 0.0);
    }
}
