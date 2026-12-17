//! Game events to Steam: achievement unlocks and progress, stats, leaderboard scores. The rules
//! are the TS `platformFeatures.ts` ones, plus FULL_SWEEP/QUEST_DONE (already there) and the
//! three Marble Mountain achievements from the Roblox play-store badges, and LEVEL_20/BAGS_25
//! (the Prism and Comet marbles' conditions, so their itemdefs can use `ach:` promo rules).
//!
//! The mapping functions are pure (they read ringer-core values and return [`Award`]s); an
//! [`AwardTracker`] drops repeats so progress toasts and leaderboard uploads happen only when a
//! number moved; [`apply`] sends what is left to a [`Platform`].

use std::collections::HashMap;

use ringer_core::economy::{Wallet, melt_value};
use ringer_core::flex;
use ringer_core::forge::{Collectible, Effect, Tier, Wear, collectible_from_id};
use ringer_core::progression::player_level;
use ringer_core::race::{MEDALS, RunResult};
use ringer_core::save::Progress;
use ringer_core::{Match, TARGET_COUNT};

use crate::boards::{RaceDetails, race_ms, score_i32};
use crate::catalog::{self as c, Board};
use crate::{Platform, RequestId};

#[derive(Clone, Debug, PartialEq)]
pub enum Award {
    Unlock(&'static str),
    /// Steam's progress toast for an achievement bound to a stat.
    Progress { achievement: &'static str, current: u32, max: u32 },
    Stat(&'static str, i32),
    StatF(&'static str, f32),
    Score { board: &'static Board, score: i32, details: Vec<i32> },
}

/// A finished match, for the local player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchEnd {
    pub won: bool,
    pub mine: u32,
    pub others: Vec<u32>,
    pub online: bool,
}

impl MatchEnd {
    /// From a finished `Match`, seen from `seat`.
    pub fn from_match(m: &Match, seat: usize, online: bool) -> Self {
        MatchEnd {
            won: m.winners.contains(&seat),
            mine: m.scores.get(seat).copied().unwrap_or(0),
            others: m.scores.iter().enumerate().filter(|(i, _)| *i != seat).map(|(_, s)| *s).collect(),
            online,
        }
    }
}

/// TS `matchEnded`.
pub fn match_ended(e: &MatchEnd) -> Vec<Award> {
    let mut out = Vec::new();
    if e.won {
        out.push(Award::Unlock(c::FIRST_WIN));
        if e.others.iter().all(|&s| s == 0) {
            out.push(Award::Unlock(c::CLEAN_SWEEP));
        }
        if e.online {
            out.push(Award::Unlock(c::ONLINE_WIN));
        }
    }
    if e.mine >= TARGET_COUNT as u32 {
        out.push(Award::Unlock(c::FULL_SWEEP));
    }
    out
}

/// A trade-up happened (TS `tradedUp`).
pub fn traded_up() -> Vec<Award> {
    vec![Award::Unlock(c::TRADE_UP)]
}

/// The progress save changed (TS `onProgress`): match stats, Tower, streak, wins/captures boards.
pub fn progress_changed(p: &Progress) -> Vec<Award> {
    let s = &p.stats;
    let best = s.best_streak.unwrap_or(0);
    let mut out = vec![
        Award::Stat(c::STAT_GAMES_PLAYED, score_i32(s.played)),
        Award::Stat(c::STAT_GAMES_WON, score_i32(s.won)),
        Award::Stat(c::STAT_MARBLES_CAPTURED, score_i32(s.captured)),
        Award::Stat(c::STAT_BEST_STREAK, score_i32(best)),
    ];
    if !p.cleared.is_empty() {
        out.push(Award::Unlock(c::TOWER_CLEARED));
    }
    if best >= 5 {
        out.push(Award::Unlock(c::STREAK_5));
    }
    let level = player_level(s.played, s.won, s.captured).level;
    out.push(Award::Stat(c::STAT_PLAYER_LEVEL, level as i32));
    if level >= 20 {
        out.push(Award::Unlock(c::LEVEL_20));
    }
    // Level 1 is everyone's start: no toast for it.
    out.extend(progress_toward(c::LEVEL_20, level as u64).filter(|_| level > 1));
    out.extend(progress_toward(c::STREAK_5, best));
    if s.won > 0 {
        out.push(Award::Score { board: &c::BOARD_WINS, score: score_i32(s.won), details: vec![score_i32(s.played), score_i32(s.won), score_i32(best)] });
    }
    if s.captured > 0 {
        out.push(Award::Score { board: &c::BOARD_CAPTURES, score: score_i32(s.captured), details: vec![score_i32(s.played), score_i32(s.captured)] });
    }
    out
}

/// The wallet changed (TS `onWallet`). `held` = marbles held outside the wallet (Steam items).
pub fn wallet_changed(w: &Wallet, held: &[Collectible]) -> Vec<Award> {
    let all: Vec<Collectible> = w.owned.iter().filter_map(|o| collectible_from_id(&o.id)).chain(held.iter().cloned()).collect();
    let n = all.len() as u64;
    let mut out = vec![
        Award::Stat(c::STAT_BAGS_OPENED, w.bags_opened as i32),
        Award::Stat(c::STAT_MARBLES_OWNED, score_i32(n)),
        Award::Stat(c::STAT_DAILY_STREAK, w.streak as i32),
    ];
    let any = |f: &dyn Fn(&Collectible) -> bool| all.iter().any(f);
    let unlocks = [
        (w.bags_opened > 0, c::FIRST_BAG),
        (any(&|m| m.tier == Tier::Legendary), c::LEGENDARY_PULL),
        (any(&|m| m.tier == Tier::Mythic), c::MYTHIC_PULL),
        (any(&|m| m.shiny), c::SHINY_PULL),
        (any(&|m| m.effect != Effect::None), c::PHENOMENON_PULL),
        (any(&|m| m.wear == Wear::Mint), c::MINT_PULL),
        (n >= 25, c::COLLECTOR_25),
        (w.bags_opened >= 25, c::BAGS_25),
        (w.streak >= 7, c::DAILY_7),
        (w.sets.as_ref().is_some_and(|s| !s.is_empty()), c::BOOK_SET),
        (w.quests.as_ref().is_some_and(|q| q.list.iter().any(|e| e.claimed)), c::QUEST_DONE),
    ];
    out.extend(unlocks.iter().filter(|(yes, _)| *yes).map(|(_, a)| Award::Unlock(a)));
    out.extend(progress_toward(c::COLLECTOR_25, n));
    out.extend(progress_toward(c::DAILY_7, w.streak as u64));
    out.extend(progress_toward(c::BAGS_25, w.bags_opened as u64));

    // Collection board: what everything held would melt for (TS `collectionScore`).
    let score: u64 = all.iter().map(|m| melt_value(m.tier, m.wear, m.shiny, m.effect)).sum();
    if score > 0 {
        let count = |f: &dyn Fn(&Collectible) -> bool| score_i32(all.iter().filter(|m| f(m)).count() as u64);
        let details = vec![score_i32(n), count(&|m| matches!(m.tier, Tier::Legendary | Tier::Mythic)), count(&|m| m.shiny), count(&|m| m.effect != Effect::None)];
        out.push(Award::Score { board: &c::BOARD_COLLECTION, score: score_i32(score), details });
    }
    let aura = w.aura.unwrap_or(0);
    out.push(Award::Stat(c::STAT_AURA, score_i32(aura)));
    if aura > 0 {
        let rank = flex::RANKS.iter().rposition(|(at, _)| aura >= *at).unwrap_or(0) as i32;
        out.push(Award::Score { board: &c::BOARD_AURA, score: score_i32(aura), details: vec![rank] });
    }
    out
}

/// A verified Marble Mountain finish. `finishes` = races finished so far (this one included);
/// `best` = the player's best time in seconds and most stars in one run, this one included.
pub fn race_finished(r: &RunResult, finishes: u32, best_time: f64, best_stars: u32) -> Vec<Award> {
    let mut out = vec![Award::Unlock(c::RACE_FINISH)];
    if r.medal.is_some_and(|m| m.name == MEDALS[0].name) {
        out.push(Award::Unlock(c::RACE_GOLD));
    }
    if r.star_total > 0 && r.stars >= r.star_total {
        out.push(Award::Unlock(c::RACE_STARS));
    }
    out.push(Award::Stat(c::STAT_RACES_FINISHED, score_i32(finishes as u64)));
    out.push(Award::Stat(c::STAT_RACE_BEST_STARS, score_i32(best_stars as u64)));
    out.push(Award::StatF(c::STAT_RACE_BEST_TIME, best_time as f32));
    out.extend(progress_toward(c::RACE_STARS, best_stars as u64));
    out.push(Award::Score { board: &c::BOARD_RACE, score: race_ms(r.finish_tick), details: RaceDetails::from_run(r).to_details() });
    out
}

/// Earned marbles the wallet holds (`ringer_core::premium::grant_named` put them there) that the
/// Steam inventory doesn't yet: the itemdefs to claim with `Platform::inventory_grant`.
pub fn items_to_claim(w: &Wallet, inventory: &[crate::InventoryItem]) -> Vec<i32> {
    c::EARNED_ITEMS
        .iter()
        .filter(|e| ringer_core::premium::holds(w, e.marble))
        .filter(|e| !inventory.iter().any(|i| i.def == e.def && !i.removed))
        .map(|e| e.def)
        .collect()
}

/// A progress toast for an achievement bound to a stat, while it is short of its goal.
fn progress_toward(achievement: &'static str, value: u64) -> Option<Award> {
    let p = c::achievement(achievement)?.progress?;
    (value > 0 && value < p.max as u64).then(|| Award::Progress { achievement, current: value as u32, max: p.max })
}

/// Drops awards that would repeat what was already sent this session (same stat value, same
/// progress, same board score), so callers can map every save change without spamming Steam.
#[derive(Default, Debug)]
pub struct AwardTracker {
    sent: HashMap<String, String>,
}

impl AwardTracker {
    pub fn filter(&mut self, awards: Vec<Award>) -> Vec<Award> {
        awards
            .into_iter()
            .filter(|a| {
                let (key, val) = match a {
                    Award::Unlock(n) => (format!("u:{n}"), String::new()),
                    Award::Progress { achievement, current, .. } => (format!("p:{achievement}"), current.to_string()),
                    Award::Stat(n, v) => (format!("s:{n}"), v.to_string()),
                    Award::StatF(n, v) => (format!("f:{n}"), v.to_bits().to_string()),
                    Award::Score { board, score, .. } => (format!("b:{}", board.api), score.to_string()),
                };
                self.sent.insert(key, val.clone()).as_deref() != Some(val.as_str())
            })
            .collect()
    }
}

/// Send awards. Unlocks and progress for achievements already held are skipped; stats are
/// stored once at the end (that upload shows Steam's unlock toasts). Returns the board requests.
pub fn apply(p: &dyn Platform, awards: &[Award]) -> Vec<RequestId> {
    let mut boards = Vec::new();
    let mut dirty = false;
    for a in awards {
        match a {
            Award::Unlock(n) => {
                if p.is_unlocked(n) != Some(true) {
                    dirty |= p.unlock(n);
                }
            }
            Award::Progress { achievement, current, max } => {
                if p.is_unlocked(achievement) != Some(true) {
                    p.achievement_progress(achievement, *current, *max);
                }
            }
            Award::Stat(n, v) => dirty |= p.set_stat(n, *v),
            Award::StatF(n, v) => dirty |= p.set_stat_f32(n, *v),
            Award::Score { board, score, details } => boards.push(p.submit_score(board.api, board.spec, *score, board.keep_best, details)),
        }
    }
    if dirty {
        p.store_stats();
    }
    boards
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NullPlatform, PlatformEvent};
    use ringer_core::economy::{Owned, fresh_wallet};
    use ringer_core::forge::{collectible_id, mint_collectible};
    use ringer_core::progression::{QuestEntry, QuestState};

    fn unlocks(a: &[Award]) -> Vec<&'static str> {
        a.iter().filter_map(|x| if let Award::Unlock(n) = x { Some(*n) } else { None }).collect()
    }

    #[test]
    fn match_end_rules_match_the_ts() {
        let won = |mine, others: Vec<u32>, online| unlocks(&match_ended(&MatchEnd { won: true, mine, others, online }));
        assert_eq!(won(7, vec![6], false), [c::FIRST_WIN]);
        assert_eq!(won(7, vec![0], true), [c::FIRST_WIN, c::CLEAN_SWEEP, c::ONLINE_WIN]);
        assert_eq!(won(13, vec![0, 0], false), [c::FIRST_WIN, c::CLEAN_SWEEP, c::FULL_SWEEP]);
        assert!(unlocks(&match_ended(&MatchEnd { won: false, mine: 3, others: vec![10], online: true })).is_empty());
    }

    #[test]
    fn progress_and_streaks() {
        let mut p = Progress::default();
        p.stats.played = 9;
        p.stats.won = 4;
        p.stats.captured = 40;
        p.stats.best_streak = Some(3);
        let a = progress_changed(&p);
        assert!(unlocks(&a).is_empty());
        assert!(a.contains(&Award::Progress { achievement: c::STREAK_5, current: 3, max: 5 }));
        assert!(a.contains(&Award::Stat(c::STAT_GAMES_WON, 4)));
        assert!(a.iter().any(|x| matches!(x, Award::Score { board, score: 4, .. } if board.api == "ringer_wins")));
        p.cleared.push("ember".into());
        p.stats.best_streak = Some(5);
        let a = progress_changed(&p);
        assert_eq!(unlocks(&a), [c::TOWER_CLEARED, c::STREAK_5]);
        // At the goal there is no progress toast: Steam unlocks it.
        assert!(!a.iter().any(|x| matches!(x, Award::Progress { achievement: c::STREAK_5, .. })));
        assert!(a.contains(&Award::Stat(c::STAT_PLAYER_LEVEL, 3)));
        assert!(a.contains(&Award::Progress { achievement: c::LEVEL_20, current: 3, max: 20 }));
    }

    #[test]
    fn wallet_unlocks_and_collection_score() {
        let mut w = fresh_wallet();
        assert!(unlocks(&wallet_changed(&w, &[])).is_empty());
        let m = mint_collectible("L0123456789abcdef", Some(Tier::Mythic));
        w.owned.push(Owned { id: collectible_id(Tier::Mythic, &m.uid), tier: Tier::Mythic, at: 0.0, tally: None });
        w.bags_opened = 1;
        w.streak = 7;
        w.sets = Some(vec!["tiers".into()]);
        w.quests = Some(QuestState { day: 1, list: vec![QuestEntry { id: "win1".into(), progress: 1, claimed: true }], fields: vec![] });
        let a = wallet_changed(&w, &[]);
        let u = unlocks(&a);
        for want in [c::FIRST_BAG, c::MYTHIC_PULL, c::DAILY_7, c::BOOK_SET, c::QUEST_DONE] {
            assert!(u.contains(&want), "{want} missing from {u:?}");
        }
        assert!(!u.contains(&c::LEGENDARY_PULL) && !u.contains(&c::COLLECTOR_25));
        assert!(a.contains(&Award::Progress { achievement: c::COLLECTOR_25, current: 1, max: 25 }));
        let want = melt_value(m.tier, m.wear, m.shiny, m.effect) as i32;
        assert!(a.iter().any(|x| matches!(x, Award::Score { board, score, details } if board.api == "ringer_collection" && *score == want && details[0] == 1 && details[1] == 1)));
    }

    #[test]
    fn race_finish_and_the_star_count_in_the_catalog() {
        let stars = ringer_core::race::Course::get().stars.len() as u32;
        assert_eq!(c::achievement(c::RACE_STARS).unwrap().progress.unwrap().max, stars);
        assert!(c::achievement(c::RACE_STARS).unwrap().desc.contains(&format!("all {stars} stars")));
        let gold = RunResult { time: 38.0, finish_tick: 2280, medal: ringer_core::race::medal_for(38.0), coins: 0, reduced: false, respawns: 0, stars, star_total: stars };
        let a = race_finished(&gold, 3, 38.0, stars);
        assert_eq!(unlocks(&a), [c::RACE_FINISH, c::RACE_GOLD, c::RACE_STARS]);
        assert!(a.iter().any(|x| matches!(x, Award::Score { board, score: 38_000, .. } if board.api == c::BOARD_RACE.api)));
        let slow = RunResult { time: 60.0, finish_tick: 3600, medal: None, stars: 5, ..gold };
        let a = race_finished(&slow, 4, 38.0, stars);
        assert_eq!(unlocks(&a), [c::RACE_FINISH]);
        assert_eq!(gold.medal.map(|m| m.name), Some(MEDALS[0].name));
    }

    #[test]
    fn every_achievement_is_reachable_from_some_event() {
        let mut got = std::collections::BTreeSet::new();
        got.extend(unlocks(&match_ended(&MatchEnd { won: true, mine: 13, others: vec![0], online: true })));
        got.extend(unlocks(&traded_up()));
        let mut p = Progress::default();
        p.cleared.push("ember".into());
        p.stats.best_streak = Some(9);
        p.stats.played = 1000; // 20 000 XP: level 20
        got.extend(unlocks(&progress_changed(&p)));
        let mut w = fresh_wallet();
        w.bags_opened = 30;
        w.streak = 7;
        w.sets = Some(vec!["shiny".into()]);
        w.quests = Some(QuestState { day: 1, list: vec![QuestEntry { id: "win1".into(), progress: 1, claimed: true }], fields: vec![] });
        // Mint enough marbles that every tier, a Shiny, a Mint and a phenomenon turn up.
        let mut held = Vec::new();
        for i in 0..4000u32 {
            let tier = ringer_core::forge::TIERS[(i % 5) as usize];
            held.push(mint_collectible(&format!("L{i:016x}"), Some(tier)));
        }
        got.extend(unlocks(&wallet_changed(&w, &held)));
        let stars = ringer_core::race::Course::get().stars.len() as u32;
        let run = RunResult { time: 38.0, finish_tick: 2280, medal: ringer_core::race::medal_for(38.0), coins: 0, reduced: false, respawns: 0, stars, star_total: stars };
        got.extend(unlocks(&race_finished(&run, 1, 38.0, stars)));
        let all: std::collections::BTreeSet<_> = c::ACHIEVEMENTS.iter().map(|a| a.api).collect();
        assert_eq!(got, all);
    }

    #[test]
    fn earned_marbles_become_item_claims() {
        let w = ringer_core::premium::grant_named(&fresh_wallet(), "gold").unwrap();
        let w = ringer_core::premium::grant_named(&w, "comet").unwrap();
        assert_eq!(items_to_claim(&w, &[]), [2001, 2004]);
        let held = crate::InventoryItem { item_id: 9, def: 2001, quantity: 1, removed: false, dynamic_props: String::new() };
        assert_eq!(items_to_claim(&w, &[held]), [2004]);
        assert!(items_to_claim(&fresh_wallet(), &[]).is_empty());
    }

    #[test]
    fn tracker_drops_repeats() {
        let mut t = AwardTracker::default();
        let a = vec![Award::Stat("x", 1), Award::Unlock("A")];
        assert_eq!(t.filter(a.clone()).len(), 2);
        assert!(t.filter(a).is_empty());
        assert_eq!(t.filter(vec![Award::Stat("x", 2)]).len(), 1);
    }

    #[test]
    fn apply_on_the_null_platform() {
        let p = NullPlatform::default();
        let reqs = apply(&p, &match_ended(&MatchEnd { won: true, mine: 13, others: vec![0], online: false }));
        assert!(reqs.is_empty());
        assert_eq!(p.is_unlocked(c::FULL_SWEEP), Some(true));
        assert_eq!(p.is_unlocked(c::ONLINE_WIN), Some(false));
        let mut prog = Progress::default();
        prog.stats.won = 2;
        prog.stats.played = 2;
        let reqs = apply(&p, &progress_changed(&prog));
        assert_eq!(p.stat(c::STAT_GAMES_WON), Some(2));
        let ev = p.poll();
        assert_eq!(reqs.len(), 1);
        assert!(ev.iter().any(|e| matches!(e, PlatformEvent::BoardSubmitted { request, result: Ok(r) } if *request == reqs[0] && r.score == 2 && r.rank == 1)));
    }
}
