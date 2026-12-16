//! What a renderer needs to draw a marble (packages/marble-forge/src/look.ts). Purely cosmetic.

use serde::{Deserialize, Serialize};

use super::generate::{Effect, Finish, MarbleShape, Pattern};

/// `MarbleCore` is the same set of names as the generator's `Pattern`.
pub type MarbleCore = Pattern;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarbleLook {
    pub id: String,
    pub name: String,
    pub core: MarbleCore,
    /// Glass/body colour.
    pub base: String,
    /// Inner feature colours.
    pub accent: String,
    pub accent2: String,
    /// 0 = opaque, 1 = clear glass.
    pub clarity: f64,
    /// Emissive glow for inner features (0..1).
    pub glow: f64,
    /// A vivid colour that stands for this marble in the interface and the in-match cues.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<String>,
    /// Generated collectibles: the glass finish and glitter flecks 0..1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<Finish>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sparkle: Option<f64>,
    /// Collectibles: wear float 0..1 (scratches, scuffs, chips) and the Shiny sheen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wear: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shiny: Option<bool>,
    /// Surface flaws from the furnace (flaws.rs): on unless false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flaws: Option<bool>,
    /// The glass body, milk and clouds (body.rs): on unless false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<bool>,
    /// Generated marbles: a phenomenon inside the glass, its colour, and the interior's shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<Effect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<MarbleShape>,
}

impl MarbleLook {
    /// A plain look with only the required fields (the named marbles' shape).
    #[allow(clippy::too_many_arguments)]
    pub fn plain(id: &str, name: &str, core: MarbleCore, base: &str, accent: &str, accent2: &str, clarity: f64, glow: f64) -> Self {
        MarbleLook {
            id: id.into(),
            name: name.into(),
            core,
            base: base.into(),
            accent: accent.into(),
            accent2: accent2.into(),
            clarity,
            glow,
            ui: None,
            finish: None,
            sparkle: None,
            wear: None,
            shiny: None,
            flaws: None,
            body: None,
            effect: None,
            effect_color: None,
            shape: None,
        }
    }
}
