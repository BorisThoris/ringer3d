//! Marble Forge makes exactly the marbles, collectibles, bodies, flaws and looks the TS
//! generator made (golden/forge.json, written by tests/forge-export.test.ts), compared as
//! deserialized structs: every float bit-equal, every string identical.

use ringer_core::forge::*;
use serde::Deserialize;

#[derive(Deserialize)]
struct TierRoll {
    t: f64,
    tier: Tier,
}
#[derive(Deserialize)]
struct Hsl {
    h: f64,
    s: f64,
    l: f64,
    hex: String,
}
#[derive(Deserialize)]
struct Next {
    tier: Tier,
    next: Option<Tier>,
}
#[derive(Deserialize)]
struct WearRoll {
    float: f64,
    wear: Wear,
}
#[derive(Deserialize)]
struct Uid {
    a: u32,
    b: u32,
    uid: String,
}
#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Rule {
    tier: Tier,
    odds: f64,
    patterns: Vec<Pattern>,
    finishes: Vec<Finish>,
    glow: [f64; 2],
    sparkle: [f64; 2],
    schemes: Vec<Scheme>,
}
#[derive(Deserialize, Debug, PartialEq)]
struct Band {
    name: Wear,
    short: String,
    min: f64,
    max: f64,
    weight: f64,
}
#[derive(Deserialize)]
struct Gen {
    seed: u32,
    tier: Option<Tier>,
    marble: GeneratedMarble,
}
#[derive(Deserialize)]
struct Minted {
    uid: String,
    tier: Option<Tier>,
    c: Collectible,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FromId {
    id: String,
    is_id: bool,
    c: Option<Collectible>,
    look: MarbleLook,
}
#[derive(Deserialize)]
struct Body {
    id: String,
    body: MarbleBody,
    desc: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Flaws {
    id: String,
    flaws: SurfaceFlaws,
    desc: String,
    desc_opaque: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Golden {
    phenomenon_odds: f64,
    tier_for: Vec<TierRoll>,
    hsl: Vec<Hsl>,
    next_tier: Vec<Next>,
    wear_for: Vec<WearRoll>,
    local_uid: Vec<Uid>,
    rarity: Vec<Rule>,
    wears: Vec<Band>,
    book: Vec<BookSet>,
    book_progress: Vec<BookProgress>,
    book_progress_some: Vec<BookProgress>,
    marbles: Vec<MarbleLook>,
    mib_looks: Vec<MarbleLook>,
    ui_color: Vec<String>,
    fixtures: Vec<GeneratedMarble>,
    generated: Vec<Gen>,
    looks: Vec<MarbleLook>,
    collectibles: Vec<Minted>,
    from_id: Vec<FromId>,
    bodies: Vec<Body>,
    flaws: Vec<Flaws>,
}

const GOLDEN: &str = include_str!("golden/forge.json");

/// Collects differences instead of stopping at the first, so one run shows them all.
struct Check {
    bad: Vec<String>,
    n: usize,
}
impl Check {
    fn eq<T: PartialEq + std::fmt::Debug>(&mut self, what: impl FnOnce() -> String, rust: T, ts: T) {
        self.n += 1;
        if rust != ts && self.bad.len() < 40 {
            self.bad.push(format!("{}:\n  rust {rust:?}\n  ts   {ts:?}", what()));
        } else if rust != ts {
            self.bad.push(String::new());
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn forges_the_typescript_marbles() {
    let g: Golden = serde_json::from_str(GOLDEN).unwrap();
    let mut c = Check { bad: Vec::new(), n: 0 };

    c.eq(|| "phenomenonOdds".into(), phenomenon_odds().to_bits(), g.phenomenon_odds.to_bits());
    for r in &g.tier_for {
        c.eq(|| format!("tierFor({})", r.t), tier_for(r.t), r.tier);
    }
    for h in &g.hsl {
        c.eq(|| format!("hsl({}, {}, {})", h.h, h.s, h.l), hsl(h.h, h.s, h.l), h.hex.clone());
    }
    for n in &g.next_tier {
        c.eq(|| format!("nextTier({:?})", n.tier), next_tier(n.tier), n.next);
    }
    for w in &g.wear_for {
        c.eq(|| format!("wearFor({})", w.float), wear_for(w.float), w.wear);
    }
    for u in &g.local_uid {
        c.eq(|| format!("localUid({}, {})", u.a, u.b), local_uid(u.a, u.b), u.uid.clone());
    }
    let rules: Vec<Rule> = RARITY
        .iter()
        .map(|r| Rule { tier: r.tier, odds: r.odds, patterns: r.patterns.to_vec(), finishes: r.finishes.to_vec(), glow: r.glow, sparkle: r.sparkle, schemes: r.schemes.to_vec() })
        .collect();
    c.eq(|| "RARITY".into(), rules, g.rarity);
    let bands: Vec<Band> = WEARS.iter().map(|w| Band { name: w.name, short: w.short.into(), min: w.min, max: w.max, weight: w.weight }).collect();
    c.eq(|| "WEARS".into(), bands, g.wears);
    c.eq(|| "BOOK".into(), book(), g.book);
    c.eq(|| "MARBLES".into(), marbles(), g.marbles);
    c.eq(|| "MIB_LOOKS".into(), mib_looks(), g.mib_looks);
    let ember = named_marble("ember");
    let mib = mib_looks().into_iter().next();
    c.eq(|| "uiColor".into(), vec![ui_color(ember.as_ref()), ui_color(mib.as_ref()), ui_color(None)], g.ui_color);

    c.eq(|| "marbleFixtures()".into(), marble_fixtures(40), g.fixtures);
    for x in &g.generated {
        c.eq(|| format!("generateMarble({}, {:?})", x.seed, x.tier), generate_marble(x.seed, x.tier), x.marble.clone());
    }
    for (x, look) in g.generated.iter().zip(&g.looks) {
        c.eq(|| format!("marbleLook(g{})", x.seed), marble_look(&x.marble), look.clone());
    }
    let mut owned = Vec::new();
    for x in &g.collectibles {
        let rust = mint_collectible(&x.uid, x.tier);
        owned.push(rust.clone());
        c.eq(|| format!("mintCollectible({:?}, {:?})", x.uid, x.tier), rust, x.c.clone());
    }
    c.eq(|| "bookProgress(all)".into(), book_progress(&owned), g.book_progress);
    c.eq(|| "bookProgress(12)".into(), book_progress(&owned[..12]), g.book_progress_some);
    for x in &g.from_id {
        c.eq(|| format!("isCollectibleId({:?})", x.id), is_collectible_id(&x.id), x.is_id);
        c.eq(|| format!("collectibleFromId({:?})", x.id), collectible_from_id(&x.id), x.c.clone());
        let id = Some(x.id.as_str()).filter(|s| !s.is_empty());
        c.eq(|| format!("lookFor({:?})", x.id), look_for(id), x.look.clone());
    }
    for b in &g.bodies {
        let body = marble_body(&b.id);
        c.eq(|| format!("marbleBody({:?})", b.id), body, b.body);
        c.eq(|| format!("describeBody({:?})", b.id), describe_body(&b.body), b.desc.clone());
    }
    for f in &g.flaws {
        let flaws = surface_flaws(&f.id);
        c.eq(|| format!("surfaceFlaws({:?})", f.id), flaws, f.flaws);
        c.eq(|| format!("describeFlaws({:?})", f.id), describe_flaws(&f.flaws, false), f.desc.clone());
        c.eq(|| format!("describeFlaws({:?}, opaque)", f.id), describe_flaws(&f.flaws, true), f.desc_opaque.clone());
    }

    // The golden file must actually cover what it claims to.
    assert!(g.generated.len() > 600 && g.collectibles.len() > 400, "golden file too small");
    assert!(g.collectibles.iter().any(|x| x.c.shiny), "no Shiny in the golden file");
    for e in EFFECT_IDS {
        assert!(g.generated.iter().any(|x| x.marble.effect == e), "no {e:?} in the golden file");
    }
    assert!(c.bad.is_empty(), "{} of {} checks differ:\n{}", c.bad.len(), c.n, c.bad.join("\n"));
}

/// Saved collections hold these objects: they must round-trip through the TS JSON shape.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn collectibles_round_trip_through_json() {
    let c = mint_collectible("L0123456789abcdef", Some(Tier::Mythic));
    let json = serde_json::to_string(&c).unwrap();
    assert!(json.contains("\"effectColor\"") && json.contains("\"accent2\"") && json.contains("\"tier\":\"Mythic\""), "{json}");
    let back: Collectible = serde_json::from_str(&json).unwrap();
    assert_eq!(back, c);
    let look = look_for(Some("ember"));
    let json = serde_json::to_string(&look).unwrap();
    assert!(!json.contains("finish") && !json.contains("effectColor"), "absent fields are skipped: {json}");
}
