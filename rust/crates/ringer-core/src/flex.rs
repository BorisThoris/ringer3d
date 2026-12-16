//! Showing off and coming back (port of the Roblox play-store branch's `Aura.luau`, `Flex.luau`
//! and the `Config` daily/event rules): aura points and ranks, the auras a player wears (level
//! auras free, shop auras for coins), the friend boost, the daily wheel, the welcome-back gift
//! and weekend double coins. Pure rules; the wallet holds the state.
//!
//! Not carried over: promo codes, weekly race prizes and the favourite prompt (they need
//! Roblox's server or platform).

use crate::economy::Wallet;
use crate::rng::{Rng, hash_string};

// ---- Aura points: the status score ----

#[derive(Clone, Debug, PartialEq)]
pub struct Gain {
    pub amount: i64,
    pub reason: &'static str,
}

fn gain(amount: i64, reason: &'static str) -> Gain {
    Gain { amount, reason }
}

pub const RANKS: [(u64, &str); 5] = [(0, "NPC"), (500, "Side Character"), (2000, "Main Character"), (8000, "Aura Farmer"), (25000, "Infinite Aura")];
/// The least aura that can make you the table's Main Character.
pub const MAIN_MIN: u64 = 500;

pub fn rank(points: u64) -> &'static str {
    RANKS.iter().rev().find(|(at, _)| points >= *at).map(|(_, n)| *n).unwrap_or(RANKS[0].1)
}

/// One shot's aura: knockouts farm it, a shooter lost for nothing costs it.
pub fn for_shot(took: u32, shooter_out: bool) -> Option<Gain> {
    match took {
        t if t >= 4 => Some(gain(400 + (t as i64 - 4) * 100, if t >= 5 { "UNREAL KNOCKOUT" } else { "QUAD KNOCKOUT" })),
        3 => Some(gain(250, "TRIPLE KNOCKOUT")),
        2 => Some(gain(100, "DOUBLE KNOCKOUT")),
        0 if shooter_out => Some(gain(-50, "Shooter flew out")),
        _ => None,
    }
}

/// A finished game's aura for one seat. `behind_by` = the most it ever trailed by.
pub fn for_game(won: bool, mine: u32, theirs: u32, behind_by: u32, vs_player: bool) -> Vec<Gain> {
    let mut out = Vec::new();
    if won {
        if theirs == 0 {
            out.push(gain(300, "FLAWLESS"));
        }
        if behind_by >= 3 {
            out.push(gain(300, "COMEBACK"));
        }
        if vs_player {
            out.push(gain(150, "Beat a real player"));
        }
        out.push(gain(50, "Win"));
    } else if mine == 0 {
        out.push(gain(-100, "Got cooked"));
    }
    out
}

/// A race finish's aura.
pub fn for_race(gold: bool, new_best: bool, beat_rival: bool) -> Vec<Gain> {
    let mut out = Vec::new();
    if gold {
        out.push(gain(150, "GOLD RUN"));
    }
    if beat_rival {
        out.push(gain(200, "BEAT YOUR RIVAL"));
    }
    if new_best {
        out.push(gain(75, "New best"));
    }
    out
}

/// A total after gains: never below zero.
pub fn apply(total: u64, gains: &[Gain]) -> u64 {
    gains.iter().fold(total as i64, |t, g| (t + g.amount).max(0)) as u64
}

/// The table's Main Character: the most aura, at least MAIN_MIN (first one wins ties).
pub fn main_of(entries: &[(u64, u64)]) -> Option<u64> {
    let mut best = MAIN_MIN as i64 - 1;
    let mut id = None;
    for &(who, aura) in entries {
        if aura as i64 > best {
            best = aura as i64;
            id = Some(who);
        }
    }
    id
}

// ---- Auras worn round your marble ----

/// Free once the level is reached.
pub const LEVEL_AURAS: [(u32, &str); 5] = [(5, "Spark"), (10, "Glow"), (20, "Stars"), (35, "Blaze"), (50, "Prism")];
/// For coins: a coin sink that shows.
pub const SHOP_AURAS: [(&str, u64); 5] = [("Frost", 2500), ("Toxic", 6000), ("Galaxy", 15000), ("Inferno", 40000), ("Celestial", 100000)];

