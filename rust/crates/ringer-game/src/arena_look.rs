//! The seven fields as the TS game draws them (arenaBuilder.ts, groundArt.ts): each field's
//! painted ground tile, the bank along the edge of play (a desk tray rim, a stone kerb, a grass
//! berm, a dune, a snowbank, a gravel bank, a painted mini-golf rail), the ring line in the
//! field's style (cotton string, chalk, a finger-drawn groove, a skate scratch), the key light
//! and fog, and the scenery standing out past the edge (book stacks, hedges, tufts and shrubs,
//! marram grass and rocks, snowy pines, boulders, a mini-golf windmill, castle and side hole).
//!
//! The field follows `Session.setup.arena`: when it changes, the old field goes and the new one
//! is built once its HDRI has loaded (`assets/<arena>/sky.hdr`; ground tiles and skies are
//! cached per field). Everything is made in code (but the mini-golf scenery: CC0 Kenney models,
//! `kit_model`), in the toon/ink look: flat materials and an
//! inverted-hull ink line on solid things. Not ported: the normal maps of the ground tiles, the
//! drifting mist sprites and the dust/snow particles.

use std::collections::HashMap;

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    pbr::{DistanceFog, FogFalloff},
    prelude::*,
    render::{
        render_resource::{Extent3d, Face, TextureDimension, TextureFormat},
        view::Msaa,
    },
};
use ringer_core::{
    arenas::{RingStyle, arena},
    maps::ArenaId,
    rng::Rng,
    save::Quality,
    world,
};

use crate::field::{FOG_FAR, FOG_NEAR, convert_sky, ground_mesh, hex, lathe, srgb, sun_dir};
use crate::marble::{INK, make_kit};
use crate::session::Session;
use crate::view::{MainCam, SceneAssets, lighting};

/// Everything of the built field (despawned when the field changes).
#[derive(Component)]
pub struct FieldEntity;

/// A turning part (the windmill's sails): radians per second about its local Z.
#[derive(Component)]
pub struct Spin(pub f32);

/// The field's key light.
#[derive(Component)]
pub struct FieldSun;

/// The field build; the view's systems run after it.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct FieldSet;

#[derive(Resource, Default)]
pub struct FieldBuild {
    pub built: Option<ArenaId>,
    pending: Option<(ArenaId, Handle<Image>)>,
    skies: HashMap<ArenaId, (Handle<Image>, Vec3, Vec3)>,
    grounds: HashMap<(ArenaId, u32), Handle<Image>>,
    /// The field shows a low-res placeholder ground: (arena, full size, its ground material).
    awaiting: Option<(ArenaId, u32, Handle<StandardMaterial>)>,
    ver: u32,
}

impl FieldBuild {
    /// Whether the field already has this ground tile on the GPU.
    pub fn has_ground(&self, id: ArenaId, size: u32) -> bool {
        self.grounds.contains_key(&(id, size))
    }
    /// The full ground tile the showing field waits for (it shows a placeholder meanwhile).
    pub fn awaiting(&self) -> Option<(ArenaId, u32)> {
        self.awaiting.as_ref().map(|a| (a.0, a.1))
    }
}

/// The placeholder ground a field shows until its full tile is painted (a few ms to paint).
pub const PLACEHOLDER_SIZE: u32 = 128;

/// The render quality the field is built at (from the settings; Low drops shadows and MSAA
/// and paints smaller ground tiles).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct FieldQuality(pub Quality);

impl Default for FieldQuality {
    fn default() -> Self {
        FieldQuality(Quality::High)
    }
}

pub struct ArenaLookPlugin;

impl Plugin for ArenaLookPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FieldBuild>()
            .init_resource::<FieldQuality>()
            .add_systems(Update, (apply_quality, ensure_field).chain().in_set(FieldSet).after(crate::session::SessionSet))
            .add_systems(Update, spin)
            .add_plugins(crate::field_paint::FieldPaintPlugin);
    }
}

/// MSAA for the field: off at Low quality, else the graphics preset's (a Deck 2x, desktop 4x).
fn field_msaa(low: bool, deck: Option<&crate::controls::DeckProfile>) -> Msaa {
    match (low, deck.map(|d| d.preset.msaa()).unwrap_or(4)) {
        (true, _) => Msaa::Off,
        (false, n) if n >= 4 => Msaa::Sample4,
        _ => Msaa::Sample2,
    }
}

/// The ground tile's size at a quality (Low paints smaller tiles).
pub fn ground_size(q: Quality) -> u32 {
    // Pixel-art tiles: chunky texels, the same art at every quality.
    let _ = q;
    128
}

/// 2x2 checker for the one band where two shades meet: everywhere else a texel takes its nearest
/// shade flat, so the tile reads as a few hand-placed colours, not a halftone screen.
const CHECKER: [[bool; 2]; 2] = [[false, true], [true, false]];
/// Half-width of that band in shade steps (0.5 would dither everything).
const DITHER_BAND: f32 = 0.12;

/// Each field's pixel-art ramp, dark to light: the few shades a pixel artist would pick.
pub fn ramp(id: ArenaId) -> &'static [u32] {
    match id {
        // Hue-shifted like a pixel artist's ramp: cool darks, warm lights, each field its own hue.
        ArenaId::Desk => &[0x4a2418, 0x6e3a22, 0x8f522d, 0xb06c3a, 0xcf8b4e],
        ArenaId::Culdesac => &[0x4c5060, 0x666a7b, 0x828493, 0x9e9ea6, 0xbebab3],
        ArenaId::Grass => &[0x1f6e3c, 0x2e8c3c, 0x42a83f, 0x5fc246, 0x8bd957],
        ArenaId::Sand => &[0xc08a52, 0xd6a364, 0xe5ba78, 0xf0cf90, 0xf9e4b0],
        ArenaId::Ice => &[0x1f4f86, 0x2c6ba8, 0x4a8fca, 0x79b6e2, 0xb2dbf3, 0xe8f7ff],
        ArenaId::Gravel => &[0x645d6a, 0x80787f, 0x9b928a, 0xb5aa98, 0xd1c5af],
        ArenaId::Minigolf => &[0x15843a, 0x1e9e46, 0x2ab853, 0x46cd66],
    }
}

fn lum(c: Vec3) -> f32 {
    0.299 * c.x + 0.587 * c.y + 0.114 * c.z
}

/// A painted texel redrawn in the field's ramp: its brightness picks the nearest shade (a checker
/// only right at a shade boundary), so the tile reads as hand-placed pixels in a few colours.
pub fn in_ramp(id: ArenaId, c: Vec3, x: u32, y: u32) -> [u8; 3] {
    let r = ramp(id);
    let ls: Vec<f32> = r.iter().map(|h| lum(c3(*h))).collect();
    in_ramp_over(id, c, x, y, (ls[0], ls[ls.len() - 1]))
}

/// The painted tile's brightness range (2nd to 98th percentile of a 64x64 sample), so the
/// painter's few-percent variations spread over the whole ramp: every shade gets used, the
/// motifs (mowing stripes, planks, slabs) read as bold blocks of colour.
pub fn paint_range(id: ArenaId) -> (f32, f32) {
    const N: u32 = 64;
    let mut l: Vec<f32> = (0..N * N).map(|k| lum(paint(id, (k % N) as f32 / N as f32, (k / N) as f32 / N as f32))).collect();
    l.sort_by(|a, b| a.total_cmp(b));
    let (lo, hi) = (l[(l.len() as f32 * 0.02) as usize], l[(l.len() as f32 * 0.98) as usize]);
    let k = (hi - lo) * ramp_slack(id);
    (lo - k, hi + k)
}

/// in_ramp with the brightness range `(lo, hi)` that maps onto the ramp's ends.
pub fn in_ramp_over(id: ArenaId, c: Vec3, x: u32, y: u32, (lo, hi): (f32, f32)) -> [u8; 3] {
    let r = ramp(id);
    let l = lum(c);
    let t = ((l - lo) / (hi - lo).max(1.0)).clamp(0.0, 1.0) * (r.len() - 1) as f32;
    let f = t.fract();
    let up = if (f - 0.5).abs() < DITHER_BAND { CHECKER[(y % 2) as usize][(x % 2) as usize] } else { f >= 0.5 };
    let i = (t.floor() + if up { 1.0 } else { 0.0 }).min((r.len() - 1) as f32) as usize;
    let h = r[i];
    [(h >> 16) as u8, (h >> 8) as u8, h as u8]
}

