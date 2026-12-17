//! Named marbles beyond the starting nine (port of the TS `src/core/premium.ts`, from the Roblox
//! catalogue): the Premium Collection bought once for coins (never for money, never random),
//! Golden Taw, Prism, Aurora and Comet earned in play, and three more free picks.

use crate::economy::Wallet;
use crate::forge::{Effect, Finish, MarbleLook, Pattern, Tier};

#[derive(Clone, Debug, PartialEq)]
pub struct NamedMarble {
    pub look: MarbleLook,
    pub rarity: Tier,
    /// Coins, for the Premium Collection.
    pub price: Option<u64>,
    /// How an earned one is earned (shown on its locked card).
    pub earn: Option<&'static str>,
    pub tagline: &'static str,
}

#[derive(Default)]
struct Extra {
    finish: Option<Finish>,
    sparkle: Option<f64>,
    effect: Option<Effect>,
    effect_color: Option<&'static str>,
}

#[allow(clippy::too_many_arguments)]
fn look(id: &str, name: &str, core: Pattern, base: &str, accent: &str, accent2: &str, clarity: f64, glow: f64, ui: &str, x: Extra) -> MarbleLook {
    let mut l = MarbleLook::plain(id, name, core, base, accent, accent2, clarity, glow);
    l.ui = Some(ui.into());
    l.finish = x.finish;
    l.sparkle = x.sparkle;
    l.effect = x.effect;
    l.effect_color = x.effect_color.map(String::from);
    l
}

fn fx(effect: Effect, color: &'static str) -> Extra {
    Extra { effect: Some(effect), effect_color: Some(color), ..Default::default() }
}

fn premium(rarity: Tier, price: u64, tagline: &'static str, look: MarbleLook) -> NamedMarble {
    NamedMarble { look, rarity, price: Some(price), earn: None, tagline }
}
fn earned(rarity: Tier, earn: &'static str, tagline: &'static str, look: MarbleLook) -> NamedMarble {
    NamedMarble { look, rarity, price: None, earn: Some(earn), tagline }
}
fn free(rarity: Tier, tagline: &'static str, look: MarbleLook) -> NamedMarble {
    NamedMarble { look, rarity, price: None, earn: None, tagline }
}

pub fn premium_collection() -> Vec<NamedMarble> {
    use Pattern::*;
    vec![
        premium(Tier::Rare, 900, "Sugar-pink swirls and rainbow sprinkles", look("candy", "Candy Swirl", Swirl, "#ffd2eb", "#ff50aa", "#ffffff", 0.7, 0.4, "#ff50aa", Extra { finish: Some(Finish::Glitter), sparkle: Some(0.9), ..Default::default() })),
        premium(Tier::Epic, 2200, "Shake it: it's snowing inside", look("globe", "Snow Globe", Clearie, "#ebf8ff", "#78c8ff", "#ffffff", 0.95, 0.3, "#78c8ff", fx(Effect::Starfall, "#ffffff"))),
        premium(Tier::Epic, 2600, "Glowing blobs rise through it, forever", look("lavalamp", "Lava Lamp", Clearie, "#5a1438", "#ff781e", "#ffd23f", 0.8, 1.0, "#ff781e", fx(Effect::Inferno, "#ff781e"))),
        premium(Tier::Epic, 3200, "A lightning storm trapped in glass", look("thunder", "Thunderball", Clearie, "#1e1a46", "#5ac8ff", "#c87aff", 0.75, 1.0, "#5ac8ff", fx(Effect::Storm, "#5ac8ff"))),
        premium(Tier::Legendary, 4800, "Ghost wisps that fade in and out", look("phantom", "Phantom", Clearie, "#e1f0ff", "#a0dcff", "#ffffff", 0.95, 0.6, "#a0dcff", fx(Effect::Aurora, "#cfeaff"))),
        premium(Tier::Legendary, 6500, "A live flame burns in its eye", look("dragon", "Dragon's Eye", Catseye, "#3c0800", "#ff6e00", "#ffd23f", 0.5, 1.0, "#ff6e00", fx(Effect::Inferno, "#ff6e00"))),
        premium(
            Tier::Legendary,
            7500,
            "Rainbow glitter, stardust and three little moons",
            look("unicorn", "Unicorn Dream", Opal, "#fff0ff", "#c878ff", "#7af0ff", 0.8, 0.9, "#c878ff", Extra { finish: Some(Finish::Holo), sparkle: Some(0.8), effect: Some(Effect::Starfall), effect_color: Some("#e8a6ff") }),
        ),
        premium(Tier::Mythic, 15000, "It swallows the light. Moons included.", look("blackhole", "Black Hole", Galaxy, "#0a0618", "#aa5aff", "#ffd36b", 0.5, 1.0, "#aa5aff", fx(Effect::Void, "#aa5aff"))),
    ]
}

