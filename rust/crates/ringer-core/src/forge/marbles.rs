//! The named marbles and the id -> look lookup (src/game/marbles.ts).
//!
//! The TS `lookFor` also consults `NAMED_EXTRA` (core/premium.ts: the Premium, Earned and free
//! named marbles, which live with the wallet code); here the caller passes that lookup in
//! (`look_for_with`), so this module does not depend on the economy. The TS memo cache of
//! generated looks is left out: the lookup is pure, a caller may cache it.

use super::collectible::{collectible_from_id, is_collectible_id};
use super::generate::{Pattern, marble_look};
use super::look::MarbleLook;

/// The interface colour for a marble: its own, or the brighter of its feature colours.
pub fn ui_color(look: Option<&MarbleLook>) -> String {
    look.and_then(|l| l.ui.clone().or_else(|| Some(l.accent.clone()))).unwrap_or_else(|| "#2f6bff".into())
}

#[allow(clippy::too_many_arguments)]
fn named(id: &str, name: &str, core: Pattern, base: &str, accent: &str, accent2: &str, clarity: f64, glow: f64, ui: Option<&str>) -> MarbleLook {
    MarbleLook { ui: ui.map(Into::into), ..MarbleLook::plain(id, name, core, base, accent, accent2, clarity, glow) }
}

/// `MARBLES`, in the TS key order.
pub fn marbles() -> Vec<MarbleLook> {
    use Pattern::*;
    vec![
        named("ember", "Ember", Catseye, "#ffe3cf", "#ff4d1f", "#ffb000", 0.9, 0.25, Some("#ff5a2a")),
        named("tide", "Tide", Swirl, "#cfefff", "#1a7cff", "#e9fbff", 0.85, 0.1, Some("#1a7cff")),
        named("pip", "Pip", Solid, "#c98a4b", "#7a4a22", "#e8b27a", 0.0, 0.0, Some("#f08a2c")),
        named("jade", "Jade", Swirl, "#b8f5d2", "#0f9d58", "#e0ffe9", 0.7, 0.05, Some("#14c06c")),
        named("volt", "Volt", Neon, "#1b1530", "#00f0ff", "#ff2bd6", 0.55, 1.0, Some("#00d8ff")),
        named("rime", "Rime", Opal, "#f2f8ff", "#9fd8ff", "#f7c6ff", 0.6, 0.15, Some("#7cc4ff")),
        named("ironside", "Ironside", Steelie, "#c9ced6", "#8a929e", "#ffffff", 0.0, 0.0, Some("#8c9bb4")),
        named("nova", "Nova", Galaxy, "#120a2e", "#8b5cff", "#ffd36b", 0.4, 0.8, Some("#8b5cff")),
        named("obsidian", "Obsidian", Onyx, "#0b0b0f", "#ff3d00", "#ffae00", 0.15, 1.0, Some("#ff3d00")),
        // The 13 targets ("mibs"): classic clear glass with a coloured vein.
        named("mib", "Mib", Catseye, "#f4f7fb", "#4dd2ff", "#ffffff", 0.92, 0.0, Some("#4dd2ff")),
    ]
}

/// `MARBLES[id]`.
pub fn named_marble(id: &str) -> Option<MarbleLook> {
    marbles().into_iter().find(|m| m.id == id)
}

/// The 13 targets: a bag of strongly coloured glass, spread round the colour wheel.
pub fn mib_looks() -> Vec<MarbleLook> {
    use Pattern::*;
    vec![
        named("mib-a", "Mib", Catseye, "#1f6fe0", "#ffe14d", "#ffffff", 0.34, 0.25, None),
        named("mib-b", "Mib", Catseye, "#e8401a", "#ffffff", "#ffd23f", 0.32, 0.25, None),
        // Deep emerald, darker than any lawn or felt, so it still stands off green ground.
        named("mib-c", "Mib", Catseye, "#06582e", "#ffffff", "#c2ff7a", 0.3, 0.2, None),
        named("mib-d", "Mib", Swirl, "#7b3ff0", "#ffd23f", "#ff7ad9", 0.34, 0.25, None),
        named("mib-e", "Mib", Swirl, "#f0b400", "#c41f2f", "#ffffff", 0.3, 0.25, None),
        named("mib-f", "Mib", Catseye, "#009fb3", "#ff3d7f", "#ffffff", 0.34, 0.25, None),
        named("mib-g", "Mib", Swirl, "#e0215f", "#ffffff", "#ffe14d", 0.34, 0.25, None),
        named("mib-h", "Mib", Onionskin, "#f06a00", "#1f5fbf", "#ffffff", 0.3, 0.2, None),
    ]
}

/// The look of a generated collectible id ("g" + seed, or "c" + tier + "-" + uid).
pub fn collectible_look(id: &str) -> Option<MarbleLook> {
    let c = collectible_from_id(id)?;
    Some(MarbleLook { wear: Some(c.float), shiny: Some(c.shiny), ..marble_look(&c.marble) })
}

/// Any marble by id: the named ones, then `extra` (the TS `NAMED_EXTRA`), then a generated
/// collectible rebuilt from its id; anything else is Ember.
pub fn look_for_with(id: Option<&str>, extra: impl Fn(&str) -> Option<MarbleLook>) -> MarbleLook {
    if let Some(id) = id.filter(|s| !s.is_empty()) {
        if let Some(m) = named_marble(id) {
            return m;
        }
        if let Some(m) = extra(id) {
            return m;
        }
        if is_collectible_id(id) {
            if let Some(m) = collectible_look(id) {
                return m;
            }
        }
    }
    named_marble("ember").expect("ember exists")
}

/// `look_for_with` without the extra named marbles.
pub fn look_for(id: Option<&str>) -> MarbleLook {
    look_for_with(id, |_| None)
}
