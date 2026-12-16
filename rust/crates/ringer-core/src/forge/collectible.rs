//! Collectible marbles (packages/marble-forge/src/collectible.ts): every one is a unique
//! instance. Its look, wear float, pattern number and Shiny roll all follow from its instance
//! id (uid) alone. On Steam the uid is "s" + the inventory item id; marbles from coin-bought
//! bags have a local uid ("L" + 16 hex digits).
//!
//! A marble's id is "c" + tier letter + "-" + uid, e.g. "cR-s1234567890". Older saves hold
//! "g" + seed ids; those still read, as seeded collectibles.

use serde::{Deserialize, Serialize};

use crate::jsmath;
use crate::rng::{Rng, hash_string};

use super::generate::{EFFECT_IDS, Effect, Finish, GeneratedMarble, Pattern, RARITY, Tier, effect_info, generate_marble, seed_from_js};

pub const TIERS: [Tier; 5] = [Tier::Common, Tier::Rare, Tier::Epic, Tier::Legendary, Tier::Mythic];

fn letter(t: Tier) -> char {
    match t {
        Tier::Common => 'C',
        Tier::Rare => 'R',
        Tier::Epic => 'E',
        Tier::Legendary => 'L',
        Tier::Mythic => 'M',
    }
}

fn by_letter(c: char) -> Option<Tier> {
    TIERS.iter().copied().find(|&t| letter(t) == c)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Wear {
    Mint,
    Polished,
    Played,
    Scuffed,
    Chipped,
}

impl Wear {
    pub fn as_str(self) -> &'static str {
        match self {
            Wear::Mint => "Mint",
            Wear::Polished => "Polished",
            Wear::Played => "Played",
            Wear::Scuffed => "Scuffed",
            Wear::Chipped => "Chipped",
        }
    }
}

/// A wear grade by float: `weight` is the share of marbles minted in the band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WearBand {
    pub name: Wear,
    pub short: &'static str,
    pub min: f64,
    pub max: f64,
    pub weight: f64,
}

pub const WEARS: [WearBand; 5] = [
    WearBand { name: Wear::Mint, short: "MT", min: 0.0, max: 0.07, weight: 3.0 },
    WearBand { name: Wear::Polished, short: "PL", min: 0.07, max: 0.15, weight: 24.0 },
    WearBand { name: Wear::Played, short: "PY", min: 0.15, max: 0.38, weight: 33.0 },
    WearBand { name: Wear::Scuffed, short: "SC", min: 0.38, max: 0.45, weight: 24.0 },
    WearBand { name: Wear::Chipped, short: "CH", min: 0.45, max: 1.0, weight: 16.0 },
];

/// One in this many marbles is Shiny (a holographic sheen and extra glitter, any tier).
pub const SHINY_ODDS: usize = 50;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collectible {
    pub id: String,
    pub uid: String,
    pub tier: Tier,
    /// 0 (flawless) .. 1 (battered), 6 decimals.
    pub float: f64,
    pub wear: Wear,
    /// 0..999: which variation of its look this is.
    pub pattern: u32,
    pub shiny: bool,
    /// A phenomenon inside the glass ('none' for most).
    pub effect: Effect,
    /// Notable things a collector looks for, best first.
    pub traits: Vec<String>,
    pub marble: GeneratedMarble,
}

pub fn collectible_id(tier: Tier, uid: &str) -> String {
    format!("c{}-{uid}", letter(tier))
}

/// `/^g\d+$/`.
fn is_legacy(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() >= 2 && b[0] == b'g' && b[1..].iter().all(u8::is_ascii_digit)
}

/// `/^c([CRELM])-([A-Za-z0-9]{1,40})$/`: the tier and the uid.
fn parse_id(id: &str) -> Option<(Tier, &str)> {
    let b = id.as_bytes();
    if b.len() < 4 || b[0] != b'c' || b[2] != b'-' {
        return None;
    }
    let tier = by_letter(b[1] as char)?;
    let uid = &id[3..];
    (uid.len() <= 40 && uid.bytes().all(|c| c.is_ascii_alphanumeric())).then_some((tier, uid))
}

pub fn is_collectible_id(id: &str) -> bool {
    parse_id(id).is_some() || is_legacy(id)
}

pub fn wear_for(float: f64) -> Wear {
    WEARS.iter().find(|w| float < w.max).unwrap_or(&WEARS[WEARS.len() - 1]).name
}

