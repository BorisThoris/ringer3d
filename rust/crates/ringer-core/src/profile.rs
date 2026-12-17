//! Showing off, on Steam (port of the Roblox play-store `Social.luau` nameplates and
//! announcements, and the `Rewards.luau` level bar). Roblox drew these over every player's head
//! and shouted them to the whole server; a Steam game has no server full of strangers, so the
//! same facts become a profile card, toasts for your own big moments, the rich presence line
//! friends see, and a small tag the opponent sees in online versus.
//!
//! Levels, titles, aura and ranks are `progression` and `flex`: this module only reads them.
//! (The Roblox build counted XP as 10 a game + 15 a win over `25 n (n - 1)`; the native game
//! keeps the TS formula in `progression::player_level`, which the LEVEL_20 achievement and the
//! Prism grant already use, so there is one level number, not two.)

use crate::economy::Wallet;
use crate::flex;
use crate::forge::{Effect, Tier, collectible_from_id, collectible_look};
use crate::premium;
use crate::progression::{Level, new_title, player_level, title_for};
use crate::save::Stats;

/// A count the way games print them: 950, 1.2K, 34K, 1.5M (Roblox `Social.short`).
pub fn short(n: u64) -> String {
    fn trim(s: String, unit: &str) -> String {
        let s = s.strip_suffix(".0").map(str::to_string).unwrap_or(s);
        format!("{s}{unit}")
    }
    if n >= 1_000_000 {
        trim(format!("{:.1}", n as f64 / 1e6), "M")
    } else if n >= 10_000 {
        format!("{}K", n / 1000)
    } else if n >= 1000 {
        trim(format!("{:.1}", n as f64 / 1000.0), "K")
    } else {
        n.to_string()
    }
}

/// A Marble Mountain time as Roblox printed it on the nameplate: `m:ss.ss`.
pub fn race_time(secs: f64) -> String {
    let secs = secs.max(0.0);
    let m = (secs / 60.0).floor();
    format!("{}:{:05.2}", m as u64, secs - m * 60.0)
}

/// The rarest marble a player has earned or bought: (marble id, name, tier). The free named
/// picks everyone holds don't count (they would be everyone's "best"). Ties go to a Shiny, then
/// a phenomenon, then the one held longest.
pub fn rarest(w: &Wallet) -> Option<(String, String, Tier)> {
    let mut best: Option<((Tier, bool, bool), String, String)> = None;
    let mut consider = |key: (Tier, bool, bool), id: &str, name: String| {
        if best.as_ref().is_none_or(|(k, ..)| key > *k) {
            best = Some((key, id.to_string(), name));
        }
    };
    for o in &w.owned {
        let (shiny, fx) = collectible_from_id(&o.id).map(|c| (c.shiny, c.effect != Effect::None)).unwrap_or((false, false));
        let name = collectible_look(&o.id).map(|l| l.name).unwrap_or_else(|| "Marble".into());
        consider((o.tier, shiny, fx), &o.id, name);
    }
    for id in w.named.iter().flatten() {
        if let Some(m) = premium::named_extra(id) {
            consider((m.rarity, false, m.look.effect.is_some_and(|e| e != Effect::None)), id, m.look.name.clone());
        }
    }
    best.map(|(k, id, name)| (id, name, k.0))
}

/// Everything the profile card (and the Home strip) shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub name: String,
    pub level: Level,
    pub title: &'static str,
    pub aura: u64,
    pub rank: &'static str,
    pub rarest: Option<(String, String, Tier)>,
    pub coins: u64,
    pub played: u64,
    pub won: u64,
    pub captured: u64,
    pub best_streak: u64,
    /// Highest Tower floor reached (1-based), 0 = not climbed yet.
    pub tower_best: usize,
    pub towers_cleared: usize,
    pub race_best: Option<f64>,
    pub supporter: bool,
}

