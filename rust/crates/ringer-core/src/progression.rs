//! Daily quests, playtime gifts, Tower floor pay and level titles (port of the TS
//! `src/core/progression.ts`, itself from the Roblox `Social.luau`). Pure rules over plain
//! data that lives in the wallet save; days are UTC day numbers, randomness comes in as seeds.

use serde::{Deserialize, Serialize};

use crate::jsmath as m;
use crate::rng::Rng;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuestStat {
    Played,
    Wins,
    Captured,
    Fields,
    Lawn,
    Bags,
    Races,
}

/// A part of the game a quest needs; a quest whose part isn't in this build is never drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuestNeed {
    Lobby,
    Race,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuestDef {
    pub id: &'static str,
    pub text: &'static str,
    pub stat: QuestStat,
    pub goal: u32,
    pub reward: u32,
    pub needs: Option<QuestNeed>,
}

const fn quest(id: &'static str, text: &'static str, stat: QuestStat, goal: u32, reward: u32, needs: Option<QuestNeed>) -> QuestDef {
    QuestDef { id, text, stat, goal, reward, needs }
}

pub const QUESTS: [QuestDef; 10] = [
    quest("play3", "Play 3 games", QuestStat::Played, 3, 60, None),
    quest("win1", "Win a game", QuestStat::Wins, 1, 80, None),
    quest("win3", "Win 3 games", QuestStat::Wins, 3, 150, None),
    quest("cap10", "Knock out 10 marbles", QuestStat::Captured, 10, 70, None),
    quest("cap25", "Knock out 25 marbles", QuestStat::Captured, 25, 140, None),
    quest("fields2", "Play on 2 different fields", QuestStat::Fields, 2, 70, None),
    quest("lawn10", "Grab 10 coins on the park lawn", QuestStat::Lawn, 10, 40, Some(QuestNeed::Lobby)),
    quest("bag1", "Open a Marble Bag", QuestStat::Bags, 1, 50, None),
    quest("race1", "Finish a race on Marble Mountain", QuestStat::Races, 1, 60, Some(QuestNeed::Race)),
    quest("race3", "Finish 3 races on Marble Mountain", QuestStat::Races, 3, 120, Some(QuestNeed::Race)),
];

pub fn quest_def(id: &str) -> Option<&'static QuestDef> {
    QUESTS.iter().find(|q| q.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestEntry {
    pub id: String,
    pub progress: u32,
    pub claimed: bool,
}

/// Today's quests as saved: the day they are for, the three drawn, the fields played today.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestState {
    pub day: i64,
    pub list: Vec<QuestEntry>,
    pub fields: Vec<String>,
}

/// Today's three quests, the same for the same player on the same day: the first is always an
/// easy one (play 3 or win 1), the other two come from the rest.
pub fn draw_quests(day: i64, seed: i64, have: &[QuestNeed]) -> QuestState {
    // (Math.imul(day, 7919) + (seed % 100000)) >>> 0
    let s = (m::imul(m::to_int32(day as f64), 7919) as f64 + (seed % 100_000) as f64) as i64 as u32;
    let mut rng = Rng::new(s);
    let easy = if rng.next() < 0.5 { "play3" } else { "win1" };
    let mut pool: Vec<&QuestDef> = QUESTS.iter().filter(|q| q.id != easy && q.needs.is_none_or(|n| have.contains(&n))).collect();
    let mut list = vec![QuestEntry { id: easy.into(), progress: 0, claimed: false }];
    for _ in 0..2 {
        if pool.is_empty() {
            break;
        }
        let pick = pool.remove(rng.int(pool.len()));
        list.push(QuestEntry { id: pick.id.into(), progress: 0, claimed: false });
    }
    QuestState { day, list, fields: Vec::new() }
}