/// The props' and bank's shared pixel-art detail: 16x16 texels in three close shades laid in
/// clumps, multiplied into each surface's colour (nearest-sampled, so the texels stay crisp while
/// the shapes stay smooth).
pub fn pixel_detail() -> Image {
    const N: u32 = DETAIL_SIZE;
    let data = detail_texels();
    let mut img = Image::new(Extent3d { width: N, height: N, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        ..default()
    });
    img
}

/// pixel_detail with a mip chain (finish_ground's: crisp up close, calm far away), for views that
/// see the detail from a long way off (the race's mountains).
pub fn pixel_detail_mipped() -> Image {
    finish_ground(detail_texels(), DETAIL_SIZE)
}

/// The detail tile's side in texels.
pub const DETAIL_SIZE: u32 = 16;

/// The detail tile's RGBA texels.
fn detail_texels() -> Vec<u8> {
    const N: u32 = DETAIL_SIZE;
    let mut data = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let n = fbm(x as f32 / N as f32, y as f32 / N as f32, 4, 2, 91);
            let s: u8 = if n < DETAIL_DARK { 196 } else if n < DETAIL_MID { 226 } else { 255 };
            data.extend_from_slice(&[s, s, s, 255]);
        }
    }
    data
}

/// pixel_detail's shade thresholds on its noise (below DARK: darkest, below MID: middle).
pub const DETAIL_DARK: f32 = 0.42;
pub const DETAIL_MID: f32 = 0.53;

/// groundArt.ts recipes: tile size (world units) and roughness.
pub fn ground_recipe(id: ArenaId) -> (f32, f32) {
    match id {
        ArenaId::Desk => (12.0, 0.65),
        ArenaId::Culdesac => (12.0, 0.95),
        ArenaId::Grass => (10.0, 0.95),
        ArenaId::Sand => (12.0, 0.98),
        ArenaId::Ice => (16.0, 0.45),
        ArenaId::Gravel => (3.0, 0.92),
        ArenaId::Minigolf => (4.0, 0.92),
    }
}

/// arenaBuilder.ts BANK: lathe profile (radius offset from the boundary, height), colour.
pub fn bank(id: ArenaId) -> (&'static [(f32, f32)], u32, f32) {
    match id {
        ArenaId::Desk => (&[(-0.1, 0.0), (-0.1, 0.4), (0.05, 0.55), (0.55, 0.55), (0.7, 0.4), (0.7, 0.0)], 0x8a5634, 0.6),
        ArenaId::Culdesac => (&[(0.0, 0.0), (0.0, 0.58), (0.08, 0.68), (1.35, 0.7), (1.5, 0.6), (1.5, 0.0)], 0xc9c3b8, 0.9),
        ArenaId::Grass => (&[(-0.2, 0.0), (0.6, 0.35), (1.6, 0.55), (3.0, 0.2), (3.8, 0.0)], 0x4f9a37, 0.95),
        ArenaId::Sand => (&[(-0.3, 0.0), (0.8, 0.55), (2.0, 0.75), (3.4, 0.3), (4.2, 0.0)], 0xd6b67f, 0.95),
        ArenaId::Ice => (&[(-0.3, 0.0), (0.4, 0.6), (1.6, 1.05), (3.0, 0.6), (4.0, 0.0)], 0xf4f8fc, 0.7),
        ArenaId::Gravel => (&[(-0.2, 0.0), (0.6, 0.5), (1.8, 0.7), (3.2, 0.25), (4.0, 0.0)], 0xa39a8f, 0.95),
        ArenaId::Minigolf => (&[(0.0, 0.0), (0.0, 0.55), (0.06, 0.62), (0.42, 0.62), (0.48, 0.55), (0.48, 0.0)], 0xf6f2e8, 0.5),
    }
}

// ---- groundArt.ts painters (colour only) -----------------------------------------------------