pub fn aura_for_level(level: u32) -> Option<&'static str> {
    LEVEL_AURAS.iter().rev().find(|(at, _)| level >= *at).map(|(_, n)| *n)
}

pub fn can_wear(w: &Wallet, level: u32, name: &str) -> bool {
    if SHOP_AURAS.iter().any(|(n, _)| *n == name) {
        return w.auras.as_ref().is_some_and(|a| a.iter().any(|x| x == name));
    }
    LEVEL_AURAS.iter().any(|(at, n)| *n == name && level >= *at)
}

/// What a player wears: their pick if they can, nothing for "none", else their level's aura.
pub fn wearing(w: &Wallet, level: u32) -> Option<String> {
    match w.aura_pick.as_deref() {
        Some("none") => None,
        Some(p) if can_wear(w, level, p) => Some(p.into()),
        _ => aura_for_level(level).map(String::from),
    }
}

pub fn buy_aura(w: &Wallet, name: &str) -> Result<Wallet, String> {
    let Some(&(_, price)) = SHOP_AURAS.iter().find(|(n, _)| *n == name) else { return Err("That aura isn't for sale.".into()) };
    if w.auras.as_ref().is_some_and(|a| a.iter().any(|x| x == name)) {
        return Err("You already own it.".into());
    }
    if w.coins < price {
        return Err(format!("You need {} more coins.", price - w.coins));
    }
    let mut out = w.clone();
    out.coins -= price;
    out.auras.get_or_insert_with(Vec::new).push(name.into());
    out.aura_pick = Some(name.into());
    Ok(out)
}

pub fn pick_aura(w: &Wallet, level: u32, name: &str) -> Result<Wallet, &'static str> {
    if name != "none" && !can_wear(w, level, name) {
        return Err("You haven't unlocked that aura yet.");
    }
    let mut out = w.clone();
    out.aura_pick = Some(name.into());
    Ok(out)
}

// ---- Coin multipliers ----

pub const FRIEND_BONUS: f64 = 0.1;
pub const FRIEND_MAX: u32 = 3;

/// +10% coins for each Steam friend at the table, up to +30%.
pub fn friend_boost(friends: u32) -> f64 {
    1.0 + friends.min(FRIEND_MAX) as f64 * FRIEND_BONUS
}

/// The weekend event: double coins all Saturday and Sunday (UTC). `t` = seconds since the epoch.
pub fn event(t: i64) -> Option<(&'static str, f64)> {
    let day = (t.div_euclid(86_400) + 4).rem_euclid(7); // 1 Jan 1970 was a Thursday: 0 is Sunday
    if day == 0 || day == 6 { Some(("WEEKEND DOUBLE COINS", 2.0)) } else { None }
}

/// Everything that multiplies earned coins right now (friends, the weekend, a wheel boost).
pub fn coin_multiplier(w: &Wallet, friends: u32, now: i64) -> f64 {
    let mut m = friend_boost(friends);
    if let Some((_, x)) = event(now) {
        m *= x;
    }
    if w.boost_until.unwrap_or(0) > now {
        m *= 2.0;
    }
    m
}

// ---- Welcome back ----

pub const COMEBACK_DAYS: i64 = 3;
pub const COMEBACK_COINS: u64 = 300;

/// Extra coins on top of today's daily for a player back after three or more days away.
pub fn comeback_bonus(last_daily: i64, today: i64) -> u64 {
    if last_daily > 0 && today - last_daily >= COMEBACK_DAYS { COMEBACK_COINS } else { 0 }
}

// ---- The daily wheel ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prize {
    Coins(u64),
    /// Double coins for this many seconds.
    Double(i64),
    /// A free Marble Bag.
    Bag,
}

/// The wheel, in order round it: (weight, prize).
pub const WHEEL: [(u32, Prize); 8] = [(30, Prize::Coins(25)), (22, Prize::Coins(50)), (8, Prize::Double(900)), (18, Prize::Coins(100)), (5, Prize::Bag), (10, Prize::Coins(250)), (4, Prize::Coins(500)), (3, Prize::Coins(1000))];