pub fn earned_marbles() -> Vec<NamedMarble> {
    use Pattern::*;
    vec![
        earned(Tier::Legendary, "Win a match 13 to 0", "Solid gold, for a clean sweep", look("gold", "Golden Taw", Steelie, "#ffc83c", "#fff0a0", "#ffffff", 0.0, 0.4, "#ffc83c", Extra { finish: Some(Finish::Metallic), ..Default::default() })),
        earned(Tier::Legendary, "Reach level 20", "Every colour at once", look("prism", "Prism", Opal, "#f0f0ff", "#ff5adc", "#7af0ff", 0.75, 0.9, "#ff5adc", Extra { finish: Some(Finish::Prism), ..Default::default() })),
        earned(Tier::Epic, "Own a marble with a phenomenon inside", "Northern lights in green glass", look("aurora", "Aurora", Neon, "#14283c", "#50ffaa", "#7a6bff", 0.55, 1.0, "#50ffaa", fx(Effect::Aurora, "#50ffaa"))),
        earned(Tier::Epic, "Open 25 Marble Bags", "A tail of blue fire", look("comet", "Comet", Clearie, "#fafaff", "#5aa0ff", "#ffffff", 0.9, 0.9, "#5aa0ff", fx(Effect::Starfall, "#5aa0ff"))),
    ]
}

pub fn free_named() -> Vec<NamedMarble> {
    use Pattern::*;
    vec![
        free(Tier::Legendary, "Deep red, warm at the core", look("ruby", "Ruby Heart", Swirl, "#96001e", "#ff3c5a", "#ffd0d8", 0.45, 0.7, "#ff3c5a", Extra::default())),
        free(Tier::Rare, "Green layers like river stone", look("moss", "Moss Agate", Onionskin, "#506e46", "#c8e696", "#f0f5dc", 0.5, 0.1, "#8cc864", Extra::default())),
        free(Tier::Epic, "The last hour of a summer day", look("sunset", "Sunset", Onionskin, "#ff9646", "#ff3c78", "#ffe08a", 0.6, 0.6, "#ff7a50", Extra::default())),
    ]
}

/// Any premium, earned or extra free named marble, by id (for `forge::look_for_with`).
pub fn named_extra(id: &str) -> Option<NamedMarble> {
    premium_collection().into_iter().chain(earned_marbles()).chain(free_named()).find(|m| m.look.id == id)
}

/// The look for any marble id, premium ones included.
pub fn look_for(id: Option<&str>) -> MarbleLook {
    crate::forge::look_for_with(id, |i| named_extra(i).map(|m| m.look))
}

/// Premium and earned marbles held (free named ones are always held).
pub fn holds(w: &Wallet, id: &str) -> bool {
    free_named().iter().any(|m| m.look.id == id) || w.named.as_ref().is_some_and(|n| n.iter().any(|x| x == id))
}

/// Buy one of the Premium Collection, once.
pub fn buy_named(w: &Wallet, id: &str) -> Result<Wallet, String> {
    let Some(price) = premium_collection().into_iter().find(|p| p.look.id == id).and_then(|m| m.price) else { return Err("Not for sale.".into()) };
    if holds(w, id) {
        return Err("You already have it.".into());
    }
    if w.coins < price {
        return Err(format!("Not enough coins: {} more.", price - w.coins));
    }
    let mut out = w.clone();
    out.coins -= price;
    out.named.get_or_insert_with(Vec::new).push(id.into());
    Ok(out)
}

/// Grant an earned marble; None when it's not earnable or already held.
pub fn grant_named(w: &Wallet, id: &str) -> Option<Wallet> {
    if !earned_marbles().iter().any(|e| e.look.id == id) || holds(w, id) {
        return None;
    }
    let mut out = w.clone();
    out.named.get_or_insert_with(Vec::new).push(id.into());
    Some(out)
}