fn h(x: i32, y: i32, seed: i32) -> f32 {
    let mut v = x.wrapping_mul(374761393).wrapping_add(y.wrapping_mul(668265263)).wrapping_add(seed.wrapping_mul(1442695041));
    v = (v ^ ((v as u32) >> 13) as i32).wrapping_mul(1274126177);
    v ^= ((v as u32) >> 16) as i32;
    (v as u32) as f32 / 4294967296.0
}
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}
fn modi(a: i32, n: i32) -> i32 {
    ((a % n) + n) % n
}
fn modf(a: f32, n: f32) -> f32 {
    ((a % n) + n) % n
}
fn vn2(u: f32, v: f32, px: i32, py: i32, seed: i32) -> f32 {
    let (x, y) = (u * px as f32, v * py as f32);
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (fade(x - ix as f32), fade(y - iy as f32));
    let (x0, y0, x1, y1) = (modi(ix, px), modi(iy, py), modi(ix + 1, px), modi(iy + 1, py));
    let (a, b, c, d) = (h(x0, y0, seed), h(x1, y0, seed), h(x0, y1, seed), h(x1, y1, seed));
    a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy
}
fn vn(u: f32, v: f32, p: i32, seed: i32) -> f32 {
    vn2(u, v, p, p, seed)
}
fn fbm(u: f32, v: f32, period: i32, octaves: i32, seed: i32) -> f32 {
    let (mut s, mut w, mut norm, mut p) = (0.0, 0.5, 0.0, period);
    for o in 0..octaves {
        s += vn(u, v, p, seed + o * 31) * w;
        norm += w;
        w *= 0.5;
        p *= 2;
    }
    s / norm
}
/// Seamless Worley noise: (d1, d2, id).
fn worley(u: f32, v: f32, cells: i32, seed: i32) -> (f32, f32, f32) {
    let (x, y) = (u * cells as f32, v * cells as f32);
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (mut d1, mut d2, mut id) = (9.0f32, 9.0f32, 0.0f32);
    for j in -1..=1 {
        for i in -1..=1 {
            let (cx, cy) = (ix + i, iy + j);
            let (wx, wy) = (modi(cx, cells), modi(cy, cells));
            let px = cx as f32 + 0.15 + h(wx, wy, seed) * 0.7;
            let py = cy as f32 + 0.15 + h(wx, wy, seed + 7) * 0.7;
            let d = (px - x).hypot(py - y);
            if d < d1 {
                d2 = d1;
                d1 = d;
                id = h(wx, wy, seed + 13);
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    (d1, d2, id)
}
fn smooth(a: f32, b: f32, t: f32) -> f32 {
    let k = ((t - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}
fn c3(hx: u32) -> Vec3 {
    Vec3::new((hx >> 16 & 255) as f32, (hx >> 8 & 255) as f32, (hx & 255) as f32)
}

/// One texel of a field's tile (sRGB 0..255): the painted motif with the field's photo detail
/// multiplied in.
pub fn paint(id: ArenaId, u: f32, v: f32) -> Vec3 {
    let c = paint_motif(id, u, v);
    match photo_detail(id) {
        Some((map, weight)) => {
            let n = PHOTO_SIZE as f32;
            let (x, y) = ((modf(u, 1.0) * n) as usize % PHOTO_SIZE, (modf(v, 1.0) * n) as usize % PHOTO_SIZE);
            let s = map[y * PHOTO_SIZE + x] as f32 / 255.0;
            c * (1.0 + weight * (s - 0.5))
        }
        None => c,
    }
}

/// The photo detail maps' side (scripts/ground-photos/bake.py), the ground tile's.
const PHOTO_SIZE: usize = 128;

/// A field's photo detail (CC0 photos baked by scripts/ground-photos/bake.py; sources in
/// assets/ground/SOURCES.md) and how strongly it shows: cracks, grain, crackle and pebbles a
/// script would not draw.
pub fn photo_detail(id: ArenaId) -> Option<(&'static [u8], f32)> {
    match id {
        ArenaId::Desk => Some((include_bytes!("../assets/ground/desk.lum"), 0.18)), // a hint of grain: more turns the planks to noise
        ArenaId::Culdesac => Some((include_bytes!("../assets/ground/culdesac.lum"), 0.3)),
        ArenaId::Sand => Some((include_bytes!("../assets/ground/sand.lum"), 0.45)),
        ArenaId::Ice => Some((include_bytes!("../assets/ground/ice.lum"), 0.5)),
        // Their photos shrink to fine static at this size: the painted clumps read better.
        ArenaId::Grass | ArenaId::Gravel | ArenaId::Minigolf => None,
    }
}

/// The painted motif alone (planks, slabs, stripes, cells), sRGB 0..255.
fn paint_motif(id: ArenaId, u: f32, v: f32) -> Vec3 {
    use std::f32::consts::{PI, TAU};
    match id {
        ArenaId::Desk => {
            // Planks: DESK_PLANKS boards across the tile, each its own tone, a dark seam between
            // them and a staggered butt joint, slow grain bands and the odd knot.
            let pv = v * DESK_PLANKS;
            let board = pv.floor();
            let across = pv - board;
            let shift = h(board as i32, 0, 21);
            let pu = modf(u + shift, 1.0);
            let tone = h(board as i32, (u + shift).floor() as i32, 22);
            let warp = fbm(u, v, 2, 3, 1) * 0.6;
            let grain = 0.5 + 0.5 * ((across + warp) * TAU * 2.0 + fbm(u, v, 4, 3, 5) * 3.0).sin();
            let (kd, _, _) = worley(u, v, 3, 23);
            let knot = 1.0 - smooth(0.02, 0.05, kd);
            let seam = 1.0 - smooth(0.0, 0.035, across.min(1.0 - across));
            let joint = 1.0 - smooth(0.0, 0.006, pu.min(1.0 - pu));
            let wood = c3(0x7a5034).lerp(c3(0xa5713f), tone * 0.55 + grain * 0.45);
            wood * (1.0 - 0.35 * knot) * (1.0 - 0.6 * seam.max(joint))
        }
        ArenaId::Culdesac => {
            let blot = fbm(u, v, 4, 4, 2);
            let grit = vn(u, v, 220, 3);
            let fleck = if grit > 0.86 { 0.88 } else if grit < 0.1 { 1.06 } else { 1.0 };
            let ju = modf(u - 0.25, 0.5).min(0.5 - modf(u - 0.25, 0.5));
            let jv = modf(v - 0.25, 0.5).min(0.5 - modf(v - 0.25, 0.5));
            let joint = 1.0 - smooth(0.002, 0.007, ju.min(jv));
            c3(0x8f8a82).lerp(c3(0xa09a91), blot) * (fleck * (1.0 - joint * 0.35))
        }
        ArenaId::Grass => {
            let stripe = smooth(0.42, 0.58, (v * PI * 2.0).sin().abs());
            let blades = vn2(u, v, 260, 65, 4) * 0.6 + vn(u, v, 140, 5) * 0.4;
            let clover = smooth(0.62, 0.72, fbm(u, v, 5, 3, 6));
            let c = c3(0x4f9a37).lerp(c3(0x67b545), stripe).lerp(c3(0x3f8a35), clover * 0.5);
            c * (0.9 + blades * 0.18)
        }
        ArenaId::Sand => {
            let warp = fbm(u, v, 3, 3, 7) * 0.12;
            let ripple = 0.5 + 0.5 * ((v + warp + fbm(u, v, 6, 2, 8) * 0.03) * TAU * 12.0).sin();
            let grains = vn(u, v, 300, 9);
            let blot = fbm(u, v, 3, 3, 10);
            c3(0xcfae78).lerp(c3(0xdcbd87), blot) * (0.95 + ripple * 0.05 + (grains - 0.5) * 0.04)
        }
        ArenaId::Ice => {
            let depth = fbm(u, v, 3, 4, 11);
            let wu = u + (fbm(u, v, 4, 3, 18) - 0.5) * 0.08;
            let wv = v + (fbm(u, v, 4, 3, 19) - 0.5) * 0.08;
            let (d1, d2, _) = worley(modf(wu, 1.0), modf(wv, 1.0), 4, 12);
            let crack = (1.0 - smooth(0.003, 0.011, d2 - d1)) * smooth(0.35, 0.6, fbm(u, v, 5, 2, 20));
            let hair = 1.0 - smooth(0.002, 0.006, (fbm(u, v, 9, 3, 13) - 0.5).abs());
            let frost = smooth(0.7, 0.84, fbm(u, v, 6, 4, 14));
            c3(0x2b5f7c).lerp(c3(0x3a7896), depth).lerp(c3(0xcfe7f2), (crack * 0.55).max(hair * 0.18)).lerp(c3(0xa9cfe0), frost * 0.3)
        }
        ArenaId::Gravel => {
            let (d1, d2, id) = worley(u, v, 34, 15);
            let dome = smooth(0.0, 0.45, d2 - d1);
            let tones = [0x8a8178, 0x938676, 0x7f786f, 0x9a8d7c, 0x857a6e];
            c3(tones[((id * 5.0) as usize).min(4)]) * (0.86 + dome * 0.16)
        }
        ArenaId::Minigolf => {
            let fibre = vn(u, v, 280, 16) * 0.6 + vn(u, v, 120, 17) * 0.4;
            let roller = 0.5 + 0.5 * (v * PI * 2.0 * 4.0).sin();
            c3(0x37b04f) * (0.92 + fibre * 0.12 + roller * 0.03)
        }
    }
}

/// A field's ground tile as an sRGB texture with a full mip chain.
pub fn ground_texture(id: ArenaId, size: u32) -> Image {
    let mut level = vec![0u8; (size * size * 4) as usize];
    paint_rows(id, size, 0..size, &mut level);
    finish_ground(level, size)
}

/// Paint rows `rows` of a field's `size`² ground tile into `level` (RGBA8, the whole tile).
pub fn paint_rows(id: ArenaId, size: u32, rows: std::ops::Range<u32>, level: &mut [u8]) {
    let range = paint_range(id);
    for y in rows {
        for x in 0..size {
            let c = paint(id, x as f32 / size as f32, y as f32 / size as f32);
            let i = ((y * size + x) * 4) as usize;
            let [r, g, b] = in_ramp_over(id, c, x, y, range);
            level[i] = r;
            level[i + 1] = g;
            level[i + 2] = b;
            level[i + 3] = 255;
        }
    }
}

/// A painted level 0 as the ground texture: mip chain, repeat sampler.
pub fn finish_ground(level: Vec<u8>, size: u32) -> Image {
    let mut data = level.clone();
    let (mut prev, mut s, mut mips) = (level, size, 1);
    while s > 1 {
        let n = s / 2;
        let mut next = vec![0u8; (n * n * 4) as usize];
        for y in 0..n {
            for x in 0..n {
                for ch in 0..4 {
                    let at = |xx: u32, yy: u32| prev[((yy * s + xx) * 4 + ch) as usize] as u32;
                    let sum = at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1);
                    next[((y * n + x) * 4 + ch) as usize] = ((sum + 2) / 4) as u8;
                }
            }
        }
        data.extend_from_slice(&next);
        prev = next;
        s = n;
        mips += 1;
    }
    let mut img = Image::new(Extent3d { width: size, height: size, depth_or_array_layers: 1 }, TextureDimension::D2, data[..(size * size * 4) as usize].to_vec(), TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    // Level 0 first (Image::new checks its size), then the whole chain.
    img.data = Some(data);
    img.texture_descriptor.mip_level_count = mips;
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        // Crisp texels up close (pixel art); smooth mips keep the distance calm.
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 1,
        ..default()
    });
    img
}

/// Each field's wear (where play happens) and marks (one-off stains, wet or frosted spots), as
/// multipliers on the ground's colour.
fn floor_tints(id: ArenaId) -> (Vec3, Vec3) {
    match id {
        ArenaId::Desk => (Vec3::new(1.1, 1.05, 0.97), Vec3::new(0.72, 0.66, 0.6)),
        ArenaId::Culdesac => (Vec3::new(0.8, 0.8, 0.86), Vec3::new(0.6, 0.6, 0.66)),
        ArenaId::Grass => (Vec3::new(1.12, 0.94, 0.68), Vec3::new(0.78, 0.92, 0.76)),
        ArenaId::Sand => (Vec3::new(0.9, 0.85, 0.78), Vec3::new(0.8, 0.77, 0.74)),
        ArenaId::Ice => (Vec3::new(1.18, 1.16, 1.1), Vec3::new(0.74, 0.8, 0.95)),
        ArenaId::Gravel => (Vec3::new(0.88, 0.86, 0.84), Vec3::new(0.78, 0.76, 0.74)),
        ArenaId::Minigolf => (Vec3::new(1.06, 1.05, 0.9), Vec3::new(0.86, 0.92, 0.86)),
    }
}

/// The floor's colour across the whole field, so it never reads as one tile repeated: broad
/// patches of light and shade (noise ten to thirty units across, from a period far wider than
/// the visible floor), wear in the middle and along the ring where play happens, and a few
/// one-off marks placed per field. Stored as vertex colours (multiplied into the tiled pixel art).
pub fn floor_variation(id: ArenaId, mesh: &mut Mesh) {
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { return };
    let (wear_tint, mark_tint) = floor_tints(id);
    let seed = id as i32 * 31 + 5;
    let mut rng = Rng::new(seed as u32 * 7919 + 3);
    let ring = world::RING_RADIUS as f32;
    let marks: Vec<(Vec2, f32)> = (0..FLOOR_MARKS)
        .map(|_| {
            let a = rng.range(0.0, std::f64::consts::TAU) as f32;
            let r = rng.range(1.0, world::BOUNDARY_RADIUS - 1.0) as f32;
            (Vec2::new(a.cos(), a.sin()) * r, rng.range(0.5, 1.4) as f32)
        })
        .collect();
    let cols: Vec<[f32; 4]> = pos
        .iter()
        .map(|p| {
            let (x, z) = (p[0], p[2]);
            let (u, v) = (x / FLOOR_SPAN + 0.5, z / FLOOR_SPAN + 0.5);
            let broad = fbm(u, v, 5, 3, seed) - 0.5;
            let fine = fbm(u, v, 14, 2, seed + 1) - 0.5;
            let k = floor_strength(id);
            let hue = (fbm(u, v, 9, 2, seed + 4) - 0.5) * 0.12 * k;
            let mid = fbm(u, v, 40, 2, seed + 5) - 0.5;
            let mut c = Vec3::splat(1.0 + (broad * 0.32 + fine * 0.26 + mid * 0.22) * k) * Vec3::new(1.0 + hue, 1.0, 1.0 - hue);
            if matches!(id, ArenaId::Grass | ArenaId::Minigolf) {
                // Mown stripes: bands a couple of shooters wide, edges softened, a little wobble.
                let w = x * 0.94 + z * 0.34 + (fbm(u, v, 12, 2, seed + 6) - 0.5) * 1.2;
                let band = (w / MOW_STRIPE * std::f32::consts::PI).sin();
                let depth = if id == ArenaId::Minigolf { 0.34 } else { 0.16 }; // short turf hides faint stripes
                c *= 1.0 + band.clamp(-0.5, 0.5) * depth;
            }
            let r = (x * x + z * z).sqrt();
            let lumpy = 0.6 + 0.8 * fbm(u, v, 20, 2, seed + 2);
            let wear = ((1.0 - smooth(1.2, 3.2, r)) * 0.7 + (1.0 - smooth(0.25, 1.1, (r - ring).abs())) * 0.45) * lumpy;
            c *= Vec3::ONE.lerp(wear_tint, wear.clamp(0.0, 1.0));
            for (at, size) in &marks {
                let d = (Vec2::new(x, z) - *at).length() / size;
                let m = (1.0 - smooth(0.6, 1.0, d + (fbm(u, v, 24, 2, seed + 3) - 0.5) * 0.5)).clamp(0.0, 1.0);
                c *= Vec3::ONE.lerp(mark_tint, m * 0.8);
            }
            [c.x, c.y, c.z, 1.0]
        })
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, cols);
}

/// How strongly the floor's broad patches show: fine-grained floors (street, gravel, sand, ice)
/// show their tile most, so they get more; the desk's planks already break it up.
fn floor_strength(id: ArenaId) -> f32 {
    match id {
        ArenaId::Desk => 1.0,
        ArenaId::Grass | ArenaId::Minigolf => 1.25,
        _ => 1.5,
    }
}

/// World units across the floor-variation noise (wider than the fog's reach: no repeat in view).
const FLOOR_SPAN: f32 = 140.0;
/// Width of one mown stripe on the grass fields (world units).
const MOW_STRIPE: f32 = 2.2;
/// One-off marks on each field.
const FLOOR_MARKS: usize = 6;

/// Boards across the desk's tile (12 units), a board about 2 shooters wide.
const DESK_PLANKS: f32 = 6.0;

/// The fill light's share of the sun, and its height above the horizon (radians).
pub const FILL_STRENGTH: f32 = 0.4;
pub const FILL_ELEVATION: f32 = 0.6;

/// How far past the painted tile's brightness range the ramp's ends sit, per field (a share of
/// the range on each side): fine-grained painters (gravel, street) keep to the middle shades so
/// they read as texture, not static; bold-motif painters (stripes, planks) use the whole ramp.
fn ramp_slack(id: ArenaId) -> f32 {
    match id {
        ArenaId::Gravel | ArenaId::Culdesac | ArenaId::Minigolf => 0.45,
        ArenaId::Grass => 0.2,
        _ => 0.1,
    }
}

/// The painted ring line's width (world units): a bold line, about a shooter across.
pub const RING_LINE_W: f32 = 0.22;
/// The ink edge showing either side of the ring line, in all.
pub const RING_INK_W: f32 = 0.07;

/// textures.ts ringTexture: a chalk line (dusty, broken edges) or an etched scratch (several
/// thin strokes). White in rgb, coverage in alpha; tiles around the ring (u) across its width (v).
pub fn ring_texture(style: RingStyle) -> Image {
    let (w, hgt) = (256u32, 32u32);
    let mut data = vec![0u8; (w * hgt * 4) as usize];
    for y in 0..hgt {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, (y as f32 + 0.5) / hgt as f32);
            let a = match style {
                RingStyle::Etched => {
                    let mut a: f32 = 0.0;
                    for k in 0..3 {
                        let c = 0.3 + 0.2 * k as f32 + (vn(u, 0.0, 12, 40 + k) - 0.5) * 0.15;
                        a = a.max(1.0 - smooth(0.02, 0.06, (v - c).abs()));
                    }
                    a * (0.6 + 0.4 * vn(u, v, 64, 44))
                }
                _ => {
                    // A painted line in pixels: hard edges, a few worn texels, no halftone.
                    let edge = if (0.06..0.94).contains(&v) { 1.0 } else { 0.0 };
                    edge * if vn2(u, v, 160, 16, 33) > 0.86 { 0.7 } else { 1.0 }
                }
            };
            let i = ((y * w + x) * 4) as usize;
            data[i..i + 4].copy_from_slice(&[255, 255, 255, (a.clamp(0.0, 1.0) * 255.0) as u8]);
        }
    }
    let mut img = Image::new(Extent3d { width: w, height: hgt, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_u: ImageAddressMode::Repeat, mag_filter: ImageFilterMode::Nearest, min_filter: ImageFilterMode::Nearest, ..default() });
    img
}

