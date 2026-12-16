//! Collectible marbles, generated from a seed (packages/marble-forge/src/generate.ts). A seed is
//! the whole marble: the same seed gives the same marble on every platform, so a marble can be
//! minted, stored and traded as a number. Purely cosmetic: every marble plays the same.
//!
//! The rarity tier is drawn first and limits which patterns, finishes and glow a marble can
//! have. Phenomena and shape are drawn last, so they never change the traits above.
//! Every JS `Math` call goes through `jsmath`, so the output is bit-identical to the TS game.

use serde::{Deserialize, Serialize};

use crate::jsmath;
use crate::rng::{Rng, hash_string};

use super::look::MarbleLook;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pattern {
    Catseye,
    Swirl,
    Solid,
    Galaxy,
    Steelie,
    Onyx,
    Opal,
    Neon,
    Onionskin,
    Clearie,
}

impl Pattern {
    pub fn as_str(self) -> &'static str {
        match self {
            Pattern::Catseye => "catseye",
            Pattern::Swirl => "swirl",
            Pattern::Solid => "solid",
            Pattern::Galaxy => "galaxy",
            Pattern::Steelie => "steelie",
            Pattern::Onyx => "onyx",
            Pattern::Opal => "opal",
            Pattern::Neon => "neon",
            Pattern::Onionskin => "onionskin",
            Pattern::Clearie => "clearie",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Finish {
    Glass,
    Frosted,
    Pearl,
    Metallic,
    Glitter,
    Holo,
    Prism,
}

impl Finish {
    pub fn as_str(self) -> &'static str {
        match self {
            Finish::Glass => "glass",
            Finish::Frosted => "frosted",
            Finish::Pearl => "pearl",
            Finish::Metallic => "metallic",
            Finish::Glitter => "glitter",
            Finish::Holo => "holo",
            Finish::Prism => "prism",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Tier {
    Common,
    Rare,
    Epic,
    Legendary,
    Mythic,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Common => "Common",
            Tier::Rare => "Rare",
            Tier::Epic => "Epic",
            Tier::Legendary => "Legendary",
            Tier::Mythic => "Mythic",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    Mono,
    Analogous,
    Complement,
    Split,
    Triad,
    Rainbow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    None,
    Aurora,
    Inferno,
    Void,
    Storm,
    Geode,
    Starfall,
}

/// A phenomenon: a living effect inside the glass. `hue` is the range (turns) of its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectInfo {
    pub title: &'static str,
    pub desc: &'static str,
    pub hue: [f64; 2],
}

/// The phenomena, in the TS `EFFECT_IDS` order (`Object.keys(EFFECTS)`).
pub const EFFECT_IDS: [Effect; 6] = [Effect::Aurora, Effect::Inferno, Effect::Void, Effect::Storm, Effect::Geode, Effect::Starfall];

/// `EFFECTS[e]`; `None` for `Effect::None` (TS has no entry for it).
pub fn effect_info(e: Effect) -> Option<EffectInfo> {
    let (title, desc, hue) = match e {
        Effect::None => return None,
        Effect::Aurora => ("Aurora", "Northern lights drift through the glass.", [0.3, 0.5]),
        Effect::Inferno => ("Inferno", "A fire that never goes out.", [0.0, 0.08]),
        Effect::Void => ("Void", "A black hole wrapped in its own burning disc.", [0.72, 0.85]),
        Effect::Storm => ("Storm", "A thundercloud, and lightning inside it.", [0.52, 0.62]),
        Effect::Geode => ("Geode", "Crystals grow inward from the shell.", [0.0, 1.0]),
        Effect::Starfall => ("Starfall", "Stars orbit a tiny nebula.", [0.55, 0.95]),
    };
    Some(EffectInfo { title, desc, hue })
}

/// Chance (percent) that a marble of each tier holds a phenomenon.
pub fn effect_odds(t: Tier) -> f64 {
    match t {
        Tier::Common => 0.0,
        Tier::Rare => 1.5,
        Tier::Epic => 5.0,
        Tier::Legendary => 15.0,
        Tier::Mythic => 40.0,
    }
}

/// The interior's own shape, so a marble looks the same in every renderer and every slot.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MarbleShape {
    /// Cat's-eye blades, 3..5.
    pub blades: u32,
    /// Swirl turns, 0.6..1.4.
    pub turns: f64,
    /// Ribbon width factor, 0.7..1.3.
    pub width: f64,
    /// Interior tilt, -0.4..0.4 rad.
    pub tilt: f64,
    /// Air bubbles in the glass, 1..6.
    pub bubbles: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedMarble {
    pub seed: u32,
    /// Stable id: "g" + seed.
    pub id: String,
    pub name: String,
    pub tier: Tier,
    pub pattern: Pattern,
    pub finish: Finish,
    pub scheme: Scheme,
    /// Glass / body colour, then the two feature colours, as #rrggbb.
    pub base: String,
    pub accent: String,
    pub accent2: String,
    /// 0 opaque .. 1 clear glass.
    pub clarity: f64,
    /// Inner glow 0..1.
    pub glow: f64,
    /// Glitter flecks 0..1.
    pub sparkle: f64,
    /// The brightest colour, for the interface.
    pub ui: String,
    /// A phenomenon inside the glass, and its colour.
    pub effect: Effect,
    pub effect_color: String,
    pub shape: MarbleShape,
}

/// What one tier may roll, and its odds in percent (a Marble Bag).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RarityRule {
    pub tier: Tier,
    pub odds: f64,
    pub patterns: &'static [Pattern],
    pub finishes: &'static [Finish],
    pub glow: [f64; 2],
    pub sparkle: [f64; 2],
    pub schemes: &'static [Scheme],
}

use Finish as F;
use Pattern as P;
use Scheme as S;

pub const RARITY: [RarityRule; 5] = [
    RarityRule {
        tier: Tier::Common,
        odds: 55.0,
        patterns: &[P::Solid, P::Swirl, P::Catseye, P::Clearie],
        finishes: &[F::Glass, F::Frosted],
        glow: [0.0, 0.15],
        sparkle: [0.0, 0.0],
        schemes: &[S::Mono, S::Analogous, S::Complement],
    },
    RarityRule {
        tier: Tier::Rare,
        odds: 28.0,
        patterns: &[P::Swirl, P::Catseye, P::Onionskin, P::Opal, P::Steelie, P::Clearie],
        finishes: &[F::Glass, F::Frosted, F::Pearl, F::Metallic],
        glow: [0.05, 0.3],
        sparkle: [0.0, 0.2],
        schemes: &[S::Analogous, S::Complement, S::Split],
    },
    RarityRule {
        tier: Tier::Epic,
        odds: 12.0,
        patterns: &[P::Swirl, P::Catseye, P::Onionskin, P::Opal, P::Neon, P::Galaxy],
        finishes: &[F::Glass, F::Pearl, F::Metallic, F::Glitter],
        glow: [0.3, 0.7],
        sparkle: [0.2, 0.5],
        schemes: &[S::Complement, S::Split, S::Triad],
    },
    RarityRule {
        tier: Tier::Legendary,
        odds: 4.5,
        patterns: &[P::Galaxy, P::Neon, P::Onyx, P::Opal, P::Onionskin],
        finishes: &[F::Glass, F::Glitter, F::Holo],
        glow: [0.6, 1.0],
        sparkle: [0.4, 0.8],
        schemes: &[S::Split, S::Triad, S::Rainbow],
    },
    RarityRule {
        tier: Tier::Mythic,
        odds: 0.5,
        patterns: &[P::Galaxy, P::Neon, P::Onyx],
        finishes: &[F::Holo, F::Prism],
        glow: [1.0, 1.0],
        sparkle: [0.8, 1.0],
        schemes: &[S::Rainbow, S::Triad],
    },
];

pub fn rarity(t: Tier) -> &'static RarityRule {
    RARITY.iter().find(|r| r.tier == t).expect("every tier has a rule")
}

pub const HUE_NAMES: [&str; 11] = ["red", "orange", "yellow", "lime", "green", "teal", "cyan", "blue", "indigo", "purple", "pink"];

/// `MARBLE_WORDS.hue[HUE_NAMES[i]]`.
pub fn hue_words(i: usize) -> &'static [&'static str] {
    const W: [&[&str]; 11] = [
        &["Ruby", "Cherry", "Crimson", "Berry", "Scarlet", "Poppy", "Garnet", "Ember"],
        &["Peach", "Tangerine", "Amber", "Papaya", "Apricot", "Marigold", "Mango", "Copper"],
        &["Lemon", "Sunny", "Golden", "Honey", "Banana", "Butter", "Saffron", "Daisy"],
        &["Lime", "Mint", "Pistachio", "Kiwi", "Sage", "Sprout", "Avocado", "Melon"],
        &["Emerald", "Jade", "Fern", "Forest", "Moss", "Clover", "Leafy", "Cactus"],
        &["Teal", "Lagoon", "Seafoam", "Peacock", "Turquoise", "Marine", "Reef", "Tidal"],
        &["Cyan", "Icy", "Glacier", "Frosty", "Arctic", "Aqua", "Splash", "Breeze"],
        &["Azure", "Sapphire", "Ocean", "Sky", "Cobalt", "Navy", "Denim", "Bluebell"],
        &["Indigo", "Twilight", "Starry", "Midnight", "Dusk", "Velvet", "Moonlit", "Deepsea"],
        &["Amethyst", "Lavender", "Orchid", "Plum", "Grape", "Lilac", "Violet", "Mauve"],
        &["Pink", "Fuchsia", "Magenta", "Rosy", "Flamingo", "Bubblegum", "Candy", "Blossom"],
    ];
    W[i]
}