impl Card {
    pub fn new(name: &str, stats: &Stats, w: &Wallet, tower_best: usize, towers_cleared: usize, race_best: Option<f64>, supporter: bool) -> Self {
        let level = player_level(stats.played, stats.won, stats.captured);
        let aura = w.aura.unwrap_or(0);
        Card {
            name: name.to_string(),
            title: title_for(level.level),
            level,
            aura,
            rank: flex::rank(aura),
            rarest: rarest(w),
            coins: w.coins,
            played: stats.played,
            won: stats.won,
            captured: stats.captured,
            best_streak: stats.best_streak.unwrap_or(0),
            tower_best,
            towers_cleared,
            race_best,
            supporter,
        }
    }

    /// How full the XP bar is, 0..1 (Roblox kept a sliver showing: at least 2%).
    pub fn xp_fraction(&self) -> f32 {
        if self.level.need == 0 { 0.0 } else { (self.level.into as f32 / self.level.need as f32).clamp(0.02, 1.0) }
    }
    /// "Lv 12 · Sharpshooter" (a crown for supporters, as Roblox crowned VIPs).
    pub fn title_line(&self) -> String {
        format!("{}Lv {} · {}", if self.supporter { "♛ " } else { "" }, self.level.level, self.title)
    }
    /// "2.5K aura · Main Character".
    pub fn aura_line(&self) -> String {
        format!("{} aura · {}", short(self.aura), self.rank)
    }
    /// The friends-list line: "Level 12 · Tower floor 4", or "Level 12 · Sharpshooter".
    pub fn presence_line(&self, tower_floor: Option<usize>) -> String {
        match tower_floor {
            Some(f) => format!("Level {} · Tower floor {f}", self.level.level),
            None => format!("Level {} · {}", self.level.level, self.title),
        }
    }
    pub fn tag(&self) -> Tag {
        Tag { level: self.level.level, aura: self.aura, best: self.rarest.as_ref().map(|r| r.0.clone()), supporter: self.supporter }
    }
}

// ---- The versus tag: what the other player sees -------------------------------------------------

/// The few facts an opponent sees in online versus (the Roblox nameplate): level (and so the
/// title), aura (and so the rank), the rarest marble's id, the supporter crown. Small text on
/// purpose: it rides in the online hello. Everything is re-derived on the far side, so a forged
/// tag can only lie about cosmetics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub level: u32,
    pub aura: u64,
    pub best: Option<String>,
    pub supporter: bool,
}

pub const TAG_MAX: usize = 96;

impl Tag {
    pub fn encode(&self) -> String {
        format!("t1|{}|{}|{}|{}", self.level, self.aura, self.best.as_deref().unwrap_or(""), self.supporter as u8)
    }
    /// None for anything malformed, too long, or from a later version.
    pub fn decode(s: &str) -> Option<Tag> {
        if s.len() > TAG_MAX {
            return None;
        }
        let p: Vec<&str> = s.split('|').collect();
        if p.len() != 5 || p[0] != "t1" {
            return None;
        }
        let level: u32 = p[1].parse().ok().filter(|l| (1..=10_000).contains(l))?;
        let aura: u64 = p[2].parse().ok()?;
        let best = if p[3].is_empty() {
            None
        } else if p[3].len() <= 48 && p[3].chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            Some(p[3].to_string())
        } else {
            return None;
        };
        let supporter = match p[4] {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        Some(Tag { level, aura, best, supporter })
    }
    pub fn title(&self) -> &'static str {
        title_for(self.level)
    }
    pub fn rank(&self) -> &'static str {
        flex::rank(self.aura)
    }
    /// The best marble's name and tier, looked up here (never trusted from the wire).
    pub fn best_marble(&self) -> Option<(String, Tier)> {
        let id = self.best.as_deref()?;
        if let Some(c) = collectible_from_id(id) {
            return Some((collectible_look(id).map(|l| l.name).unwrap_or_default(), c.tier));
        }
        premium::named_extra(id).map(|m| (m.look.name, m.rarity))
    }
}

