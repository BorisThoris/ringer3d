//! What's news (Roblox `Social.announce`): read from the economy as it changes, never written
//! back. A level up, a new title, a win streak, a sweep, a Legendary or Shiny pull become a toast,
//! a [`Celebrate`] for the party layer, and (the big ones) a Steam Timeline marker.

use bevy::prelude::*;
use ringer_core::forge::collectible_from_id;
use ringer_core::forge::collectible_look;
use ringer_core::profile::{self, News, NewsKind};
use ringer_core::save::Stats;
use ringer_steam::Marker;

use super::HooksSet;
use super::toast::Toasts;
use crate::collection::Economy;
use crate::platform::{MatchFinished, PlatformRes};

/// Something to throw a party for (party.rs draws it).
#[derive(Message, Clone, Debug, PartialEq)]
pub enum Celebrate {
    LevelUp(u32),
    Win,
    /// Coins just earned (they fly to the counter).
    Coins(u64),
}

/// Built-in Steam Timeline icons for the hooks' markers (Valve's `steam_*` set).
pub mod icons {
    pub const LEVEL_UP: &str = "steam_star";
    pub const PULL: &str = "steam_gem";
    pub const STREAK: &str = "steam_crown";
    pub const REPLAY: &str = "steam_view";
}

/// The marker for a piece of news (None for the small ones).
pub fn marker_for(n: &News) -> Option<Marker> {
    if !n.big {
        return None;
    }
    let (icon, priority) = match n.kind {
        NewsKind::LevelUp | NewsKind::Title => (icons::LEVEL_UP, 600),
        NewsKind::Pull => (icons::PULL, 700),
        NewsKind::Streak | NewsKind::Sweep => (icons::STREAK, 750),
    };
    Some(Marker { icon, title: n.text.clone(), description: String::new(), priority, featured: matches!(n.kind, NewsKind::Sweep | NewsKind::Pull) })
}

/// The accent colour a toast uses for each kind.
pub fn accent(kind: NewsKind) -> u32 {
    match kind {
        NewsKind::LevelUp | NewsKind::Title => 0xffd23f,
        NewsKind::Streak => 0xff823c,
        NewsKind::Sweep => 0x78dcff,
        NewsKind::Pull => 0xffaa1e,
    }
}

#[derive(Default)]
struct Seen {
    stats: Option<Stats>,
    owned: Vec<String>,
    coins: u64,
    version: Option<u64>,
}

pub struct NewsPlugin;

impl Plugin for NewsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Celebrate>().add_systems(Update, watch.in_set(HooksSet));
    }
}

#[allow(clippy::too_many_arguments)]
fn watch(
    eco: Res<Economy>,
    platform: Res<PlatformRes>,
    mut finished: MessageReader<MatchFinished>,
    mut toasts: Option<ResMut<Toasts>>,
    mut party: MessageWriter<Celebrate>,
    mut seen: Local<Seen>,
    mut pending: Local<Option<(bool, u32)>>,
) {
    for f in finished.read() {
        *pending = Some((f.won, f.mine));
        if f.won {
            party.write(Celebrate::Win);
        }
    }
    if seen.version == Some(eco.version) {
        return;
    }
    let first = seen.version.is_none();
    seen.version = Some(eco.version);
    let stats = eco.progress.stats.clone();
    let owned: Vec<String> = eco.wallet.owned.iter().map(|o| o.id.clone()).collect();
    let coins = eco.wallet.coins;
    // The first look is the loaded save: nothing is news yet.
    if first {
        *seen = Seen { stats: Some(stats), owned, coins, version: Some(eco.version) };
        return;
    }
    let mut news: Vec<News> = Vec::new();
    if let Some(before) = &seen.stats {
        if *before != stats {
            match pending.take() {
                Some((won, mine)) => news.extend(profile::match_news(before, &stats, won, mine)),
                None => news.extend(profile::level_news(before, &stats)),
            }
        }
    }
    for id in owned.iter().filter(|id| !seen.owned.contains(id)) {
        if let Some(c) = collectible_from_id(id) {
            let name = collectible_look(id).map(|l| l.name).unwrap_or_else(|| "marble".into());
            news.extend(profile::pull_news(c.tier, &name, c.shiny));
        }
    }
    if coins > seen.coins {
        party.write(Celebrate::Coins(coins - seen.coins));
    }
    for n in &news {
        if n.kind == NewsKind::LevelUp {
            let lv = ringer_core::progression::player_level(stats.played, stats.won, stats.captured).level;
            party.write(Celebrate::LevelUp(lv));
        }
        if let Some(t) = toasts.as_mut() {
            t.push(n.text.clone(), accent(n.kind));
        }
        if let Some(m) = marker_for(n) {
            platform.get().timeline_marker(&m);
        }
    }
    *seen = Seen { stats: Some(stats), owned, coins, version: Some(eco.version) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_news_gets_a_marker_small_news_does_not() {
        let small = News { kind: NewsKind::LevelUp, text: "Level 3!".into(), big: false };
        assert!(marker_for(&small).is_none());
        let pull = News { kind: NewsKind::Pull, text: "You unboxed a MYTHIC Nova!".into(), big: true };
        let m = marker_for(&pull).unwrap();
        assert!(m.featured && m.icon.starts_with("steam_") && m.priority <= ringer_steam::catalog::TIMELINE_MAX_PRIORITY);
    }
}
