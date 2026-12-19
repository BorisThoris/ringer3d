//! The "keep coming back" layer, ported from the Roblox play-store build and translated for
//! Steam (single player first, online where it exists). Pure rules are ringer-core's
//! (`profile`, `coach`, `shot_check`, `progression`, `flex`, `premium`); this module shows them.
//!
//! - [`profile`]: the profile card screen (level, XP bar, title, aura rank, rarest marble, Tower
//!   and race bests, the supporter crown) and the Home "Profile" card.
//! - [`home`]: on Home, the XP strip, Chalky the mascot (blinks, watches the pointer / focus,
//!   gives tips) and your equipped marble floating and turning.
//! - [`news`] + [`toast`]: Roblox's server announcements as toasts for your own big moments
//!   (level up, new title, win streak, sweep, a Legendary pull), with Steam Timeline markers.
//! - [`party`]: the level-up banner, confetti on a win, coins flying to the counter.
//! - [`boards`]: Steam leaderboards (Global / Friends / Around me), the Tower board submit.
//! - [`coach`]: first-game tips, each once, saved.
//! - [`replay`]: every shot re-simulated and fingerprinted; V / pad X plays it again.
//! - [`stats`]: F3 (or View + Y on a pad): fps, frame time, memory, the replay check.
//! - [`juice`]: camera trauma, shockwave rings, sparks, "+1", combo calls. Cosmetic only: it
//!   reads the session and never writes it.
//! - [`presence`]: the level and title keys for rich presence.
//!
//! Saved under its own key ([`HOOKS_KEY`]); nothing here writes the wallet or progress saves.

pub mod boards;
pub mod coach;
pub mod home;
pub mod juice;
pub mod news;
pub mod party;
pub mod presence;
pub mod profile;
pub mod replay;
pub mod stats;
pub mod toast;
pub mod tour;

use bevy::{
    prelude::*,
    text::{FontSize, FontSource, FontWeight},
    ui::widget::TextShadow,
};
use ringer_core::coach::Coached;
use ringer_core::premium::SUPPORTER_DLC_APP_ID;
use ringer_core::profile::Card;
use serde::{Deserialize, Serialize};

use crate::collection::{CollectionSet, Economy};
use crate::persist::{GameSettings, read_record, write_record};
use crate::platform::{PlatformRes, RaceRecord, Saves};
use crate::ui::{UiTheme, ink, rgb};

/// The hooks' own save (Steam Cloud needs it in `catalog::CLOUD_FILES`: see the hand-back).
pub const HOOKS_KEY: &str = ringer_steam::catalog::HOOKS_KEY;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HooksSave {
    pub coached: Coached,
    /// The supporter thank-you card has been shown.
    pub thanked: bool,
}

#[derive(Resource, Default, Debug)]
pub struct Hooks {
    pub save: HooksSave,
    dirty: bool,
}

impl Hooks {
    pub fn changed(&mut self) {
        self.dirty = true;
    }
}

/// The profile as it stands, recomputed when the economy, the Tower or the race record change.
#[derive(Resource, Clone, Debug)]
pub struct ProfileNow {
    pub card: Card,
    /// The marble the player plays with (the pet, the profile's big marble).
    pub equipped: String,
    key: Option<(u64, usize, usize, Option<u64>, bool, String)>,
}

impl Default for ProfileNow {
    fn default() -> Self {
        let w = ringer_core::economy::fresh_wallet();
        ProfileNow { card: Card::new("Player", &Default::default(), &w, 0, 0, None, false), equipped: "ember".into(), key: None }
    }
}

/// Whether the player owns the Supporter Pack DLC (never while its App ID is unset).
pub fn supporter(p: &PlatformRes) -> bool {
    SUPPORTER_DLC_APP_ID != 0 && p.get().owns_dlc(SUPPORTER_DLC_APP_ID)
}

/// Runs after the economy has applied this frame's match and actions.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct HooksSet;

pub struct HooksPlugin {
    /// The screen shell runs (menus, UI kit): add the screens and everything drawn.
    pub shell: bool,
}

