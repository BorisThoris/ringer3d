//! Rich presence keys for the level and title (Roblox showed them on the nameplate; on Steam
//! friends see them next to your name). The platform's `presence::set` clears every key whenever
//! the state changes, so these are put back right after it, whenever it may have re-sent.
//!
//! Keys: `level` ("12"), `title` ("Sharpshooter"). They show once the `steam_display` tokens use
//! them (`catalog::PRESENCE_TOKENS`, e.g. "#Menu" -> "Lv %level% %title%: in the menu"; see the
//! hand-back's adoption note).

use bevy::prelude::*;
use ringer_steam::presence::Presence;

use super::ProfileNow;
use crate::platform::{PlatformRes, PlatformSet, PlayContext, PresenceState};
use crate::session::Session;

pub const KEY_LEVEL: &str = "level";
pub const KEY_TITLE: &str = "title";

pub struct PresencePlugin;

impl Plugin for PresencePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, put_back.after(PlatformSet).after(super::HooksSet));
    }
}

/// The keys this layer adds for a profile.
pub fn keys(p: &ProfileNow) -> [(&'static str, String); 2] {
    [(KEY_LEVEL, p.card.level.level.to_string()), (KEY_TITLE, p.card.title.to_string())]
}

#[allow(clippy::type_complexity)]
fn put_back(
    platform: Res<PlatformRes>,
    st: Res<PresenceState>,
    s: Option<Res<Session>>,
    ctx: Res<PlayContext>,
    profile: Res<ProfileNow>,
    mut last: Local<Option<(Presence, Option<(u64, usize)>, Option<Vec<u32>>, u32, &'static str)>>,
    mut again: Local<u8>,
) {
    // What presence_sync keys its re-sends on: the state, the group and (in a match) the scores.
    let scores = match (&st.state, &s) {
        (Presence::Match { .. } | Presence::Online { .. }, Some(s)) => Some(s.m.scores.clone()),
        _ => None,
    };
    let _ = ctx;
    let now = (st.state.clone(), st.group, scores, profile.card.level.level, profile.card.title);
    // A state set late in a frame is sent by presence_sync the next frame (clearing these keys),
    // so put them back for a few frames after any change.
    if last.as_ref() != Some(&now) {
        *again = 3;
        *last = Some(now);
    }
    if *again == 0 {
        return;
    }
    *again -= 1;
    for (k, v) in keys(&profile) {
        platform.get().set_presence(k, Some(&v));
    }
}
