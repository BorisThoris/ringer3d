//! The HUD's art, drawn by script at start-up: 9-slice panels and buttons and a few icons, in
//! the game's toon/ink look (flat fills, a soft top highlight, a heavy ink line and an offset
//! ink drop shadow). Shapes are signed distance fields, so every edge is anti-aliased.

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

/// marble-forge ink.ts INK.
pub const INK: u32 = 0x17121f;

#[derive(Clone, Copy)]
pub struct Rgba(pub [f32; 4]);

impl Rgba {
    pub fn hex(h: u32) -> Self {
        Rgba([((h >> 16) & 255) as f32 / 255.0, ((h >> 8) & 255) as f32 / 255.0, (h & 255) as f32 / 255.0, 1.0])
    }
    pub fn a(mut self, a: f32) -> Self {
        self.0[3] = a;
        self
    }
    pub fn mix(self, o: Rgba, t: f32) -> Self {
        let mut r = [0.0; 4];
        for (i, v) in r.iter_mut().enumerate() {
            *v = self.0[i] + (o.0[i] - self.0[i]) * t;
        }
        Rgba(r)
    }
}

/// A straight-alpha canvas in sRGB space (as the UI samples Rgba8UnormSrgb).
pub struct Canvas {
    pub w: u32,
    pub h: u32,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    pub fn new(w: u32, h: u32) -> Self {
        Canvas { w, h, px: vec![[0.0; 4]; (w * h) as usize] }
    }

    /// Composite `col(p)` wherever `sdf(p) < 0` (p = pixel centre), anti-aliased over 1 px.
    pub fn fill(&mut self, sdf: impl Fn(Vec2) -> f32, col: impl Fn(Vec2) -> Rgba) {
        for y in 0..self.h {
            for x in 0..self.w {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let cov = (0.5 - sdf(p)).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let c = col(p).0;
                let a = c[3] * cov;
                let d = &mut self.px[(y * self.w + x) as usize];
                let out_a = a + d[3] * (1.0 - a);
                if out_a > 0.0 {
                    for i in 0..3 {
                        d[i] = (c[i] * a + d[i] * d[3] * (1.0 - a)) / out_a;
                    }
                }
                d[3] = out_a;
            }
        }
    }

    /// A shape with the house treatment: offset ink shadow, ink line, fill.
    pub fn inked(&mut self, sdf: impl Fn(Vec2) -> f32 + Copy, line: f32, shadow: Vec2, col: impl Fn(Vec2) -> Rgba) {
        let ink = Rgba::hex(INK);
        if shadow != Vec2::ZERO {
            self.fill(move |p| sdf(p - shadow) - line, move |_| ink.a(0.9));
        }
        self.fill(move |p| sdf(p) - line, move |_| ink);
        self.fill(sdf, col);
    }

    pub fn image(&self) -> Image {
        let mut data = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            for v in p {
                data.push((v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            }
        }
        Image::new(
            Extent3d { width: self.w, height: self.h, depth_or_array_layers: 1 },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        )
    }
}

// ---- signed distances ---------------------------------------------------------------------
pub fn rbox(p: Vec2, c: Vec2, half: Vec2, r: f32) -> f32 {
    let q = (p - c).abs() - half + Vec2::splat(r);
    q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - r
}
pub fn circle(p: Vec2, c: Vec2, r: f32) -> f32 {
    (p - c).length() - r
}
pub fn segment(p: Vec2, a: Vec2, b: Vec2, r: f32) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = (pa.dot(ba) / ba.dot(ba)).clamp(0.0, 1.0);
    (pa - ba * h).length() - r
}
/// Ring (annulus) of radius r and half-width w.
pub fn ring(p: Vec2, c: Vec2, r: f32, w: f32) -> f32 {
    ((p - c).length() - r).abs() - w
}