/// The flat ring line: an annulus at the ring radius, u around (8 repeats), v across.
pub fn ring_mesh(r: f32, width: f32, segments: u32) -> Mesh {
    let mut pos = Vec::new();
    let mut uv = Vec::new();
    let mut idx = Vec::new();
    for s in 0..=segments {
        let a = s as f32 / segments as f32 * std::f32::consts::TAU;
        let (c, si) = (a.cos(), a.sin());
        for (k, rr) in [r - width / 2.0, r + width / 2.0].iter().enumerate() {
            pos.push([rr * c, 0.0, rr * si]);
            uv.push([s as f32 / segments as f32 * 8.0, k as f32]);
        }
    }
    for s in 0..segments {
        let a = s * 2;
        idx.extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]);
    }
    let n = pos.len();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(idx))
}

/// A smooth, slightly lumpy blob (bushes, boulders): an icosphere pushed out along four
/// random directions (arenaBuilder blobGeo).
pub fn blob_mesh(seed: u32, detail: u32) -> Mesh {
    let mut mesh = Sphere::new(1.0).mesh().ico(detail).unwrap_or_else(|_| Sphere::new(1.0).mesh().uv(24, 16));
    let mut r = Rng::new(seed);
    let dirs: Vec<Vec3> = (0..4).map(|_| Vec3::new(r.range(-1.0, 1.0) as f32, r.range(-0.4, 1.0) as f32, r.range(-1.0, 1.0) as f32).normalize_or(Vec3::Y)).collect();
    if let Some(VertexAttributeValues::Float32x3(p)) = mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        for v in p.iter_mut() {
            let vv = Vec3::from_array(*v);
            let mut k = 1.0;
            for d in &dirs {
                k += vv.dot(*d).max(0.0).powi(2) * 0.12;
            }
            *v = (vv * k).to_array();
        }
    }
    mesh.compute_smooth_normals();
    mesh
}