/// The marble an instance id stands for. Pure: the same uid always gives the same marble.
pub fn mint_collectible(uid: &str, tier: Option<Tier>) -> Collectible {
    let legacy = is_legacy(uid);
    // `Number("123")` then `>>> 0`, as the TS does (Rust's float parse rounds like JS's).
    let seed = if legacy { seed_from_js(uid[1..].parse::<f64>().unwrap_or(f64::NAN)) } else { hash_string(&format!("look:{uid}")) };
    let base = generate_marble(seed, tier);
    let t = base.tier;
    let mut rng = Rng::new(hash_string(&format!("collectible:{uid}")));

    // Float: pick a wear band by its weight, then a point inside it.
    let mut roll = rng.next() * WEARS.iter().fold(0.0, |a, w| a + w.weight);
    let mut band = &WEARS[WEARS.len() - 1];
    for w in &WEARS {
        roll -= w.weight;
        if roll < 0.0 {
            band = w;
            break;
        }
    }
    let float = jsmath::round((band.min + rng.next() * (band.max - band.min)) * 1e6) / 1e6;
    let pattern = rng.int(1000) as u32;
    let shiny = rng.int(SHINY_ODDS) == 0;

    let mut traits: Vec<String> = Vec::new();
    if let Some(info) = effect_info(base.effect) {
        traits.push(info.title.into());
    }
    if shiny {
        traits.push("Shiny".into());
    }
    if float < 0.01 {
        traits.push("Pristine".into());
    }
    if float > 0.99 {
        traits.push("Rock bottom".into());
    }
    if pattern == 7 || pattern == 77 || pattern == 777 {
        traits.push("Lucky 7s".into());
    }
    if pattern == 0 {
        traits.push("Pattern zero".into());
    }
    if pattern == 999 {
        traits.push("Last pattern".into());
    }

    let id = if legacy { uid.to_string() } else { collectible_id(t, uid) };
    let effect = base.effect;
    let mut marble = GeneratedMarble { id: id.clone(), name: if shiny { format!("Shiny {}", base.name) } else { base.name.clone() }, ..base };
    if shiny {
        marble.sparkle = marble.sparkle.max(0.7);
        if marble.finish == Finish::Glass || marble.finish == Finish::Frosted {
            marble.finish = Finish::Holo;
        }
    }
    Collectible { id, uid: uid.to_string(), tier: t, float, wear: wear_for(float), pattern, shiny, effect, traits, marble }
}

/// A collectible from its marble id, or None for named marbles and anything malformed.
pub fn collectible_from_id(id: &str) -> Option<Collectible> {
    if is_legacy(id) {
        return Some(mint_collectible(id, None));
    }
    parse_id(id).map(|(tier, uid)| mint_collectible(uid, Some(tier)))
}

/// A fresh local uid from 64 random bits (two 32-bit words).
pub fn local_uid(a: u32, b: u32) -> String {
    format!("L{a:08x}{b:08x}")
}

/// Next tier up, for trade-ups (five of one tier make one of the next).
pub const TRADE_UP_COUNT: usize = 5;
pub fn next_tier(t: Tier) -> Option<Tier> {
    let i = TIERS.iter().position(|&x| x == t)?;
    TIERS.get(i + 1).copied()
}

// ---- The Marble Book: sets to complete --------------------------------------------------

/// A set in the Marble Book. Serializes like the TS object (its `have` function is code here:
/// `BookSet::have`, chosen by `id`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BookSet {
    pub id: String,
    pub name: String,
    /// What to own one of each.
    pub needs: Vec<String>,
    /// Coins paid once, when the set is complete.
    pub reward: u32,
}

impl BookSet {
    /// What this collectible contributes to the set, if anything.
    pub fn have(&self, c: &Collectible) -> Option<String> {
        match self.id.as_str() {
            "patterns" => Some(c.marble.pattern.as_str().into()),
            "finishes" => Some(c.marble.finish.as_str().into()),
            "tiers" => Some(c.tier.as_str().into()),
            "wears" => Some(c.wear.as_str().into()),
            "shiny" => c.shiny.then(|| "Shiny".into()),
            "phenomena" => effect_info(c.effect).map(|i| i.title.into()),
            _ => None,
        }
    }
}

fn unique<T: PartialEq + Copy>(xs: impl Iterator<Item = T>) -> Vec<T> {
    let mut out = Vec::new();
    for x in xs {
        if !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

/// Every pattern, in the order they first appear in RARITY.
pub fn all_patterns() -> Vec<Pattern> {
    unique(RARITY.iter().flat_map(|r| r.patterns.iter().copied()))
}

/// Every finish, in the order they first appear in RARITY.
pub fn all_finishes() -> Vec<Finish> {
    unique(RARITY.iter().flat_map(|r| r.finishes.iter().copied()))
}

pub fn book() -> Vec<BookSet> {
    let set = |id: &str, name: &str, needs: Vec<String>, reward: u32| BookSet { id: id.into(), name: name.into(), needs, reward };
    vec![
        set("patterns", "Every pattern", all_patterns().iter().map(|p| p.as_str().into()).collect(), 1500),
        set("finishes", "Every finish", all_finishes().iter().map(|f| f.as_str().into()).collect(), 1200),
        set("tiers", "Every rarity", TIERS.iter().map(|t| t.as_str().into()).collect(), 2500),
        set("wears", "Every wear", WEARS.iter().map(|w| w.name.as_str().into()).collect(), 800),
        set("shiny", "A Shiny", vec!["Shiny".into()], 1000),
        set("phenomena", "Every phenomenon", EFFECT_IDS.iter().map(|&e| effect_info(e).unwrap().title.into()).collect(), 6000),
    ]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BookProgress {
    pub set: BookSet,
    pub got: Vec<String>,
    pub done: bool,
}

/// How far along each set is, given the collection.
pub fn book_progress(owned: &[Collectible]) -> Vec<BookProgress> {
    book()
        .into_iter()
        .map(|set| {
            let got: Vec<String> = set.needs.iter().filter(|n| owned.iter().any(|c| set.have(c).as_deref() == Some(n.as_str()))).cloned().collect();
            let done = got.len() == set.needs.len();
            BookProgress { set, got, done }
        })
        .collect()
}
