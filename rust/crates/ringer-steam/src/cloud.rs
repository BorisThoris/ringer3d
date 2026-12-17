//! Steam Cloud saves: the three save stores of `ringer_core::save` (settings, progress, wallet),
//! one Remote Storage file each, in the TS game's envelope `{"at": <ms since epoch>, "data": ...}`
//! so a cloud save written by the Electron build loads here and the other way round.
//!
//! Conflict rule: keep the newest. On launch the newer of this device's copy and the cloud copy
//! wins; after that every change is written through. A damaged cloud file loses to the local copy.
//! Times come in as arguments (no clock in here), so this compiles and tests the same on wasm32.

use serde_json::Value;

use crate::Platform;
use crate::catalog::CLOUD_FILES;

/// The cloud file for a save key (`ringer_core::save::*_KEY`).
pub fn file_for_key(key: &str) -> Option<&'static str> {
    CLOUD_FILES.iter().find(|(k, _)| *k == key).map(|(_, f)| *f)
}

/// A save as one device holds it: when it was last changed, and its JSON text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// Milliseconds since the Unix epoch.
    pub at: i64,
    pub data: String,
}

/// What the cloud holds for one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Remote {
    Missing,
    /// There, but not an envelope we can read.
    Damaged,
    At(Saved),
}

/// Wrap a save for the cloud. `data` must be JSON (the store's serialized value).
pub fn wrap(at: i64, data: &str) -> Vec<u8> {
    let data: Value = serde_json::from_str(data).unwrap_or(Value::Null);
    serde_json::json!({ "at": at, "data": data }).to_string().into_bytes()
}

/// Read a cloud file's bytes.
pub fn unwrap(bytes: Option<&[u8]>) -> Remote {
    let Some(bytes) = bytes else { return Remote::Missing };
    let Ok(Value::Object(o)) = serde_json::from_slice::<Value>(bytes) else { return Remote::Damaged };
    match (o.get("at").and_then(Value::as_f64), o.get("data")) {
        (Some(at), Some(data)) if at.is_finite() && !data.is_null() => Remote::At(Saved { at: at as i64, data: data.to_string() }),
        _ => Remote::Damaged,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// The cloud copy is newer: load it into the game.
    UseCloud,
    /// The local copy is newer, or the cloud has none (or a damaged one): upload it.
    UploadLocal,
    /// Same time on both sides.
    InSync,
    /// Neither side has a save.
    Nothing,
}

/// The keep-newest rule.
pub fn decide(local_at: Option<i64>, remote: &Remote) -> Decision {
    match (local_at, remote) {
        (None, Remote::At(_)) => Decision::UseCloud,
        (Some(l), Remote::At(r)) if r.at > l => Decision::UseCloud,
        (Some(l), Remote::At(r)) if r.at < l => Decision::UploadLocal,
        (Some(_), Remote::At(_)) => Decision::InSync,
        (Some(_), Remote::Missing | Remote::Damaged) => Decision::UploadLocal,
        (None, Remote::Missing | Remote::Damaged) => Decision::Nothing,
    }
}

/// What a launch-time sync of one file did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Synced {
    /// Load this into the game (and remember its `at` as the local time).
    Downloaded(Saved),
    /// The local copy went up (false: the write failed, e.g. Cloud is off for the app).
    Uploaded(bool),
    Unchanged,
}

/// Launch-time sync of one file: read the cloud, apply the rule, upload or hand back the newer copy.
pub fn sync(p: &dyn Platform, file: &str, local: Option<&Saved>) -> Synced {
    let remote = unwrap(p.cloud_read(file).as_deref());
    match decide(local.map(|c| c.at), &remote) {
        Decision::UseCloud => match remote {
            Remote::At(c) => Synced::Downloaded(c),
            _ => Synced::Unchanged,
        },
        Decision::UploadLocal => {
            let l = local.expect("UploadLocal needs a local copy");
            Synced::Uploaded(p.cloud_write(file, &wrap(l.at, &l.data)))
        }
        Decision::InSync | Decision::Nothing => Synced::Unchanged,
    }
}