/// Grass tufts: `n` fans of 7 thin four-sided blades, merged into one mesh.
pub fn tufts_mesh(rng: &mut Rng, n: usize, r_min: f32, r_max: f32, height: f32) -> Mesh {
    let mut pos: Vec<[f32; 3]> = Vec::new();
    let mut nor: Vec<[f32; 3]> = Vec::new();
    for _ in 0..n {
        let a = rng.next() as f32 * std::f32::consts::TAU;
        let r = rng.range(r_min as f64, r_max as f64) as f32;
        let (cx, cz) = (a.cos() * r, a.sin() * r);
        for _ in 0..7 {
            let rot = Quat::from_euler(EulerRot::XYZ, rng.range(-0.45, 0.45) as f32, rng.next() as f32 * std::f32::consts::TAU, rng.range(-0.45, 0.45) as f32);
            let hh = height * rng.range(0.6, 1.1) as f32;
            let base = Vec3::new(cx + rng.range(-0.12, 0.12) as f32, 0.0, cz + rng.range(-0.12, 0.12) as f32);
            let tip = base + rot * Vec3::new(0.0, hh, 0.0);
            let corners: Vec<Vec3> = (0..4).map(|k| base + rot * (Quat::from_rotation_y(k as f32 * std::f32::consts::FRAC_PI_2) * Vec3::new(0.05, 0.0, 0.0))).collect();
            for k in 0..4 {
                let (p0, p1) = (corners[k], corners[(k + 1) % 4]);
                let nrm = (p1 - p0).cross(tip - p0).normalize_or(Vec3::Y);
                for p in [p0, tip, p1] {
                    pos.push(p.to_array());
                    nor.push((-nrm).to_array());
                }
            }
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD).with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos).with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
}

/// Spawns a field's parts, inked.
struct Builder<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    meshes: &'a mut Assets<Mesh>,
    mats: &'a mut Assets<StandardMaterial>,
    ink: Handle<StandardMaterial>,
    shadows: bool,
    /// pixel_detail, shared by every textured part.
    detail: Handle<Image>,
}

impl Builder<'_, '_, '_> {
    /// A matte part in pixel-art detail (texels about a box face's size / 16).
    fn matte(&mut self, color: u32, rough: f32) -> Handle<StandardMaterial> {
        self.matte_px(color, rough, 1.0)
    }
    /// As matte, the detail repeated `k` times across the mesh's UVs (blobs and cones wrap one
    /// UV square round their whole surface, so they need more repeats to match box texels).
    fn matte_px(&mut self, color: u32, rough: f32, k: f32) -> Handle<StandardMaterial> {
        self.mats.add(StandardMaterial {
            base_color: srgb(color),
            base_color_texture: Some(self.detail.clone()),
            uv_transform: bevy::math::Affine2::from_scale(Vec2::splat(k)),
            perceptual_roughness: rough,
            reflectance: 0.12,
            ..default()
        })
    }
    /// A plain matte part, for meshes without UVs (grass tufts).
    fn plain(&mut self, color: u32, rough: f32) -> Handle<StandardMaterial> {
        self.mats.add(StandardMaterial { base_color: srgb(color), perceptual_roughness: rough, reflectance: 0.12, ..default() })
    }
    /// A solid part with its ink hull (the mesh scaled out a touch, front faces culled).
    fn part(&mut self, parent: Entity, mesh: Mesh, mat: Handle<StandardMaterial>, tf: Transform, ink: f32) -> Entity {
        let m = self.meshes.add(mesh);
        let mut e = self.commands.spawn((Mesh3d(m.clone()), MeshMaterial3d(mat), tf));
        if !self.shadows {
            e.insert(NotShadowCaster);
        }
        if ink > 0.0 {
            let ink_mat = self.ink.clone();
            e.with_children(|c| {
                c.spawn((Mesh3d(m), MeshMaterial3d(ink_mat), Transform::from_scale(Vec3::splat(1.0 + ink)), NotShadowCaster));
            });
        }
        let id = e.id();
        self.commands.entity(parent).add_child(id);
        id
    }
    /// A group placed at radius r, angle a (arenaBuilder place()).
    fn group(&mut self, r: f32, a: f32, y: f32) -> Entity {
        self.commands.spawn((Transform::from_xyz(a.cos() * r, y, a.sin() * r), Visibility::default(), FieldEntity)).id()
    }
    fn bush(&mut self, rng: &mut Rng, size: f32, colors: &[u32], r: f32, a: f32) {
        let g = self.group(r, a, 0.0);
        let n = 3 + rng.int(2);
        for i in 0..n {
            let mat = self.matte_px(colors[i % colors.len()], 0.95, 3.0);
            let s = size * rng.range(0.55, 0.85) as f32;
            let tf = Transform::from_xyz(rng.range(-0.5, 0.5) as f32 * size, s * 0.6, rng.range(-0.5, 0.5) as f32 * size).with_scale(Vec3::new(s, s * 0.85, s));
            self.part(g, blob_mesh(rng.int(1_000_000) as u32, 2), mat, tf, 0.06);
        }
    }
    fn rock(&mut self, rng: &mut Rng, colors: &[u32], s_min: f64, s_max: f64, sx: f32, sy: f32, sz: f32, yk: f32, r: f32, a: f32) {
        let mat = self.matte_px(colors[rng.int(colors.len())], 0.9, 3.0);
        let mesh = blob_mesh(rng.int(1_000_000) as u32, 3);
        let s = rng.range(s_min, s_max) as f32;
        let g = self.group(r, a, s * yk);
        self.part(g, mesh, mat, Transform::from_scale(Vec3::new(s * sx, s * sy, s * sz)), 0.05);
    }
    /// A group at radius r, angle a, its +Z toward the ring (three's Object3D.lookAt).
    fn facing(&mut self, r: f32, a: f32) -> Entity {
        let g = self.group(r, a, 0.0);
        let mut tf = Transform::from_xyz(a.cos() * r, 0.0, a.sin() * r).looking_at(Vec3::ZERO, Vec3::Y);
        tf.rotate_y(std::f32::consts::PI);
        self.commands.entity(g).insert(tf);
        g
    }
    /// A Minigolf Kit model under `parent`, the pixel detail `k` repeats per model unit. Its
    /// windmill sails turn.
    fn kit(&mut self, parent: Entity, m: crate::kit_model::Minigolf, tf: Transform, k: f32) {
        let holder = self.commands.spawn((tf, Visibility::default())).id();
        self.commands.entity(parent).add_child(holder);
        let mat = self.matte(0xffffff, 0.8);
        for mut part in m.parts(minigolf_turf) {
            let mut at = holder;
            if part.name == "blades" {
                let (lo, hi) = part.bounds();
                let pivot = (lo + hi) / 2.0;
                part.recentre(pivot);
                at = self.commands.spawn((Transform::from_translation(pivot), Visibility::default(), Spin(0.9))).id();
                self.commands.entity(holder).add_child(at);
            }
            self.part(at, part.mesh(k), mat.clone(), Transform::default(), 0.025);
        }
    }
    fn pine(&mut self, h: f32, snow: bool, r: f32, a: f32) {
        let g = self.group(r, a, 0.0);
        let trunk = self.matte(0x6b4a30, 0.9);
        self.part(g, Cylinder::new(h * 0.06, h * 0.3).mesh().resolution(8).build(), trunk, Transform::from_xyz(0.0, h * 0.15, 0.0), 0.08);
        for i in 0..3 {
            let rr = h * (0.32 - i as f32 * 0.07);
            let green = self.matte_px(if i % 2 == 1 { 0x2f6b45 } else { 0x2a5f3e }, 0.9, 2.0);
            self.part(g, Cone { radius: rr, height: h * 0.42 }.mesh().resolution(10).build(), green, Transform::from_xyz(0.0, h * (0.36 + i as f32 * 0.2), 0.0), 0.06);
            if snow {
                let white = self.matte(0xf4f8fc, 0.8);
                self.part(g, Cone { radius: rr * 0.62, height: h * 0.17 }.mesh().resolution(10).build(), white, Transform::from_xyz(0.0, h * (0.48 + i as f32 * 0.2), 0.0), 0.0);
            }
        }
    }
}

