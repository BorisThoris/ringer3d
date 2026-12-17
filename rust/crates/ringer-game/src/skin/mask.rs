//! Alpha-mask hit testing for irregular pieces. Bevy 0.20's picking (`bevy_picking`) only
//! offers rectangle hits for UI nodes, and this crate leaves picking out anyway, so the skin
//! keeps the generator's body coverage (`skin_mask.png`, no shadow or glow) as bytes and tests a
//! point against it, mapping the point back through the same 9-slice the renderer uses.

use bevy::{
    asset::RenderAssetUsages,
    image::{CompressedImageFormats, Image, ImageSampler, ImageType},
    math::Vec2,
};

use super::manifest::{MASK_PNG, Piece};

/// Body coverage, 0..255, one byte per atlas texel.
#[derive(Clone, Debug)]
pub struct AlphaMask {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

/// Coverage at or above this is "solid" for the pointer.
pub const HIT_THRESHOLD: u8 = 128;

impl AlphaMask {
    /// Decode a PNG (grey or RGBA; the first channel is read).
    pub fn from_png(bytes: &[u8]) -> Result<Self, String> {
        let img = Image::from_buffer(bytes, ImageType::Extension("png"), CompressedImageFormats::NONE, false, ImageSampler::Default, RenderAssetUsages::MAIN_WORLD)
            .map_err(|e| e.to_string())?;
        let (w, h) = (img.width(), img.height());
        let raw = img.data.ok_or("mask has no data")?;
        let bpp = raw.len() / (w as usize * h as usize).max(1);
        if bpp == 0 {
            return Err("mask data too short".into());
        }
        let data = raw.iter().step_by(bpp).copied().collect();
        Ok(Self { w, h, data })
    }
    pub fn embedded() -> Self {
        Self::from_png(MASK_PNG).expect("assets/skin/skin_mask.png")
    }
    pub fn at(&self, x: i64, y: i64) -> u8 {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return 0;
        }
        self.data[(y as u64 * self.w as u64 + x as u64) as usize]
    }
    /// Is `local` (logical px from the node's top-left) on the piece's body, with the piece
    /// drawn into a node of `node` size?
    pub fn hit(&self, piece: &Piece, node: Vec2, local: Vec2) -> bool {
        if local.x < 0.0 || local.y < 0.0 || local.x >= node.x || local.y >= node.y {
            return false;
        }
        let p = node_to_piece(local, node, piece);
        let x = piece.rect[0] as i64 + p.x.floor() as i64;
        let y = piece.rect[1] as i64 + p.y.floor() as i64;
        // Stay inside the piece (its neighbours in the atlas are not ours).
        let inside = p.x >= 0.0 && p.y >= 0.0 && p.x < piece.rect[2] as f32 && p.y < piece.rect[3] as f32;
        inside && self.at(x, y) >= HIT_THRESHOLD
    }
}

/// Map a point in a node back to the piece's own pixels: the inverse of Bevy's
/// `compute_texture_slices` (corners 1:1, scaled down by `min(node/piece, 1)` when the node is
/// smaller than the piece; edges and centre stretched). Unsliced pieces stretch whole.
pub fn node_to_piece(local: Vec2, node: Vec2, piece: &Piece) -> Vec2 {
    let (pw, ph) = piece.size();
    let Some([l, t, r, b]) = piece.slice else {
        return Vec2::new(local.x / node.x.max(1e-3) * pw, local.y / node.y.max(1e-3) * ph);
    };
    let k = (node.x / pw).min(node.y / ph).min(1.0);
    Vec2::new(axis(local.x, node.x, pw, l, r, k), axis(local.y, node.y, ph, t, b, k))
}

fn axis(p: f32, n: f32, s: f32, lo: f32, hi: f32, k: f32) -> f32 {
    let a = lo * k;
    let b = n - hi * k;
    if p < a {
        p / k
    } else if p >= b {
        s - (n - p) / k
    } else {
        let mid = (b - a).max(1e-3);
        lo + (p - a) / mid * (s - lo - hi)
    }
}

/// The inverse of [`node_to_piece`] for one axis-aligned point: where piece pixel `p` lands in a
/// node of size `node` (used to place things on a stretched frame, and by the tests).
pub fn piece_to_node(p: Vec2, node: Vec2, piece: &Piece) -> Vec2 {
    let (pw, ph) = piece.size();
    let Some([l, t, r, b]) = piece.slice else {
        return Vec2::new(p.x / pw * node.x, p.y / ph * node.y);
    };
    let k = (node.x / pw).min(node.y / ph).min(1.0);
    let f = |p: f32, n: f32, s: f32, lo: f32, hi: f32| -> f32 {
        if p < lo {
            p * k
        } else if p >= s - hi {
            n - (s - p) * k
        } else {
            lo * k + (p - lo) / (s - lo - hi).max(1e-3) * (n - (lo + hi) * k)
        }
    };
    Vec2::new(f(p.x, node.x, pw, l, r), f(p.y, node.y, ph, t, b))
}