/// The saved quests if they are today's, else a fresh draw.
pub fn quests_for(saved: Option<&QuestState>, day: i64, seed: i64, have: &[QuestNeed]) -> QuestState {
    match saved {
        Some(q) if q.day == day => q.clone(),
        _ => draw_quests(day, seed, have),
    }
}

/// Count `amount` toward today's unclaimed quests that track `stat`; `key` names a field.
pub fn count_quest(q: &QuestState, stat: QuestStat, amount: u32, key: Option<&str>) -> QuestState {
    let mut out = q.clone();
    if stat == QuestStat::Fields {
        let Some(k) = key else { return out };
        if out.fields.iter().any(|f| f == k) {
            return out;
        }
        out.fields.push(k.into());
    }
    if amount == 0 {
        return out;
    }
    for e in &mut out.list {
        if let Some(d) = quest_def(&e.id) {
            if d.stat == stat && !e.claimed {
                e.progress = d.goal.min(e.progress + amount);
            }
        }
    }
    out
}

/// Claim a finished quest's coins (once). Ok: (quests, coins); Err: why not.
pub fn claim_quest(q: &QuestState, id: &str, day: i64) -> Result<(QuestState, u32), &'static str> {
    let d = quest_def(id);
    let e = q.list.iter().find(|x| x.id == id);
    let (Some(d), Some(e)) = (d, e) else { return Err("That quest isn't one of today's.") };
    if q.day != day {
        return Err("That quest isn't one of today's.");
    }
    if e.claimed {
        return Err("Already claimed.");
    }
    if e.progress < d.goal {
        return Err("Not finished yet.");
    }
    let mut out = q.clone();
    for x in &mut out.list {
        if x.id == id {
            x.claimed = true;
        }
    }
    Ok((out, d.reward))
}

/// Finish all of today's quests for a bonus on top (Roblox play-store).
pub const ALL_QUESTS_BONUS: u32 = 100;

/// Whether every quest in today's list has been claimed (and the list isn't empty): the moment
/// the caller pays ALL_QUESTS_BONUS, once, right after the last claim.
pub fn all_claimed(q: &QuestState) -> bool {
    !q.list.is_empty() && q.list.iter().all(|e| e.claimed)
}

/// How many of today's quests are finished and waiting to be claimed (the badge).
pub fn quests_ready(q: &QuestState) -> usize {
    q.list.iter().filter(|e| !e.claimed && quest_def(&e.id).is_some_and(|d| e.progress >= d.goal)).count()
}

// ---- Playtime gifts: six across the first hour of a session; the last is a free Marble Bag.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GiftReward {
    Coins(u32),
    Bag,
}

pub const GIFTS: [(u32, GiftReward); 6] = [(5, GiftReward::Coins(25)), (10, GiftReward::Coins(40)), (15, GiftReward::Coins(60)), (25, GiftReward::Coins(90)), (40, GiftReward::Coins(150)), (60, GiftReward::Bag)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GiftStatus {
    pub index: usize,
    pub minutes: u32,
    pub reward: GiftReward,
    /// Seconds until it opens (0 = ready or claimed).
    pub left: u32,
    pub claimed: bool,
}

/// Every gift's state; `played` = seconds of play this session, `opened` = indices claimed.
pub fn gift_status(played: f64, opened: &[usize]) -> Vec<GiftStatus> {
    GIFTS
        .iter()
        .enumerate()
        .map(|(index, &(minutes, reward))| GiftStatus { index, minutes, reward, left: (minutes as f64 * 60.0 - played).ceil().max(0.0) as u32, claimed: opened.contains(&index) })
        .collect()
}

/// The next gift to show on the button: the first unclaimed one.
pub fn next_gift(played: f64, opened: &[usize]) -> Option<GiftStatus> {
    gift_status(played, opened).into_iter().find(|g| !g.claimed)
}

pub fn claim_gift(played: f64, opened: &[usize], index: usize) -> Result<(GiftReward, Vec<usize>), &'static str> {
    let Some(&(minutes, reward)) = GIFTS.get(index) else { return Err("Which gift?") };
    if opened.contains(&index) {
        return Err("Already opened.");
    }
    if played < minutes as f64 * 60.0 {
        return Err("Not yet!");
    }
    let mut o = opened.to_vec();
    o.push(index);
    Ok((reward, o))
}