impl Plugin for HooksPlugin {
    fn build(&self, app: &mut App) {
        let save: HooksSave = app.world().get_resource::<Saves>().map(|s| read_record(s, HOOKS_KEY)).unwrap_or_default();
        app.insert_resource(Hooks { save, dirty: false })
            .init_resource::<ProfileNow>()
            .configure_sets(Update, HooksSet.after(CollectionSet))
            .add_systems(Update, refresh_profile.in_set(HooksSet))
            .add_systems(Last, write_save)
            .add_plugins((news::NewsPlugin, replay::ReplayPlugin { shell: self.shell }, presence::PresencePlugin, boards::BoardsPlugin { shell: self.shell }));
        if self.shell {
            app.add_plugins((toast::ToastPlugin, party::PartyPlugin, home::HomeHooksPlugin, profile::ProfilePlugin, coach::CoachPlugin, stats::StatsPlugin, juice::JuicePlugin));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn refresh_profile(
    eco: Res<Economy>,
    tower: Option<Res<crate::tower::TowerRecords>>,
    race: Res<RaceRecord>,
    settings: Option<Res<GameSettings>>,
    platform: Res<PlatformRes>,
    mut now: ResMut<ProfileNow>,
) {
    let sup = supporter(&platform);
    // Steam names may use letters the UI fonts cannot draw (crate::font_cover); fold or drop them.
    let drawable = |n: &str| crate::font_cover::display_name(n).map(|(s, _)| s);
    let name = platform.get().user().and_then(|u| drawable(&u.name)).or_else(|| settings.as_ref().and_then(|s| drawable(&s.s.player_name))).unwrap_or_else(|| "Player".into());
    let (best, cleared) = tower.as_ref().map(|t| (t.progress.best.values().copied().max().unwrap_or(0), t.progress.cleared.len())).unwrap_or((0, 0));
    let key = (eco.version, best, cleared, race.best_time.map(f64::to_bits), sup, name.clone());
    if now.key.as_ref() == Some(&key) {
        return;
    }
    now.card = Card::new(&name, &eco.progress.stats, &eco.wallet, best, cleared, race.best_time, sup);
    now.equipped = eco.equipped.clone();
    now.key = Some(key);
}

fn write_save(mut h: ResMut<Hooks>, saves: Option<ResMut<Saves>>) {
    if !h.dirty {
        return;
    }
    h.dirty = false;
    if let Some(mut saves) = saves {
        write_record(&mut saves, HOOKS_KEY, &h.save);
    }
}

// ---- small drawing helpers the hooks share (the UI kit's type) ----------------------------------

/// Text in the kit's fonts (title = Bricolage Grotesque, else Manrope); never below `ui::MIN_TEXT`.
pub fn text(theme: &UiTheme, s: impl Into<String>, size: f32, title: bool, color: Color) -> impl Bundle {
    let font = if title { theme.fonts.title.clone() } else { theme.fonts.body.clone() };
    (
        Text::new(s),
        TextFont { font: FontSource::Handle(font), font_size: FontSize::Px(size.max(crate::ui::MIN_TEXT)), weight: FontWeight(if title { 800 } else { 600 }), ..default() },
        TextColor(color),
    )
}

/// Title type in cream with the ink drop shadow.
pub fn title_text(theme: &UiTheme, s: impl Into<String>, size: f32) -> impl Bundle {
    (text(theme, s, size, true, rgb(crate::ui::CREAM)), TextShadow { offset: Vec2::new(2.0, 4.0), color: ink() })
}

/// An absolutely placed node.
pub fn abs(left: Option<f32>, top: Option<f32>, right: Option<f32>, bottom: Option<f32>) -> Node {
    let v = |x: Option<f32>| x.map(Val::Px).unwrap_or(Val::Auto);
    Node { position_type: PositionType::Absolute, left: v(left), top: v(top), right: v(right), bottom: v(bottom), ..default() }
}

/// Tier colours as the collection screens draw them.
pub fn tier_rgb(t: ringer_core::forge::Tier) -> Color {
    rgb(crate::collection::tier_color(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_save_round_trips_and_tolerates_junk() {
        let mut s = HooksSave::default();
        s.coached.seen.push("aim".into());
        s.thanked = true;
        let j = serde_json::to_string(&s).unwrap();
        let back: HooksSave = ringer_core::save::load(Some(&j));
        assert_eq!(back, s);
        let junk: HooksSave = ringer_core::save::load(Some(r#"{"coached":5,"thanked":true}"#));
        assert!(junk.thanked && junk.coached.seen.is_empty());
    }
}
