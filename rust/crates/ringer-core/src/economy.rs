//! The collectible economy (port of the TS `src/core/economy.ts`): coins earned by playing, Marble
//! Bags that mint a new generated marble, melting back into coins, trade-ups, the Marble Book and
//! a daily reward. Pure functions over a `Wallet` kept in the TS JSON shape
//! (`ringer3d.wallet.v1`), so saves carry over. Randomness comes in as uids from the caller.
//!
//! Fairness kept here on purpose: marbles are cosmetic only, bags are opened with coins earned in
//! play and show their odds, and every match pays coins.

use serde::{Deserialize, Serialize};

use crate::forge::{Collectible, Effect, RARITY, TRADE_UP_COUNT, Tier, Wear, book_progress, collectible_from_id, mint_collectible, next_tier};
use crate::jsmath as m;
use crate::progression::QuestState;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Owned {
    pub id: String,
    pub tier: Tier,
    pub at: f64,
    /// Captures made with this marble.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tally: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Wallet {
    pub coins: u64,
    /// Collectible marbles owned, oldest first.
    pub owned: Vec<Owned>,
    /// Day number (UTC) of the last daily claim, and the streak so far.
    pub last_daily: i64,
    pub streak: u32,
    /// Store receipts already credited (kept for saves from the TS builds).
    pub receipts: Vec<String>,
    pub bags_opened: u32,
    /// Marble Book sets already paid out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sets: Option<Vec<String>>,
    /// Today's quests and this player's own quest-draw number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quests: Option<QuestState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quest_seed: Option<i64>,
    /// Premium Collection marbles bought and named marbles earned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub named: Option<Vec<String>>,
    /// Aura points, the status score (flex.rs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aura: Option<u64>,
    /// Shop auras bought, and the aura worn ("none" for none; absent = the level's own).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auras: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aura_pick: Option<String>,
    /// Day of the last daily wheel spin, and double coins until this time (seconds since the epoch).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_spin: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boost_until: Option<i64>,
}

pub const START_COINS: u64 = 150;
pub const BAG_PRICE: u64 = 300;
pub const REWARD_WIN: u64 = 60;
pub const REWARD_LOSS: u64 = 20;
pub const REWARD_PER_CAPTURE: u64 = 5;
/// Daily reward by streak day (the last repeats).
pub const DAILY: [u64; 7] = [50, 75, 100, 150, 200, 250, 400];
pub const MAX_COLLECTION: usize = 500;

/// What melting pays, by tier.
pub fn melt_price(t: Tier) -> u64 {
    match t {
        Tier::Common => 40,
        Tier::Rare => 120,
        Tier::Epic => 300,
        Tier::Legendary => 800,
        Tier::Mythic => 2500,
    }
}

impl Default for Wallet {
    fn default() -> Self {
        fresh_wallet()
    }
}

pub fn fresh_wallet() -> Wallet {
    Wallet { coins: START_COINS, owned: Vec::new(), last_daily: -1, streak: 0, receipts: Vec::new(), bags_opened: 0, sets: None, quests: None, quest_seed: None, named: None, aura: None, auras: None, aura_pick: None, last_spin: None, boost_until: None }
}

/// The bag's odds in percent, for the label on the bag.
pub fn bag_odds() -> Vec<(Tier, f64)> {
    RARITY.iter().map(|r| (r.tier, r.odds)).collect()
}

pub fn match_reward(won: bool, captured: u64) -> u64 {
    (if won { REWARD_WIN } else { REWARD_LOSS }) + captured * REWARD_PER_CAPTURE
}

pub fn earn(w: &Wallet, coins: f64) -> Wallet {
    Wallet { coins: w.coins + m::floor(coins).max(0.0) as u64, ..w.clone() }
}

/// Open a Marble Bag: spend the price and mint the collectible for `uid` (a fresh random id).
pub fn open_bag(w: &Wallet, uid: &str, now: f64) -> Result<(Wallet, Collectible), &'static str> {
    if w.coins < BAG_PRICE {
        return Err("Not enough coins.");
    }
    mint_into(w, uid, now, BAG_PRICE)
}

/// A bag that costs nothing (the hour's playtime gift).
pub fn free_bag(w: &Wallet, uid: &str, now: f64) -> Result<(Wallet, Collectible), &'static str> {
    mint_into(w, uid, now, 0)
}

fn mint_into(w: &Wallet, uid: &str, now: f64, price: u64) -> Result<(Wallet, Collectible), &'static str> {
    if w.owned.len() >= MAX_COLLECTION {
        return Err("Your collection is full: melt a few marbles first.");
    }
    let marble = mint_collectible(uid, None);
    if w.owned.iter().any(|o| o.id == marble.id) {
        return Err("Try again.");
    }
    let mut out = w.clone();
    out.coins -= price;
    out.owned.push(Owned { id: marble.id.clone(), tier: marble.tier, at: now, tally: None });
    out.bags_opened += 1;
    Ok((out, marble))
}

/// What melting pays: the tier's price, doubled for Mint glass, five times for a Shiny.
pub fn melt_value(tier: Tier, wear: Wear, shiny: bool, effect: Effect) -> u64 {
    let wf = match wear {
        Wear::Mint => 2.0,
        Wear::Polished => 1.25,
        _ => 1.0,
    };
    let fx = if effect != Effect::None { 4.0 } else { 1.0 };
    m::round(melt_price(tier) as f64 * wf * if shiny { 5.0 } else { 1.0 } * fx) as u64
}