// ---- Tower floor pay

/// Coins for clearing each Tower floor the first time with a fighter (floor 8 is the Black Taw).
pub const TOWER_FLOOR_COINS: [u32; 8] = [60, 80, 100, 130, 160, 200, 260, 500];

/// Coins for beating floor `stage` (0-based) with a fighter whose best is `best` floors cleared.
pub fn tower_floor_pay(stage: usize, best: usize) -> u32 {
    if stage >= best { TOWER_FLOOR_COINS.get(stage).copied().unwrap_or(0) } else { 0 }
}

// ---- Titles

pub const TITLES: [(u32, &str); 6] = [(1, "Rookie"), (5, "Flicker"), (10, "Sharpshooter"), (20, "Marble Master"), (35, "Ring Legend"), (50, "Ringer King")];

pub fn title_for(level: u32) -> &'static str {
    let mut t = TITLES[0].1;
    for (at, name) in TITLES {
        if level >= at {
            t = name;
        }
    }
    t
}

/// The title a level up from `from` to `to` newly earns, if any.
pub fn new_title(from: u32, to: u32) -> Option<&'static str> {
    TITLES.iter().rev().find(|(at, _)| *at > from && *at <= to).map(|(_, n)| *n)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub level: u32,
    pub xp: u64,
    pub into: u64,
    pub need: u64,
}

/// The player's level from match stats alone: level L needs 100 x L more XP to reach L + 1.
pub fn player_level(played: u64, won: u64, captured: u64) -> Level {
    let xp = played * 20 + won * 40 + captured * 4;
    let mut level = 1u32;
    let mut left = xp;
    while left >= level as u64 * 100 {
        left -= level as u64 * 100;
        level += 1;
    }
    Level { level, xp, into: left, need: level as u64 * 100 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn quests_draw_like_the_ts_game() {
        // Draws from the TS drawQuests for the same (day, seed, parts).
        let cases: [(i64, i64, &[QuestNeed], &str); 5] = [
            (20000, 12345, &[QuestNeed::Race], "win1,race3,race1"),
            (20001, 99999999, &[], "win1,cap25,bag1"),
            (7, 0, &[QuestNeed::Lobby, QuestNeed::Race], "win1,cap25,race1"),
            (20437, 4242, &[QuestNeed::Race], "play3,cap25,bag1"),
            (-3, 17, &[], "play3,win3,cap25"),
        ];
        for (day, seed, have, want) in cases {
            let got: Vec<String> = draw_quests(day, seed, have).list.into_iter().map(|e| e.id).collect();
            assert_eq!(got.join(","), want, "day {day} seed {seed}");
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn titles_and_levels() {
        assert_eq!(title_for(1), "Rookie");
        assert_eq!(title_for(20), "Marble Master");
        assert_eq!(new_title(4, 12), Some("Sharpshooter"));
        assert_eq!(new_title(12, 13), None);
        let l = player_level(10, 5, 30);
        assert_eq!(l.xp, 10 * 20 + 5 * 40 + 30 * 4);
        assert_eq!((l.level, l.into, l.need), (3, 220, 300));
        assert_eq!(tower_floor_pay(2, 1), 100);
        assert_eq!(tower_floor_pay(0, 1), 0);
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn gifts_open_on_time() {
        assert!(claim_gift(299.0, &[], 0).is_err());
        let (r, o) = claim_gift(300.0, &[], 0).unwrap();
        assert_eq!((r, o), (GiftReward::Coins(25), vec![0]));
        assert_eq!(next_gift(300.0, &[0]).unwrap().left, 300);
    }
}