/// arenaBuilder around(): evenly spread angles with a little jitter.
fn around(rng: &mut Rng, n: usize, offset: f32) -> Vec<f32> {
    (0..n).map(|i| offset + i as f32 / n as f32 * std::f32::consts::TAU + rng.range(-0.25, 0.25) as f32).collect()
}

/// arenaBuilder SCENERY.
fn scenery(b: &mut Builder, id: ArenaId, rng: &mut Rng, low: bool) {
    let bd = world::BOUNDARY_RADIUS as f32;
    match id {
        ArenaId::Desk => {
            for a in around(rng, 3, 0.4) {
                let g = b.group(bd + rng.range(4.0, 7.0) as f32, a, 0.0);
                let mut y = 0.0;
                for _ in 0..3 {
                    let hh = rng.range(0.45, 0.7) as f32;
                    let (w, d) = (rng.range(2.6, 3.4) as f32, rng.range(1.8, 2.2) as f32);
                    let mat = b.matte([0xa8322d, 0x244c7a, 0x2f6b3a, 0xc99a2e][rng.int(4)], 0.75);
                    let tf = Transform::from_xyz(0.0, y + hh / 2.0, 0.0).with_rotation(Quat::from_rotation_y(rng.range(-0.3, 0.3) as f32));
                    b.part(g, Cuboid::new(w, hh, d).mesh().build(), mat, tf, 0.03);
                    y += hh;
                }
            }
        }
        ArenaId::Culdesac => {
            for a in around(rng, 9, 0.0) {
                let s = rng.range(1.4, 2.2) as f32;
                let r = bd + rng.range(4.0, 7.0) as f32;
                b.bush(rng, s, &[0x3f7f3a, 0x4b8f40, 0x376f33], r, a);
            }
        }
        ArenaId::Grass => {
            let mesh = tufts_mesh(rng, if low { 70 } else { 160 }, bd - 0.2, bd + 3.4, 0.7);
            let mat = b.plain(0x3f8a2e, 0.9);
            let g = b.group(0.0, 0.0, 0.0);
            b.part(g, mesh, mat, Transform::default(), 0.0);
            for a in around(rng, 8, 0.3) {
                let s = rng.range(1.6, 2.4) as f32;
                let r = bd + rng.range(5.0, 8.0) as f32;
                b.bush(rng, s, &[0x3b7d33, 0x4a9140, 0x2f6d2b], r, a);
            }
        }
        ArenaId::Sand => {
            let mesh = tufts_mesh(rng, if low { 40 } else { 90 }, bd + 0.5, bd + 3.6, 0.9);
            let mat = b.plain(0xa8a85a, 0.9);
            let g = b.group(0.0, 0.0, 0.0);
            b.part(g, mesh, mat, Transform::default(), 0.0);
            for a in around(rng, 5, 1.0) {
                let r = bd + rng.range(4.5, 7.5) as f32;
                b.rock(rng, &[0xa89a86, 0x97887a], 0.8, 1.6, 1.3, 0.8, 1.0, 0.3, r, a);
            }
        }
        ArenaId::Ice => {
            for a in around(rng, 10, 0.0) {
                let h = rng.range(4.0, 6.5) as f32;
                let r = bd + rng.range(5.0, 8.5) as f32;
                b.pine(h, true, r, a);
            }
        }
        ArenaId::Gravel => {
            for a in around(rng, 7, 0.5) {
                let r = bd + rng.range(4.5, 7.5) as f32;
                b.rock(rng, &[0x8f877d, 0x7d766d, 0x9c9286], 1.0, 2.0, 1.2, 0.85, 1.1, 0.35, r, a);
            }
        }
        ArenaId::Minigolf => {
            use crate::kit_model::Minigolf as M;
            use std::f32::consts::{FRAC_PI_2, PI};
            let a = rng.range(0.0, std::f64::consts::TAU) as f32;
            // Kenney's windmill (a course tile with the mill on it), its sails toward the ring.
            let g = b.facing(bd + 6.0, a);
            b.kit(g, M::Windmill, Transform::from_rotation(Quat::from_rotation_y(PI)).with_scale(Vec3::splat(3.4)), 1.5);
            let (castle, course) = (a + 2.2, a - 2.1);
            if !low {
                let g = b.facing(bd + 6.5, castle);
                b.kit(g, M::Castle, Transform::from_rotation(Quat::from_rotation_y(PI)).with_scale(Vec3::splat(3.6)), 1.5);
                // A side hole along the rail: tee end, straight, tunnel, straight, cup with its flag.
                let g = b.facing(bd + 5.0, course);
                let s = 1.7;
                let tiles = [(M::End, -FRAC_PI_2), (M::Straight, FRAC_PI_2), (M::TunnelWide, FRAC_PI_2), (M::Straight, FRAC_PI_2), (M::HoleRound, FRAC_PI_2)];
                for (i, (m, yaw)) in tiles.into_iter().enumerate() {
                    b.kit(g, m, Transform::from_xyz((i as f32 - 2.0) * s, 0.0, 0.0).with_rotation(Quat::from_rotation_y(yaw)).with_scale(Vec3::splat(s)), 2.5);
                }
                b.kit(g, M::FlagRed, Transform::from_xyz(2.0 * s, 0.0, 0.0).with_scale(Vec3::splat(s * 1.3)), 2.5);
                // Two clubs dropped on the grass in front of the tee.
                for (m, x, z, yaw) in [(M::ClubRed, -1.6, 1.25, 0.3), (M::ClubBlue, -0.9, 1.45, -0.5)] {
                    let tf = Transform::from_xyz(x * s, 0.07 * s, z * s).with_rotation(Quat::from_rotation_y(yaw) * Quat::from_rotation_z(FRAC_PI_2)).with_scale(Vec3::splat(s));
                    b.kit(g, m, tf, 4.0);
                }
            }
            let clear = |t: f32| [a, castle, course].iter().all(|c| {
                let d = (t - c).rem_euclid(std::f32::consts::TAU);
                d.min(std::f32::consts::TAU - d) > 0.5
            });
            for b2 in around(rng, 9, a + 0.45).into_iter().filter(|t| clear(*t)).take(6) {
                let s = rng.range(1.2, 1.8) as f32;
                let r = bd + rng.range(4.0, 6.5) as f32;
                b.bush(rng, s, &[0x2f8f3c, 0x3aa047], r, b2);
            }
        }
    }
}

/// The Minigolf Kit's colours on the mini-golf field: its mint turf becomes the field's greens.
fn minigolf_turf(c: Vec3) -> Vec3 {
    if c.y > c.x + 0.15 && c.y > c.z + 0.1 { c3(0x2ab853) / 255.0 * (c.y / 0.8) } else { c }
}

