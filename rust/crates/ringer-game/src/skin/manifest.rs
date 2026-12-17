//! The skin manifest (`assets/skin/skin.json`, written by `scripts/ui-skin/build.py`) and the
//! embedded atlases. Everything is compiled in (`include_bytes!`), like the fonts: no asset
//! paths to stage on the web, and the hit mask is on the CPU from the first frame.

use std::collections::BTreeMap;

use serde::Deserialize;

pub const MANIFEST_JSON: &str = include_str!("../../assets/skin/skin.json");
pub const MASK_PNG: &[u8] = include_bytes!("../../assets/skin/skin_mask.png");
/// (colourway name, atlas PNG), in manifest order.
pub const ATLASES: [(&str, &[u8]); 3] = [
    ("chrome-blue", include_bytes!("../../assets/skin/atlas-chrome-blue.png")),
    ("candy-orange", include_bytes!("../../assets/skin/atlas-candy-orange.png")),
    ("carbon-lime", include_bytes!("../../assets/skin/atlas-carbon-lime.png")),
];

#[derive(Deserialize, Clone, Debug)]
pub struct Manifest {
    pub version: u32,
    pub generator: String,
    pub supersample: u32,
    /// Width, height of every atlas (all colourways share one layout).
    pub atlas_size: [u32; 2],
    pub colourways: Vec<Colourway>,
    pub pieces: BTreeMap<String, Piece>,
    pub font: FontSpec,
    /// The coverage mask's file name (same layout as the atlases).
    pub mask: String,
}

/// One drawn piece. Sizes are logical pixels (the skin draws 1:1 at UI scale 1).
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Piece {
    /// x, y, w, h in the atlas.
    pub rect: [u32; 4],
    /// 9-slice insets left, top, right, bottom; `None` = the whole piece stretches.
    pub slice: Option<[f32; 4]>,
    /// The face (content and focus) area: insets left, top, right, bottom.
    pub face: [f32; 4],
    /// Smallest sensible node size.
    pub min: [f32; 2],
    /// Cursor hot spot.
    #[serde(default)]
    pub hotspot: Option<[f32; 2]>,
}

impl Piece {
    pub fn size(&self) -> (f32, f32) {
        (self.rect[2] as f32, self.rect[3] as f32)
    }
}

#[derive(Deserialize, Clone, Debug)]
pub struct Colourway {
    pub name: String,
    pub atlas: String,
    pub lcd: String,
    pub lcd_bg: String,
    pub accent: String,
    pub accent2: String,
    pub text: String,
    pub text_dark: String,
    pub led: String,
    pub glass: String,
}

/// The dot-matrix LCD font: `count` glyphs from char `first`, `cols` per row, in the `piece`.
#[derive(Deserialize, Clone, Debug)]
pub struct FontSpec {
    pub piece: String,
    pub first: u32,
    pub count: u32,
    pub cols: u32,
    pub cell: [u32; 2],
    pub dots: [u32; 2],
    pub pitch: u32,
}

impl Manifest {
    pub fn parse(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
    pub fn embedded() -> Self {
        Self::parse(MANIFEST_JSON).expect("assets/skin/skin.json")
    }
    pub fn piece(&self, name: &str) -> Option<&Piece> {
        self.pieces.get(name)
    }
    /// Atlas rect (x, y, w, h) of a character's glyph (lowercase shows as uppercase; anything
    /// outside the font shows as a space).
    pub fn glyph(&self, ch: char) -> [u32; 4] {
        let f = &self.font;
        let base = &self.pieces[&f.piece].rect;
        let c = ch.to_ascii_uppercase() as u32;
        let k = if c >= f.first && c < f.first + f.count { c - f.first } else { 0 };
        [base[0] + (k % f.cols) * f.cell[0], base[1] + (k / f.cols) * f.cell[1], f.cell[0], f.cell[1]]
    }
    pub fn colourway_index(&self, name: &str) -> Option<usize> {
        self.colourways.iter().position(|c| c.name == name)
    }
}

/// "#rrggbb" to sRGB bytes.
pub fn hex_rgb(s: &str) -> [u8; 3] {
    let h = s.trim_start_matches('#');
    let v = u32::from_str_radix(h, 16).unwrap_or(0xffffff);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}