/// Write-through after a change (debounce it in the game, as the TS did: 2.5 s).
pub fn save(p: &dyn Platform, file: &str, at: i64, data: &str) -> bool {
    p.cloud_write(file, &wrap(at, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NullPlatform;

    fn at(t: i64) -> Remote {
        Remote::At(Saved { at: t, data: "{}".into() })
    }

    #[test]
    fn keep_newest() {
        assert_eq!(decide(Some(100), &at(200)), Decision::UseCloud);
        assert_eq!(decide(Some(300), &at(200)), Decision::UploadLocal);
        assert_eq!(decide(Some(200), &at(200)), Decision::InSync);
        assert_eq!(decide(None, &at(1)), Decision::UseCloud);
        assert_eq!(decide(Some(5), &Remote::Missing), Decision::UploadLocal);
        assert_eq!(decide(Some(5), &Remote::Damaged), Decision::UploadLocal);
        assert_eq!(decide(None, &Remote::Missing), Decision::Nothing);
        assert_eq!(decide(None, &Remote::Damaged), Decision::Nothing);
    }

    #[test]
    fn envelopes_match_the_ts_shape() {
        let b = wrap(1_700_000_000_000, r#"{"coins":5}"#);
        assert_eq!(String::from_utf8(b.clone()).unwrap(), r#"{"at":1700000000000,"data":{"coins":5}}"#);
        assert_eq!(unwrap(Some(&b)), Remote::At(Saved { at: 1_700_000_000_000, data: r#"{"coins":5}"#.into() }));
        // As the TS wrote it (key order differs, float time).
        let ts = br#"{"data":{"playerName":"Vee"},"at":1.7e12}"#;
        assert!(matches!(unwrap(Some(ts)), Remote::At(Saved { at: 1_700_000_000_000, .. })));
        assert_eq!(unwrap(Some(b"not json")), Remote::Damaged);
        assert_eq!(unwrap(Some(br#"{"at":"soon","data":{}}"#)), Remote::Damaged);
        assert_eq!(unwrap(Some(br#"{"at":5}"#)), Remote::Damaged);
        assert_eq!(unwrap(None), Remote::Missing);
    }

    #[test]
    fn files_are_the_ts_names_for_the_save_keys() {
        use ringer_core::save::{PROGRESS_KEY, SETTINGS_KEY, WALLET_KEY};
        assert_eq!(file_for_key(SETTINGS_KEY), Some("settings.json"));
        assert_eq!(file_for_key(PROGRESS_KEY), Some("progress.json"));
        assert_eq!(file_for_key(WALLET_KEY), Some("wallet.json"));
        assert_eq!(file_for_key("nope"), None);
    }

    #[test]
    fn sync_round_trip_on_the_null_platform() {
        let p = NullPlatform::default();
        let mine = Saved { at: 10, data: r#"{"coins":1}"#.into() };
        assert_eq!(sync(&p, "wallet.json", Some(&mine)), Synced::Uploaded(true));
        assert_eq!(sync(&p, "wallet.json", Some(&mine)), Synced::Unchanged);
        // Another device saved later.
        assert!(save(&p, "wallet.json", 20, r#"{"coins":9}"#));
        assert_eq!(sync(&p, "wallet.json", Some(&mine)), Synced::Downloaded(Saved { at: 20, data: r#"{"coins":9}"#.into() }));
        // A save the game loads keeps every field the TS shape had.
        let w: ringer_core::economy::Wallet = ringer_core::save::load(Some(r#"{"coins":9}"#));
        assert_eq!(w.coins, 9);
        // A damaged cloud file is replaced by the local copy.
        assert!(p.cloud_write("settings.json", b"garbage"));
        assert_eq!(sync(&p, "settings.json", Some(&mine)), Synced::Uploaded(true));
        assert_eq!(sync(&p, "progress.json", None), Synced::Unchanged);
    }
}