/// Which earned marbles a player's numbers have just reached (the sweep is granted where it happens).
pub fn earned_now(w: &Wallet, level: u32, has_phenomenon: bool) -> Vec<&'static str> {
    let mut due = Vec::new();
    if level >= 20 {
        due.push("prism");
    }
    if has_phenomenon {
        due.push("aurora");
    }
    if w.bags_opened >= 25 {
        due.push("comet");
    }
    due.retain(|id| !holds(w, id));
    due
}

// ---- The Supporter Pack (Steam DLC) ----
//
// What Roblox sold for Robux, translated for Steam. Roblox had a VIP pass (double coins and the
// Golden Taw), a Trails pass, coin products, Robux bags and Premium (Prism, +25% coins). On Steam
// the game is bought once and sells nothing inside itself: coins come from play only and bags
// open for coins only, so no money ever reaches a random item. The one paid extra is a DLC, the
// Supporter Pack, and everything in it is cosmetic and shown, never a coin boost (a coin boost
// would buy bags, which is money into random items by the back door). Golden Taw and Prism stay
// earned in play (they are achievement-gated Steam items, `catalog::EARNED_ITEMS`).

/// The DLC's Steam App ID: 0 until the owner creates the DLC on the partner site (nothing owns
/// app 0, so the perks stay off until then).
pub const SUPPORTER_DLC_APP_ID: u32 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SupporterPerk {
    pub id: &'static str,
    pub name: &'static str,
    pub what: &'static str,
}

pub const SUPPORTER_PERKS: [SupporterPerk; 4] = [
    SupporterPerk { id: "crown", name: "Supporter crown", what: "A crown by your name on your profile card, and on the versus card online" },
    SupporterPerk { id: "card", name: "Gold profile card", what: "Your profile card in gold leaf" },
    SupporterPerk { id: "mascot", name: "Chalky's party hat", what: "The Home mascot wears a party hat for you" },
    SupporterPerk { id: "thanks", name: "Supporter tag", what: "\"Supporter: thank you!\" on your profile card; online opponents see your crown once the versus tag ships" },
];

/// Whether a perk is on: perks are only ever cosmetic, so this never touches coins or odds.
pub fn supporter_perk(owned: bool, id: &str) -> bool {
    owned && SUPPORTER_PERKS.iter().any(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::fresh_wallet;

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn supporter_perks_are_cosmetic_only() {
        assert!(supporter_perk(true, "crown") && !supporter_perk(false, "crown") && !supporter_perk(true, "coins"));
        // No perk is a coin boost or a marble: those would be pay-to-win or money into bags.
        for p in SUPPORTER_PERKS {
            let s = format!("{} {}", p.name, p.what).to_lowercase();
            assert!(!s.contains("coin") && !s.contains("bag") && !s.contains("odds"), "{}", p.id);
        }
        assert_eq!(SUPPORTER_DLC_APP_ID, 0, "set when the DLC exists; update this test then");
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn catalogue_buy_and_earn() {
        assert_eq!((premium_collection().len(), earned_marbles().len(), free_named().len()), (8, 4, 3));
        let mut w = fresh_wallet();
        assert!(buy_named(&w, "candy").is_err());
        w.coins = 1000;
        let w = buy_named(&w, "candy").unwrap();
        assert_eq!(w.coins, 100);
        assert!(holds(&w, "candy") && holds(&w, "ruby") && !holds(&w, "gold"));
        assert!(buy_named(&w, "candy").is_err());
        assert!(buy_named(&w, "gold").is_err());
        let w = grant_named(&w, "gold").unwrap();
        assert!(grant_named(&w, "gold").is_none());
        assert_eq!(earned_now(&w, 20, true), vec!["prism", "aurora"]);
        assert_eq!(look_for(Some("blackhole")).name, "Black Hole");
        // The look serializes in the TS shape.
        let j = serde_json::to_string(&named_extra("unicorn").unwrap().look).unwrap();
        assert!(j.contains("\"effectColor\":\"#e8a6ff\"") && j.contains("\"finish\":\"holo\""));
    }
}