/// `MARBLE_WORDS.pattern[p]`.
pub fn pattern_words(p: Pattern) -> &'static [&'static str] {
    match p {
        P::Catseye => &["Eye", "Glint", "Gleam", "Glimmer", "Wink", "Flash"],
        P::Swirl => &["Whirl", "Eddy", "Swirl", "Twist", "Spiral", "Curl"],
        P::Solid => &["Pebble", "Drop", "Bead", "Gumdrop", "Button", "Pip"],
        P::Galaxy => &["Nebula", "Comet", "Star", "Cosmos", "Orbit", "Quasar"],
        P::Steelie => &["Steelie", "Chrome", "Bearing", "Alloy", "Mirror", "Rivet"],
        P::Onyx => &["Onyx", "Magma", "Ember", "Obsidian", "Lava", "Basalt"],
        P::Opal => &["Opal", "Pearl", "Luster", "Sheen", "Moonstone", "Shimmer"],
        P::Neon => &["Neon", "Laser", "Volt", "Pulse", "Glowstick", "Spark"],
        P::Onionskin => &["Onion", "Ribbon", "Layer", "Petal", "Streamer", "Banner"],
        P::Clearie => &["Clearie", "Bubble", "Crystal", "Lens", "Droplet", "Dew"],
    }
}