/// Fill with a flat colour and a soft lighter band across the top (the toon highlight).
fn toon(fill: Rgba, top: f32, bottom: f32) -> impl Fn(Vec2) -> Rgba {
    let hi = fill.mix(Rgba::hex(0xffffff), 0.35);
    let lo = fill.mix(Rgba::hex(INK), 0.12);
    move |p: Vec2| {
        let t = ((p.y - top) / (bottom - top)).clamp(0.0, 1.0);
        if t < 0.38 { hi.mix(fill, (t / 0.38).powf(3.0)) } else { fill.mix(lo, ((t - 0.38) / 0.62).powf(2.0)) }
    }
}

/// 9-slice panel/button: 96 px square, the corners and line live in the outer 30 px.
pub const SLICE: f32 = 30.0;

pub fn panel(fill: u32) -> Image {
    let s = 96.0;
    let mut c = Canvas::new(s as u32, s as u32);
    let half = Vec2::splat(s / 2.0 - 10.0);
    let ctr = Vec2::splat(s / 2.0 - 2.0);
    c.inked(move |p| rbox(p, ctr, half, 16.0), 4.0, Vec2::new(3.0, 4.0), toon(Rgba::hex(fill), 8.0, 86.0));
    c.image()
}

/// The power meter's frame: a dark inset well.
pub fn well() -> Image {
    let s = 96.0;
    let mut c = Canvas::new(s as u32, s as u32);
    let ctr = Vec2::splat(s / 2.0);
    let half = Vec2::splat(s / 2.0 - 8.0);
    let dark = Rgba::hex(0x2a2236);
    c.inked(move |p| rbox(p, ctr, half, 14.0), 4.0, Vec2::ZERO, move |p| dark.mix(Rgba::hex(0x3a3050), ((p.y - 10.0) / 76.0).clamp(0.0, 1.0)));
    c.image()
}

/// The meter's fill: a horizontal ramp green -> yellow -> red with a glossy top band.
pub fn meter_fill() -> Image {
    let (w, h) = (256u32, 32u32);
    let mut c = Canvas::new(w, h);
    let stops = [Rgba::hex(0x3ddc84), Rgba::hex(0xffd23f), Rgba::hex(0xff7a1f), Rgba::hex(0xff3d3d)];
    c.fill(
        |_| -1.0,
        move |p| {
            let t = (p.x / w as f32) * 3.0;
            let i = (t.floor() as usize).min(2);
            let col = stops[i].mix(stops[i + 1], t - i as f32);
            if p.y < h as f32 * 0.35 { col.mix(Rgba::hex(0xffffff), 0.3) } else { col }
        },
    );
    c.image()
}

/// Icon canvas: 128 px, drawn at 2x for crisp downscaling.
const IC: f32 = 128.0;

pub fn icon_marble(col: u32) -> Image {
    let mut c = Canvas::new(IC as u32, IC as u32);
    let ctr = Vec2::new(62.0, 62.0);
    let base = Rgba::hex(col);
    let dark = base.mix(Rgba::hex(INK), 0.35);
    c.inked(move |p| circle(p, ctr, 46.0), 6.0, Vec2::new(4.0, 5.0), move |p| {
        let d = (p - (ctr + Vec2::new(-10.0, -12.0))).length() / 70.0;
        base.mix(dark, d.clamp(0.0, 1.0))
    });
    // A cat's-eye vane and the window highlight.
    let lite = base.mix(Rgba::hex(0xffffff), 0.65);
    c.fill(move |p| segment(p, ctr + Vec2::new(-26.0, 18.0), ctr + Vec2::new(24.0, -16.0), 6.0).max(circle(p, ctr, 40.0)), move |_| lite);
    c.fill(move |p| circle(p, ctr + Vec2::new(-17.0, -19.0), 10.0), |_| Rgba::hex(0xffffff).a(0.95));
    c.image()
}

pub fn icon_person() -> Image {
    let mut c = Canvas::new(IC as u32, IC as u32);
    let skin = Rgba::hex(0xffd9b0);
    let shirt = Rgba::hex(0xff5a2a);
    c.inked(|p| rbox(p, Vec2::new(62.0, 98.0), Vec2::new(38.0, 22.0), 20.0), 6.0, Vec2::new(4.0, 5.0), toon(shirt, 76.0, 120.0));
    c.inked(|p| circle(p, Vec2::new(62.0, 48.0), 26.0), 6.0, Vec2::new(4.0, 5.0), toon(skin, 22.0, 74.0));
    c.image()
}