// ---- News: Roblox's server announcements, as toasts for your own big moments -------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewsKind {
    LevelUp,
    Title,
    Streak,
    Sweep,
    Pull,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct News {
    pub kind: NewsKind,
    pub text: String,
    /// Worth a Steam Timeline marker.
    pub big: bool,
}

fn news(kind: NewsKind, text: String, big: bool) -> News {
    News { kind, text, big }
}

/// Roblox announced streaks of 3, 5, 10 and every 5 after.
pub fn streak_worth_news(s: u64) -> bool {
    s == 3 || s == 5 || s == 10 || (s > 10 && s % 5 == 0)
}

/// What a finished match is news for: a level up (and a new title), a win streak, a sweep.
/// `before` and `after` are the progress stats around the match; `mine` = captures this match.
pub fn match_news(before: &Stats, after: &Stats, won: bool, mine: u32) -> Vec<News> {
    let mut out = Vec::new();
    let streak = after.streak.unwrap_or(0);
    if won && streak_worth_news(streak) {
        out.push(news(NewsKind::Streak, format!("{streak}-win streak!"), streak >= 5));
    }
    if mine as usize >= crate::TARGET_COUNT {
        out.push(news(NewsKind::Sweep, "You swept the whole ring!".into(), true));
    }
    out.extend(level_news(before, after));
    out
}

/// A level up between two stat snapshots, and the title it brings.
pub fn level_news(before: &Stats, after: &Stats) -> Vec<News> {
    let a = player_level(before.played, before.won, before.captured).level;
    let b = player_level(after.played, after.won, after.captured).level;
    let mut out = Vec::new();
    if b > a {
        out.push(news(NewsKind::LevelUp, format!("Level {b}!"), b % 5 == 0));
        if let Some(t) = new_title(a, b) {
            out.push(news(NewsKind::Title, format!("New title: {t}"), true));
        }
    }
    out
}

/// A marble out of a bag: Legendary and up is news (Roblox `Social.bagOpened`).
pub fn pull_news(tier: Tier, name: &str, shiny: bool) -> Option<News> {
    (tier >= Tier::Legendary || shiny).then(|| news(NewsKind::Pull, format!("You unboxed a {}{} {name}!", if shiny { "SHINY " } else { "" }, tier.as_str().to_uppercase()), true))
}