/// `MARBLE_WORDS.finish[f]`.
pub fn finish_words(f: Finish) -> &'static [&'static str] {
    match f {
        F::Glass | F::Frosted | F::Pearl | F::Metallic => &[],
        F::Glitter => &["Glitter", "Sparkle", "Twinkle", "Starlit"],
        F::Holo => &["Holo", "Shimmer", "Aurora", "Radiant"],
        F::Prism => &["Prism", "Rainbow", "Spectral", "Celestial"],
    }
}

/// `Math.round(v * 1000) / 1000`.
pub(crate) fn r3(v: f64) -> f64 {
    jsmath::round(v * 1000.0) / 1000.0
}

fn pick<T: Copy>(rng: &mut Rng, xs: &[T]) -> T {
    xs[rng.int(xs.len())]
}

/// HSL (h in turns 0..1, s and l 0..1) to #rrggbb.
pub fn hsl(h: f64, s: f64, l: f64) -> String {
    let h = h - jsmath::floor(h);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h6 = h * 6.0;
    let x = c * (1.0 - (h6 - 2.0 * jsmath::floor(h6 / 2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let seg = jsmath::floor(h * 6.0);
    let (r, g, b) = if seg == 0.0 {
        (c, x, 0.0)
    } else if seg == 1.0 {
        (x, c, 0.0)
    } else if seg == 2.0 {
        (0.0, c, x)
    } else if seg == 3.0 {
        (0.0, x, c)
    } else if seg == 4.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    format!("#{}{}{}", hex2(r + m), hex2(g + m), hex2(b + m))
}

/// `Math.round(v * 255).toString(16).padStart(2, '0')`.
fn hex2(v: f64) -> String {
    let n = jsmath::round(v * 255.0);
    if n < 0.0 {
        // Unreachable for valid HSL (m >= 0); kept JS-shaped: "-1".padStart(2, '0') = "-1".
        return format!("-{:x}", (-n) as u64);
    }
    format!("{:02x}", n as u64)
}

/// Hue offsets (turns) of the two feature colours from the base hue, per scheme.
fn scheme_hues(scheme: Scheme, rng: &mut Rng) -> (f64, f64) {
    match scheme {
        S::Mono => (0.0, rng.range(-0.03, 0.03)),
        S::Analogous => {
            let a = rng.range(0.06, 0.1);
            let b = -rng.range(0.06, 0.1);
            (a, b)
        }
        S::Complement => (0.5, rng.range(0.04, 0.08)),
        S::Split => (0.42, 0.58),
        S::Triad => (1.0 / 3.0, 2.0 / 3.0),
        S::Rainbow => {
            let a = rng.range(0.28, 0.38);
            let b = rng.range(0.6, 0.72);
            (a, b)
        }
    }
}

/// Exact chance (percent) that a Marble Bag holds a phenomenon: tier odds, see-through patterns only.
pub fn phenomenon_odds() -> f64 {
    RARITY.iter().fold(0.0, |a, r| {
        let see_through = r.patterns.iter().filter(|&&p| p != P::Solid && p != P::Steelie).count() as f64;
        a + (r.odds * effect_odds(r.tier) * see_through) / r.patterns.len() as f64 / 100.0
    })
}

/// The tier a roll of `t` (0..100) lands in.
pub fn tier_for(t: f64) -> Tier {
    let mut acc = 0.0;
    for r in &RARITY {
        acc += r.odds;
        if t < acc {
            return r.tier;
        }
    }
    Tier::Common
}

/// The marble for a seed. `tier` forces the tier (a Limited drop, a tower reward); otherwise the
/// seed rolls it with the RARITY odds. A JS caller's `seed >>> 0` is `seed_from_js`.
pub fn generate_marble(seed: u32, tier: Option<Tier>) -> GeneratedMarble {
    let mut rng = Rng::new(hash_string(&format!("marble:{seed}")));
    let roll = rng.next() * 100.0;
    let t = tier.unwrap_or_else(|| tier_for(roll));
    let rule = rarity(t);
    let pattern = pick(&mut rng, rule.patterns);
    let finish = pick(&mut rng, rule.finishes);
    let scheme = pick(&mut rng, rule.schemes);

    let hue = rng.next();
    let (o1, o2) = scheme_hues(scheme, &mut rng);
    let dark = matches!(pattern, P::Galaxy | P::Neon | P::Onyx);
    let opaque = matches!(pattern, P::Solid | P::Steelie);
    let base_s = if pattern == P::Steelie {
        rng.range(0.05, 0.25)
    } else if dark {
        rng.range(0.55, 0.85)
    } else {
        rng.range(0.55, 0.95)
    };
    let base_l = if pattern == P::Steelie {
        rng.range(0.62, 0.8)
    } else if dark {
        rng.range(0.07, 0.16)
    } else if opaque {
        rng.range(0.45, 0.62)
    } else {
        rng.range(0.72, 0.9)
    };
    let base = hsl(hue, base_s, base_l);
    let a_s = rng.range(0.8, 1.0);
    let a_l = rng.range(0.48, 0.6);
    let accent = hsl(hue + o1, a_s, a_l);
    let a2_s = rng.range(0.7, 1.0);
    let a2_l = if dark { rng.range(0.6, 0.78) } else { rng.range(0.55, 0.85) };
    let accent2 = hsl(hue + o2, a2_s, a2_l);
    let clarity = if opaque {
        0.0
    } else if dark {
        rng.range(0.15, 0.45)
    } else if pattern == P::Clearie {
        rng.range(0.85, 0.95)
    } else {
        rng.range(0.55, 0.9)
    };
    let glow = rng.range(rule.glow[0], rule.glow[1]);
    let sparkle = if finish == F::Glitter {
        0.5f64.max(rng.range(rule.sparkle[0], rule.sparkle[1]))
    } else {
        rng.range(rule.sparkle[0], rule.sparkle[1])
    };

    let h1 = hue + o1 - jsmath::floor(hue + o1);
    let hue_index = (jsmath::floor(h1 * HUE_NAMES.len() as f64) as usize) % HUE_NAMES.len();
    let mut words: Vec<&'static str> = vec![pick(&mut rng, hue_words(hue_index)), pick(&mut rng, pattern_words(pattern))];
    let fw = finish_words(finish);
    if !fw.is_empty() {
        words.insert(0, pick(&mut rng, fw));
    }

    // Drawn last: everything above stays exactly as it was before phenomena existed.
    let blades = 3 + rng.int(3) as u32;
    let turns = r3(rng.range(0.6, 1.4));
    let width = r3(rng.range(0.7, 1.3));
    let tilt = r3(rng.range(-0.4, 0.4));
    let bubbles = 1 + rng.int(6) as u32;
    let shape = MarbleShape { blades, turns, width, tilt, bubbles };
    let fx_roll = rng.next() * 100.0;
    let fx_pick = pick(&mut rng, &EFFECT_IDS);
    let fx_hue = rng.next();
    let fx_light = rng.range(0.55, 0.68);
    // Phenomena live inside see-through glass: solid clay and steelies never hold one.
    let effect = if fx_roll < effect_odds(t) && !opaque { fx_pick } else { Effect::None };
    let range = effect_info(fx_pick).expect("a picked effect").hue;
    let effect_color = hsl(range[0] + (range[1] - range[0]) * fx_hue, 1.0, fx_light);
    if let Some(info) = effect_info(effect) {
        // The title leads the name; a word that repeats it ("Aurora Aurora ...") is dropped.
        let title = info.title;
        let rest: Vec<&'static str> = words.iter().copied().filter(|w| *w != title).collect();
        words = std::iter::once(title).chain(rest).collect();
    }
    GeneratedMarble {
        seed,
        id: format!("g{seed}"),
        name: words.join(" "),
        tier: t,
        pattern,
        finish,
        scheme,
        base,
        ui: accent.clone(),
        accent,
        accent2,
        clarity: r3(clarity),
        glow: r3(glow),
        sparkle: r3(sparkle),
        effect,
        effect_color,
        shape,
    }
}

/// A JS number seed the way `seed >>> 0` reads it.
pub fn seed_from_js(seed: f64) -> u32 {
    jsmath::to_int32(seed) as u32
}

/// The look the renderers draw (game/marbles.ts MarbleLook, plus finish and sparkle).
pub fn marble_look(g: &GeneratedMarble) -> MarbleLook {
    MarbleLook {
        id: g.id.clone(),
        name: g.name.clone(),
        core: g.pattern,
        base: g.base.clone(),
        accent: g.accent.clone(),
        accent2: g.accent2.clone(),
        clarity: g.clarity,
        glow: g.glow,
        ui: Some(g.ui.clone()),
        finish: Some(g.finish),
        sparkle: Some(g.sparkle),
        wear: None,
        shiny: None,
        flaws: None,
        body: None,
        effect: Some(g.effect),
        effect_color: Some(g.effect_color.clone()),
        shape: Some(g.shape),
    }
}

/// Reference marbles for the Luau copy's parity check.
pub fn marble_fixtures(count: u32) -> Vec<GeneratedMarble> {
    let mut out = Vec::new();
    for i in 0..count {
        out.push(generate_marble(seed_from_js(1.0 + i as f64 * 7919.0), None));
    }
    for r in &RARITY {
        out.push(generate_marble(424242, Some(r.tier)));
    }
    out
}