/// Build (or rebuild) the field when the session's arena changes.
#[allow(clippy::too_many_arguments)]
fn ensure_field(
    mut commands: Commands,
    mut fb: ResMut<FieldBuild>,
    s: Res<Session>,
    q: Res<FieldQuality>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    kit: Option<Res<crate::marble::MarbleKit>>,
    old: Query<Entity, With<FieldEntity>>,
    mut cams: Query<(Entity, &mut DistanceFog, &mut AmbientLight, &mut Msaa), With<MainCam>>,
    mut stats: ResMut<crate::Stats>,
    mut painter: Option<ResMut<crate::field_paint::GroundPainter>>,
    deck: Option<Res<crate::controls::DeckProfile>>,
) {
    let want = s.setup.arena;
    if fb.built == Some(want) && fb.pending.is_none() {
        return;
    }
    let a = arena(want);
    // Start loading the sky (once per field).
    if fb.pending.as_ref().is_none_or(|p| p.0 != want) {
        if !fb.skies.contains_key(&want) {
            let h: Handle<Image> = assets.load(format!("{}/sky.hdr", a.assets));
            fb.pending = Some((want, h));
        } else {
            fb.pending = Some((want, Handle::default()));
        }
    }
    let Ok((cam, mut fog, mut amb, mut msaa)) = cams.single_mut() else { return };
    if !fb.skies.contains_key(&want) {
        let src = fb.pending.as_ref().map(|p| p.1.clone()).unwrap_or_default();
        let Some(img) = images.get(&src) else { return };
        let Some((sky, up, down)) = convert_sky(img) else {
            error!("ringer: {}/sky.hdr is not Rgba32Float", a.assets);
            fb.pending = None;
            fb.built = Some(want);
            return;
        };
        let h = images.add(sky);
        fb.skies.insert(want, (h, up, down));
    }
    fb.pending = None;
    let t0 = crate::now_ms();
    let (sky, up, down) = fb.skies[&want].clone();
    let low = q.0 == Quality::Low;
    let size = ground_size(q.0);
    // The full tile if it is painted (field_paint.rs paints ahead, the picked field first);
    // else a low-res placeholder now and the full tile swapped in when painted (`swap_in_ground`),
    // so showing a field never stalls a frame on painting a 1024² tile.
    let mut placeholder = false;
    let ground = match fb.grounds.get(&(want, size)) {
        Some(g) => g.clone(),
        None => match painter.as_deref_mut().and_then(|p| p.take(want, size)) {
            Some(img) => {
                let g = images.add(img);
                fb.grounds.insert((want, size), g.clone());
                g
            }
            None if painter.is_some() => {
                placeholder = true;
                images.add(ground_texture(want, PLACEHOLDER_SIZE.min(size)))
            }
            None => {
                let g = images.add(ground_texture(want, size));
                fb.grounds.insert((want, size), g.clone());
                g
            }
        },
    };
    let painted = crate::now_ms() - t0;
    for e in &old {
        commands.entity(e).despawn();
    }
    let kit_ink = match &kit {
        Some(k) => k.ink.clone(),
        None => {
            let k = make_kit(&mut meshes, &mut std_mats, &mut images);
            let ink = k.ink.clone();
            commands.insert_resource(k);
            ink
        }
    };
    let (tile, rough) = ground_recipe(want);
    let lit = lighting(a, up, down, tile);
    let ring_r = world::RING_RADIUS as f32;
    let boundary = world::BOUNDARY_RADIUS as f32;
    let fog_c = srgb(hex(a.fog.0));

    let ground_mat = std_mats.add(StandardMaterial { base_color_texture: Some(ground.clone()), perceptual_roughness: rough, reflectance: 0.15, ..default() });
    fb.awaiting = placeholder.then(|| (want, size, ground_mat.clone()));
    let mut floor = ground_mesh(60.0, 128, 48, tile);
    floor_variation(want, &mut floor);
    commands.spawn((Mesh3d(meshes.add(floor)), MeshMaterial3d(ground_mat), FieldEntity));
    // The ring line: bold, the field's graphic (the Roblox build paints a wide white or yellow
    // line), with an ink edge under it like the title's letters. The lawn gets a painted line,
    // not a string.
    let ring_style = if want == ArenaId::Grass { RingStyle::Chalk } else { a.ring.1 };
    match ring_style {
        RingStyle::String => {
            let string = Color::from(LinearRgba::from(srgb(hex(a.ring.0))) * 0.9);
            commands.spawn((
                Mesh3d(meshes.add(Torus::new(ring_r - 0.07, ring_r + 0.07).mesh().minor_resolution(10).major_resolution(320))),
                MeshMaterial3d(std_mats.add(StandardMaterial { base_color: string, perceptual_roughness: 0.9, reflectance: 0.1, ..default() })),
                Transform::from_xyz(0.0, 0.04, 0.0),
                FieldEntity,
            ));
        }
        style => {
            let w = match style {
                RingStyle::Drawn => 0.3,
                RingStyle::Chalk => RING_LINE_W,
                _ => 0.14,
            };
            commands.spawn((
                Mesh3d(meshes.add(ring_mesh(ring_r, w + RING_INK_W, 256))),
                MeshMaterial3d(std_mats.add(StandardMaterial { base_color: srgb(INK).with_alpha(0.55), alpha_mode: AlphaMode::Blend, unlit: true, ..default() })),
                Transform::from_xyz(0.0, 0.006, 0.0),
                NotShadowCaster,
                FieldEntity,
            ));
            let tex = images.add(ring_texture(if style == RingStyle::Drawn { RingStyle::Chalk } else { style }));
            commands.spawn((
                Mesh3d(meshes.add(ring_mesh(ring_r, w, 256))),
                MeshMaterial3d(std_mats.add(StandardMaterial {
                    base_color: srgb(hex(a.ring.0)).with_alpha(if style == RingStyle::Drawn { 0.95 } else { 1.0 }),
                    base_color_texture: Some(tex),
                    alpha_mode: AlphaMode::Blend,
                    perceptual_roughness: if style == RingStyle::Etched { 0.4 } else { 0.95 },
                    unlit: style == RingStyle::Chalk,
                    ..default()
                })),
                Transform::from_xyz(0.0, 0.008, 0.0),
                NotShadowCaster,
                FieldEntity,
            ));
        }
    }
    // The bank at the edge of play, inked.
    let (profile, color, brough) = bank(want);
    let pts: Vec<(f32, f32)> = profile.iter().map(|&(dr, hh)| (boundary + dr, hh)).collect();
    let detail = images.add(pixel_detail());
    let mut bank_mat = StandardMaterial { base_color: srgb(color), base_color_texture: Some(detail.clone()), perceptual_roughness: brough, reflectance: 0.2, ..default() };
    bank_mat.double_sided = true;
    bank_mat.cull_mode = None;
    commands.spawn((Mesh3d(meshes.add(lathe(&pts, 180))), MeshMaterial3d(std_mats.add(bank_mat)), FieldEntity));
    let ink_bank: Vec<(f32, f32)> = pts.iter().map(|&(r, hh)| (r + if r > boundary + 0.2 { 0.05 } else { -0.05 }, hh + 0.03)).collect();
    commands.spawn((
        Mesh3d(meshes.add(lathe(&ink_bank, 180))),
        MeshMaterial3d(std_mats.add(StandardMaterial { base_color: srgb(INK), unlit: true, cull_mode: Some(Face::Front), ..default() })),
        NotShadowCaster,
        FieldEntity,
    ));
    // The key light: the toon ground takes it at its full band, which a Lambert ground only
    // reaches at N.L = 1, so divide by this field's N.L (the Desk's 0.5 gave the old x2).
    let nl = sun_dir(a).normalize().y.max(0.3);
    commands.spawn((
        DirectionalLight { illuminance: lit.sun_strength / nl, color: srgb(hex(a.sun.0)), shadow_maps_enabled: !low, ..default() },
        Transform::from_translation(sun_dir(a)).looking_at(Vec3::ZERO, Vec3::Y),
        cascades(),
        FieldSun,
        FieldEntity,
    ));
    // A soft fill from the far side of the sun (where the camera mostly looks from), tinted by
    // the sky: the props' shaded faces read as their colours, not as dark silhouettes, the
    // bright toy look of the Roblox build. No shadows.
    let s_dir = sun_dir(a).normalize();
    let flat = Vec2::new(-s_dir.x, -s_dir.z).try_normalize().unwrap_or(Vec2::Y);
    let fill_dir = Vec3::new(flat.x * FILL_ELEVATION.cos(), FILL_ELEVATION.sin(), flat.y * FILL_ELEVATION.cos());
    commands.spawn((
        DirectionalLight { illuminance: lit.sun_strength * FILL_STRENGTH, color: srgb(hex(a.ambient.0)), shadow_maps_enabled: false, ..default() },
        Transform::from_translation(fill_dir).looking_at(Vec3::ZERO, Vec3::Y),
        FieldEntity,
    ));
    let mut rng = Rng::new(a.id.id().len() as u32 * 1013 + 7);
    let mut b = Builder { commands: &mut commands, meshes: &mut meshes, mats: &mut std_mats, ink: kit_ink, shadows: !low, detail };
    scenery(&mut b, want, &mut rng, low);

    fog.color = fog_c;
    fog.falloff = FogFalloff::Linear { start: FOG_NEAR, end: FOG_FAR };
    amb.color = srgb(hex(a.ambient.0));
    let want_msaa = field_msaa(low, deck.as_deref());
    if *msaa != want_msaa {
        *msaa = want_msaa;
    }
    let _ = cam;
    commands.insert_resource(ClearColor(fog_c));
    fb.ver += 1;
    commands.insert_resource(SceneAssets { sky, ground, lit, ver: fb.ver, arena: want });
    fb.built = Some(want);
    let t = crate::now_ms();
    if stats.built_at.is_none() {
        stats.built_at = Some(t);
        stats.built_frame = stats.frame;
        stats.last = t;
    }
    info!(
        "ringer: field {} built ({} quality, ground {} in {:.0} ms, total {:.0} ms)",
        a.name,
        format!("{:?}", q.0).to_lowercase(),
        if placeholder { "placeholder" } else { "tile" },
        painted,
        t - t0
    );
}