/// The collectibles in `after` that `before` didn't hold (bag, trade-up, wheel).
pub fn new_marbles<'a>(before: &Wallet, after: &'a Wallet) -> Vec<&'a str> {
    after.owned.iter().filter(|o| !before.owned.iter().any(|b| b.id == o.id)).map(|o| o.id.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::{Owned, fresh_wallet};
    use crate::forge::{local_uid, mint_collectible};

    fn stats(played: u64, won: u64, captured: u64, streak: u64) -> Stats {
        Stats { played, won, captured, streak: Some(streak), best_streak: Some(streak) }
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn counts_print_like_roblox() {
        assert_eq!(short(950), "950");
        assert_eq!(short(1000), "1K");
        assert_eq!(short(1200), "1.2K");
        assert_eq!(short(34_567), "34K");
        assert_eq!(short(1_500_000), "1.5M");
        assert_eq!(short(2_000_000), "2M");
        assert_eq!(race_time(39.5), "0:39.50");
        assert_eq!(race_time(75.25), "1:15.25");
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn streaks_and_sweeps_are_news_like_roblox() {
        let hits: Vec<u64> = (1..=30).filter(|s| streak_worth_news(*s)).collect();
        assert_eq!(hits, vec![3, 5, 10, 15, 20, 25, 30]);
        let n = match_news(&stats(2, 2, 10, 2), &stats(3, 3, 23, 3), true, 13);
        let kinds: Vec<NewsKind> = n.iter().map(|x| x.kind).collect();
        assert!(kinds.contains(&NewsKind::Streak) && kinds.contains(&NewsKind::Sweep));
        // A loss is never streak news, even when the saved streak says 3.
        assert!(match_news(&stats(2, 2, 10, 3), &stats(3, 2, 11, 3), false, 1).iter().all(|x| x.kind != NewsKind::Streak));
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn level_up_and_title() {
        // 0 XP -> level 1; 10 played, 5 won, 30 captured = 520 XP -> level 3 (100 + 200 = 300).
        let n = level_news(&stats(0, 0, 0, 0), &stats(10, 5, 30, 0));
        assert_eq!(n[0], News { kind: NewsKind::LevelUp, text: "Level 3!".into(), big: false });
        assert_eq!(n.len(), 1, "no title between 1 and 3");
        // Up to level 5: "Flicker", and level 5 is a milestone.
        let to5 = Stats { played: 50, won: 0, captured: 0, ..Default::default() }; // 1000 XP: level 5 starts at 1000
        assert_eq!(player_level(50, 0, 0).level, 5);
        let n = level_news(&stats(0, 0, 0, 0), &to5);
        assert!(n[0].big && n[1].text == "New title: Flicker");
        assert!(level_news(&to5, &to5).is_empty());
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn rarest_marble_and_pull_news() {
        let mut w = fresh_wallet();
        assert_eq!(rarest(&w), None, "free picks are everyone's: not a flex");
        let rare = mint_collectible(&local_uid(1, 1), Some(Tier::Rare));
        let legend = mint_collectible(&local_uid(2, 2), Some(Tier::Legendary));
        w.owned.push(Owned { id: rare.id.clone(), tier: Tier::Rare, at: 1.0, tally: None });
        assert_eq!(rarest(&w).unwrap().2, Tier::Rare);
        w.named = Some(vec!["candy".into()]); // Rare too: the older collectible keeps it unless shinier
        w.owned.push(Owned { id: legend.id.clone(), tier: Tier::Legendary, at: 2.0, tally: None });
        let (id, _, tier) = rarest(&w).unwrap();
        assert_eq!((id.as_str(), tier), (legend.id.as_str(), Tier::Legendary));
        w.named = Some(vec!["blackhole".into()]);
        assert_eq!(rarest(&w).unwrap().1, "Black Hole");
        assert!(pull_news(Tier::Epic, "x", false).is_none());
        assert_eq!(pull_news(Tier::Mythic, "Nova", false).unwrap().text, "You unboxed a MYTHIC Nova!");
        assert!(pull_news(Tier::Common, "x", true).is_some(), "a Shiny is news at any tier");
        let before = fresh_wallet();
        assert_eq!(new_marbles(&before, &w).len(), 2);
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn card_and_tag() {
        let mut w = fresh_wallet();
        w.aura = Some(2500);
        w.named = Some(vec!["dragon".into()]);
        let c = Card::new("Vee", &stats(10, 5, 30, 2), &w, 4, 1, Some(41.2), true);
        assert_eq!(c.title_line(), "♛ Lv 3 · Rookie");
        assert_eq!(c.aura_line(), "2.5K aura · Main Character");
        assert_eq!(c.presence_line(Some(4)), "Level 3 · Tower floor 4");
        assert_eq!(c.presence_line(None), "Level 3 · Rookie");
        assert!((c.xp_fraction() - 220.0 / 300.0).abs() < 1e-6);
        let t = c.tag();
        let s = t.encode();
        assert_eq!(s, "t1|3|2500|dragon|1");
        assert_eq!(Tag::decode(&s), Some(t.clone()));
        assert_eq!((t.title(), t.rank()), ("Rookie", "Main Character"));
        assert_eq!(t.best_marble().unwrap(), ("Dragon's Eye".to_string(), Tier::Legendary));
        for bad in ["", "t2|3|0||0", "t1|0|0||0", "t1|3|x||0", "t1|3|0|a b|0", "t1|3|0||2", &"t1|3|0|".repeat(30)] {
            assert_eq!(Tag::decode(bad), None, "{bad:?}");
        }
        assert_eq!(Tag::decode("t1|7|0||0").unwrap().best, None);
    }
}