/// Melt an owned marble back into coins.
pub fn melt(w: &Wallet, id: &str) -> Result<(Wallet, u64), &'static str> {
    let Some(o) = w.owned.iter().find(|o| o.id == id) else { return Err("You don't own that marble.") };
    let coins = match collectible_from_id(id) {
        Some(c) => melt_value(c.tier, c.wear, c.shiny, c.effect),
        None => melt_price(o.tier),
    };
    let mut out = w.clone();
    out.coins += coins;
    out.owned.retain(|o| o.id != id);
    Ok((out, coins))
}

/// Trade up: five marbles of one tier become one brand-new marble of the next tier.
pub fn trade_up(w: &Wallet, ids: &[&str], uid: &str, now: f64) -> Result<(Wallet, Collectible), String> {
    let mut uniq: Vec<&str> = Vec::new();
    for id in ids {
        if !uniq.contains(id) {
            uniq.push(id);
        }
    }
    let picked: Vec<Option<&Owned>> = uniq.iter().map(|id| w.owned.iter().find(|o| o.id == *id)).collect();
    if picked.len() != TRADE_UP_COUNT || picked.iter().any(|o| o.is_none()) {
        return Err(format!("Pick {TRADE_UP_COUNT} of your marbles."));
    }
    let tier = picked[0].unwrap().tier;
    if picked.iter().any(|o| o.unwrap().tier != tier) {
        return Err("They all need to be the same rarity.".into());
    }
    let Some(up) = next_tier(tier) else { return Err("Mythic is the top: nothing to trade up to.".into()) };
    let marble = mint_collectible(uid, Some(up));
    let mut out = w.clone();
    out.owned.retain(|o| !ids.contains(&o.id.as_str()));
    out.owned.push(Owned { id: marble.id.clone(), tier: up, at: now, tally: None });
    Ok((out, marble))
}

/// Add captures to a marble's tally (the marble you played a match with).
pub fn add_tally(w: &Wallet, id: &str, captures: u64) -> Wallet {
    let mut out = w.clone();
    if captures == 0 {
        return out;
    }
    if let Some(o) = out.owned.iter_mut().find(|o| o.id == id) {
        o.tally = Some(o.tally.unwrap_or(0) + captures);
    }
    out
}

/// Pay out a completed Marble Book set, once. `extra` = collectibles held elsewhere (Steam).
pub fn claim_set(w: &Wallet, set_id: &str, extra: &[Collectible]) -> Result<(Wallet, u64), String> {
    if w.sets.as_ref().is_some_and(|s| s.iter().any(|x| x == set_id)) {
        return Err("Already claimed.".into());
    }
    let mut owned: Vec<Collectible> = w.owned.iter().filter_map(|o| collectible_from_id(&o.id)).collect();
    owned.extend_from_slice(extra);
    let Some(p) = book_progress(&owned).into_iter().find(|x| x.set.id == set_id) else { return Err("No such set.".into()) };
    if !p.done {
        return Err(format!("{} of {}: not complete yet.", p.got.len(), p.set.needs.len()));
    }
    let reward = p.set.reward as u64;
    let mut out = w.clone();
    out.coins += reward;
    out.sets.get_or_insert_with(Vec::new).push(set_id.into());
    Ok((out, reward))
}

/// Claim today's reward (`day` = days since the epoch, UTC). Streaks break after a missed day.
pub fn claim_daily(w: &Wallet, day: i64) -> Result<(Wallet, u64, u32), &'static str> {
    if w.last_daily >= day {
        return Err("Come back tomorrow!");
    }
    let streak = if w.last_daily == day - 1 { w.streak + 1 } else { 1 };
    let coins = DAILY[(streak as usize).min(DAILY.len()) - 1];
    let mut out = w.clone();
    out.coins += coins;
    out.last_daily = day;
    out.streak = streak;
    Ok((out, coins, streak))
}

/// What the next daily claim would be: (day in the streak, coins, ready now).
pub fn next_daily(w: &Wallet, day: i64) -> (u32, u64, bool) {
    let ready = w.last_daily < day;
    let streak = if !ready {
        w.streak
    } else if w.last_daily == day - 1 {
        w.streak + 1
    } else {
        1
    };
    (streak, DAILY[(streak.max(1) as usize).min(DAILY.len()) - 1], ready)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn bag_melt_daily_and_saves() {
        let w = fresh_wallet();
        assert!(open_bag(&w, "Labc", 1.0).is_err());
        let w = earn(&w, 200.7);
        let (w, c) = open_bag(&w, "L00000001deadbeef", 2.0).unwrap();
        assert_eq!((w.coins, w.owned.len(), w.bags_opened), (50, 1, 1));
        let (w2, coins) = melt(&w, &c.id).unwrap();
        assert_eq!(coins, melt_value(c.tier, c.wear, c.shiny, c.effect));
        assert_eq!(w2.coins, 50 + coins);
        let (w3, d1, s1) = claim_daily(&w2, 100).unwrap();
        assert_eq!((d1, s1), (50, 1));
        assert!(claim_daily(&w3, 100).is_err());
        let (_, d2, s2) = claim_daily(&w3, 101).unwrap();
        assert_eq!((d2, s2), (75, 2));
        assert_eq!(match_reward(true, 4), 80);
        // TS save shape round trip.
        let json = serde_json::to_string(&w3).unwrap();
        assert!(json.contains("\"lastDaily\":100") && json.contains("\"bagsOpened\":1") && !json.contains("named"));
        let back: Wallet = serde_json::from_str(&json).unwrap();
        assert_eq!(back, w3);
        let ts: Wallet = crate::save::load(Some(r#"{"coins":999,"owned":[],"lastDaily":5,"streak":2,"receipts":["r1"],"bagsOpened":3,"named":["gold"]}"#));
        assert_eq!((ts.coins, ts.streak, ts.named.as_deref()), (999, 2, Some(&["gold".to_string()][..])));
    }
}