/// The full ground tile, once painted, replaces the placeholder the field is showing (the
/// ground material and the marbles' ground reflection for marbles built from now on).
pub fn swap_in_ground(
    mut fb: ResMut<FieldBuild>,
    mut painter: ResMut<crate::field_paint::GroundPainter>,
    mut images: ResMut<Assets<Image>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    scene: Option<ResMut<SceneAssets>>,
) {
    let Some((id, size, mat)) = fb.awaiting.clone() else { return };
    if !painter.is_ready(id, size) {
        return;
    }
    let Some(img) = painter.take(id, size) else { return };
    let h = images.add(img);
    fb.grounds.insert((id, size), h.clone());
    fb.awaiting = None;
    if let Some(mut m) = mats.get_mut(&mat) {
        m.base_color_texture = Some(h.clone());
    }
    if let Some(mut sc) = scene {
        if sc.arena == id {
            sc.ground = h;
        }
    }
    info!("ringer: ground for {} swapped in (full tile)", id.id());
}

fn cascades() -> bevy::light::CascadeShadowConfig {
    crate::view::cascades().build()
}

fn spin(time: Res<Time>, mut q: Query<(&Spin, &mut Transform)>) {
    for (s, mut t) in &mut q {
        t.rotate_local_z(s.0 * time.delta_secs());
    }
}

/// Settings' graphics quality: shadows and MSAA follow at once; the ground tile size on the
/// next field build.
fn apply_quality(
    gs: Option<Res<crate::persist::GameSettings>>,
    mut q: ResMut<FieldQuality>,
    mut suns: Query<&mut DirectionalLight, With<FieldSun>>,
    mut cams: Query<&mut Msaa, With<MainCam>>,
    deck: Option<Res<crate::controls::DeckProfile>>,
) {
    let Some(gs) = gs else { return };
    if gs.s.quality == q.0 {
        return;
    }
    q.0 = gs.s.quality;
    let low = q.0 == Quality::Low;
    for mut l in &mut suns {
        l.shadow_maps_enabled = !low;
    }
    for mut m in &mut cams {
        *m = field_msaa(low, deck.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every field's floor shading varies widely across the floor (broad patches, wear, marks),
    /// so the tiled pixel art never shows as one tile repeated.
    #[test]
    fn floors_do_not_repeat_with_the_tile() {
        for id in ArenaId::ALL {
            let mut m = crate::field::ground_mesh(60.0, 128, 48, ground_recipe(id).0);
            floor_variation(id, &mut m);
            let Some(bevy::mesh::VertexAttributeValues::Float32x4(c)) = m.attribute(Mesh::ATTRIBUTE_COLOR) else { panic!("no floor colours") };
            let lum: Vec<f32> = c.iter().map(|q| q[0] + q[1] + q[2]).collect();
            let (lo, hi) = lum.iter().fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
            assert!(hi - lo > 0.3, "{id:?}: floor shading spans {}", hi - lo);
        }
    }

    /// A ground tile carries its whole mip chain (64 -> 1 is 7 levels).
    #[test]
    fn ground_textures_have_mips() {
        let img = ground_texture(ArenaId::Gravel, 64);
        assert_eq!(img.texture_descriptor.mip_level_count, 7);
        assert_eq!(img.data.as_ref().unwrap().len(), (0..7).map(|l| (64usize >> l).pow(2) * 4).sum::<usize>());
    }

    /// Writes each field's ground tile, 3x3 tiled, to $RINGER_SHEET_DIR (look check, not a gate).
    #[test]
    #[ignore]
    fn dump_ground_sheets() {
        let Ok(dir) = std::env::var("RINGER_SHEET_DIR") else { return };
        for id in [ArenaId::Desk, ArenaId::Culdesac, ArenaId::Grass, ArenaId::Sand, ArenaId::Ice, ArenaId::Gravel, ArenaId::Minigolf] {
            let n = 128u32;
            let mut level = vec![0u8; (n * n * 4) as usize];
            paint_rows(id, n, 0..n, &mut level);
            let mut out = Vec::with_capacity((n * 3 * n * 3 * 3) as usize);
            for y in 0..n * 3 {
                for x in 0..n * 3 {
                    let i = (((y % n) * n + x % n) * 4) as usize;
                    out.extend_from_slice(&level[i..i + 3]);
                }
            }
            let range = paint_range(id);
            let mut motif = Vec::with_capacity(out.len());
            for y in 0..n * 3 {
                for x in 0..n * 3 {
                    motif.extend_from_slice(&in_ramp_over(id, paint_motif(id, (x % n) as f32 / n as f32, (y % n) as f32 / n as f32), x % n, y % n, range));
                }
            }
            std::fs::write(format!("{dir}/{id:?}-motif.ppm"), [format!("P6 {} {} 255\n", n * 3, n * 3).into_bytes(), motif].concat()).unwrap();
            std::fs::write(format!("{dir}/{id:?}.ppm"), [format!("P6 {} {} 255\n", n * 3, n * 3).into_bytes(), out].concat()).unwrap();
        }
    }

    #[test]
    fn photo_details_are_whole_tiles() {
        for id in [ArenaId::Desk, ArenaId::Culdesac, ArenaId::Grass, ArenaId::Sand, ArenaId::Ice, ArenaId::Gravel, ArenaId::Minigolf] {
            if let Some((map, w)) = photo_detail(id) {
                assert_eq!(map.len(), PHOTO_SIZE * PHOTO_SIZE, "{id:?}");
                assert!(w > 0.0 && w < 1.0, "{id:?}");
            }
        }
    }

    /// Every tile is seamless (groundArt's own test): the first column continues the last.
    #[test]
    fn ground_tiles_wrap() {
        for a in ringer_core::arenas::ARENAS {
            let n = ground_size(Quality::High) as f32; // the tile as the game paints it (photo detail is per texel)
            let mut worst = 0.0f32;
            for k in 0..32 {
                let v = k as f32 / 32.0;
                let edge = paint(a.id, (n - 1.0) / n, v);
                let start = paint(a.id, 0.0, v);
                let inner = paint(a.id, (n - 2.0) / n, v);
                // The step across the seam is no bigger than a step inside the tile (+ slack).
                worst = worst.max((edge - start).length() - (edge - inner).length() * 3.0);
            }
            assert!(worst < 40.0, "{} seam step {worst}", a.name);
        }
    }
}