pub fn can_spin(w: &Wallet, today: i64) -> bool {
    w.last_spin.is_none_or(|d| d < today)
}

/// Spin today's wheel: the slot is drawn from the day and the player's own number, so a respin
/// can't change it. Returns the wallet (spin recorded, coins or boost applied) and the slot index;
/// a Bag prize is opened by the caller (economy::free_bag).
pub fn spin(w: &Wallet, today: i64, now: i64) -> Result<(Wallet, usize), &'static str> {
    if !can_spin(w, today) {
        return Err("One spin a day: come back tomorrow!");
    }
    let total: u32 = WHEEL.iter().map(|(wt, _)| wt).sum();
    let mut rng = Rng::new(hash_string(&format!("spin:{today}:{}", w.quest_seed.unwrap_or(0))));
    let mut roll = rng.next() * total as f64;
    let mut slot = WHEEL.len() - 1;
    for (i, (wt, _)) in WHEEL.iter().enumerate() {
        if roll < *wt as f64 {
            slot = i;
            break;
        }
        roll -= *wt as f64;
    }
    let mut out = w.clone();
    out.last_spin = Some(today);
    match WHEEL[slot].1 {
        Prize::Coins(c) => out.coins += c,
        Prize::Double(secs) => out.boost_until = Some(out.boost_until.unwrap_or(0).max(now) + secs),
        Prize::Bag => {}
    }
    Ok((out, slot))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::fresh_wallet;

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn aura_points_like_roblox() {
        assert_eq!(for_shot(3, false), Some(gain(250, "TRIPLE KNOCKOUT")));
        assert_eq!(for_shot(6, false).unwrap().amount, 600);
        assert_eq!(for_shot(0, true).unwrap().amount, -50);
        assert_eq!(for_shot(1, true), None);
        let g = for_game(true, 13, 0, 4, true);
        assert_eq!(g.iter().map(|x| x.amount).sum::<i64>(), 800);
        assert_eq!(for_game(false, 0, 5, 0, false)[0].amount, -100);
        assert_eq!(apply(30, &[gain(-50, "x"), gain(100, "y")]), 100);
        assert_eq!((rank(0), rank(499), rank(2000), rank(30000)), ("NPC", "NPC", "Main Character", "Infinite Aura"));
        assert_eq!(main_of(&[(1, 400), (2, 900), (3, 900)]), Some(2));
        assert_eq!(main_of(&[(1, 499)]), None);
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn auras_boosts_and_the_wheel() {
        let mut w = fresh_wallet();
        assert_eq!(wearing(&w, 4), None);
        assert_eq!(wearing(&w, 22).as_deref(), Some("Stars"));
        assert!(buy_aura(&w, "Frost").is_err());
        w.coins = 3000;
        let w = buy_aura(&w, "Frost").unwrap();
        assert_eq!((w.coins, wearing(&w, 1).as_deref()), (500, Some("Frost")));
        let w = pick_aura(&w, 1, "none").unwrap();
        assert_eq!(wearing(&w, 50), None);
        assert!(pick_aura(&w, 1, "Prism").is_err());
        assert!((friend_boost(5) - 1.3).abs() < 1e-12);
        // Day 0 (1 Jan 1970) was a Thursday, so day 20442 is a Saturday, 20443 a Sunday, 20440 a Thursday.
        assert!(event(20_442 * 86_400 + 3600).is_some());
        assert!(event(20_443 * 86_400 + 86_399).is_some());
        assert!(event(20_440 * 86_400).is_none());
        assert!(event(20_444 * 86_400).is_none());
        assert_eq!(comeback_bonus(100, 103), 300);
        assert_eq!(comeback_bonus(100, 102), 0);
        let (w2, slot) = spin(&w, 500, 500 * 86_400).unwrap();
        assert!(slot < WHEEL.len());
        assert!(spin(&w2, 500, 500 * 86_400).is_err());
        assert_eq!(spin(&w, 500, 0).unwrap().1, slot, "same day, same player: same slot");
        // Every slot is reachable.
        let mut seen = [false; 8];
        for d in 0..2000 {
            seen[spin(&w, d, 0).unwrap().1] = true;
        }
        assert!(seen.iter().all(|s| *s));
    }
}