pub fn icon_bot() -> Image {
    let mut c = Canvas::new(IC as u32, IC as u32);
    let metal = Rgba::hex(0x8b5cff);
    let ink = Rgba::hex(INK);
    c.inked(|p| segment(p, Vec2::new(62.0, 14.0), Vec2::new(62.0, 30.0), 3.0), 5.0, Vec2::ZERO, |_| Rgba::hex(0xc9ced6));
    c.inked(|p| circle(p, Vec2::new(62.0, 12.0), 7.0), 5.0, Vec2::ZERO, |_| Rgba::hex(0xffd23f));
    c.inked(|p| rbox(p, Vec2::new(62.0, 68.0), Vec2::new(44.0, 36.0), 18.0), 6.0, Vec2::new(4.0, 5.0), toon(metal, 32.0, 104.0));
    let visor = Rgba::hex(0x1b1530);
    c.fill(|p| rbox(p, Vec2::new(62.0, 64.0), Vec2::new(32.0, 16.0), 12.0), move |_| visor);
    c.fill(|p| circle(p, Vec2::new(48.0, 64.0), 7.0).min(circle(p, Vec2::new(76.0, 64.0), 7.0)), |_| Rgba::hex(0x00f0ff));
    c.fill(|p| segment(p, Vec2::new(50.0, 90.0), Vec2::new(74.0, 90.0), 3.0), move |_| ink);
    c.image()
}

pub fn icon_trophy() -> Image {
    let mut c = Canvas::new(IC as u32, IC as u32);
    let gold = Rgba::hex(0xffc83c);
    // Handles, cup, stem, base.
    let cup = |p: Vec2| rbox(p, Vec2::new(62.0, 42.0), Vec2::new(36.0, 30.0), 24.0).max(14.0 - p.y);
    let handles = |p: Vec2| ring(p, Vec2::new(28.0, 40.0), 14.0, 4.0).max(p.x - 34.0).min(ring(p, Vec2::new(96.0, 40.0), 14.0, 4.0).max(90.0 - p.x));
    c.inked(handles, 5.0, Vec2::new(4.0, 5.0), move |_| gold);
    c.inked(cup, 6.0, Vec2::new(4.0, 5.0), toon(gold, 14.0, 72.0));
    c.inked(|p| rbox(p, Vec2::new(62.0, 84.0), Vec2::new(8.0, 14.0), 3.0), 5.0, Vec2::new(4.0, 5.0), move |_| gold);
    c.inked(|p| rbox(p, Vec2::new(62.0, 106.0), Vec2::new(30.0, 9.0), 6.0), 6.0, Vec2::new(4.0, 5.0), toon(Rgba::hex(0x8a5634), 96.0, 116.0));
    c.fill(|p| segment(p, Vec2::new(44.0, 26.0), Vec2::new(46.0, 50.0), 5.0), |_| Rgba::hex(0xffffff).a(0.75));
    c.image()
}

/// The losing badge: a cracked marble.
pub fn icon_crack() -> Image {
    let mut c = Canvas::new(IC as u32, IC as u32);
    let ctr = Vec2::new(62.0, 62.0);
    let glass = Rgba::hex(0x9fb6d0);
    c.inked(move |p| circle(p, ctr, 46.0), 6.0, Vec2::new(4.0, 5.0), toon(glass, 16.0, 108.0));
    let ink = Rgba::hex(INK);
    let pts = [Vec2::new(40.0, 22.0), Vec2::new(58.0, 48.0), Vec2::new(48.0, 64.0), Vec2::new(70.0, 84.0), Vec2::new(64.0, 104.0)];
    c.fill(
        move |p| {
            let mut d = f32::MAX;
            for w in pts.windows(2) {
                d = d.min(segment(p, w[0], w[1], 2.6));
            }
            d.min(segment(p, pts[2], Vec2::new(86.0, 56.0), 2.2))
        },
        move |_| ink,
    );
    c.image()
}
