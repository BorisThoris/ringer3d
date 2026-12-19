//! Marble Mountain's geometry, built at start-up from ringer-core's course (port of play-store's
//! `RaceWorld.luau`): the banked track floor in each section's speed stripes, kerb walls with a
//! rail (left out where a branch leaves or rejoins), a beam under it, tunnel rings and shell,
//! boost chevrons, gates, the start deck, crowds; then the mountain (one heightfield following
//! the track's ridge, cut under every track and into chasms under the jumps and the Ice Bridge),
//! the valley, the river under the River Leap, the lake, the waterfall, forests, foothills, far
//! peaks, clouds and the finish village.
//!
//! Everything goes into a handful of merged, vertex-coloured, flat-shaded meshes (a few draw
//! calls on WebGL2), plus back-face "ink" hulls for the toon outline. Procedural only.

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use ringer_core::race::{Course, Frame, Path, PathId, track};
use ringer_core::rng::Rng;

use super::signs::Label;
use crate::field::lin;

/// Frames per mesh segment (8 studs), as RaceWorld's SEG.
const SEG: usize = 2;
/// The mountain's grid cell, studs (RaceWorld uses 56; finer reads better up close).
const CELL: f64 = 28.0;
/// The valley floor's height.
pub const VALLEY_Y: f32 = 8.0;

pub type Rgba = [f32; 4];

/// sRGB bytes to a linear vertex colour.
pub fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    let l = lin((r as u32) << 16 | (g as u32) << 8 | b as u32);
    [l[0], l[1], l[2], 1.0]
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1.0]
}

fn shade(c: Rgba, k: f32) -> Rgba {
    [c[0] * k, c[1] * k, c[2] * k, c[3]]
}

/// A section's colours: floor (two tones), walls, trim.
fn theme(section: &str) -> [Rgba; 4] {
    let t = |a: (u8, u8, u8), b: (u8, u8, u8), c: (u8, u8, u8), d: (u8, u8, u8)| [rgb(a.0, a.1, a.2), rgb(b.0, b.1, b.2), rgb(c.0, c.1, c.2), rgb(d.0, d.1, d.2)];
    let w = (255, 255, 255);
    match section {
        "Summit Drop" => t((235, 245, 255), (210, 230, 250), (90, 170, 255), w),
        "Snowcap Esses" => t((235, 245, 255), (210, 230, 250), (120, 140, 255), w),
        "The Fork" => t((255, 235, 150), (255, 215, 110), (255, 120, 80), w),
        "Ice Bridge" => t((170, 225, 255), (140, 205, 250), w, w),
        "Pillar Spiral" => t((255, 190, 220), (255, 165, 205), (170, 100, 255), w),
        "Pine Canyon" => t((200, 235, 160), (175, 220, 135), (255, 150, 60), w),
        "Canyon Leap" => t((255, 225, 120), (255, 200, 80), (255, 80, 80), w),
        "Corkscrew" => t((255, 180, 150), (255, 155, 125), (70, 160, 255), w),
        "Waterfall Chute" => t((150, 220, 255), (120, 200, 245), (40, 120, 230), w),
        "Glow Tunnel" => t((120, 90, 200), (100, 70, 180), (255, 90, 220), (120, 255, 240)),
        "Finish" => t((255, 255, 255), (40, 40, 50), (255, 80, 120), w),
        _ => t((190, 240, 150), (165, 228, 125), (255, 200, 50), w),
    }
}

// ---- a flat-shaded, vertex-coloured triangle soup ---------------------------------------------

#[derive(Default)]
pub struct Geo {
    pos: Vec<[f32; 3]>,
    nor: Vec<[f32; 3]>,
    col: Vec<Rgba>,
}

impl Geo {
    pub fn tris(&self) -> usize {
        self.pos.len() / 3
    }
    /// A triangle facing away from `inside` (or as wound, if `inside` is None).
    pub fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, col: Rgba, inside: Option<Vec3>) {
        let mut n = (b - a).cross(c - a);
        if n.length_squared() < 1e-12 {
            return;
        }
        n = n.normalize();
        let (b, c) = match inside {
            Some(p) if n.dot((a + b + c) / 3.0 - p) < 0.0 => {
                n = -n;
                (c, b)
            }
            _ => (b, c),
        };
        for v in [a, b, c] {
            self.pos.push(v.to_array());
            self.nor.push(n.to_array());
            self.col.push(col);
        }
    }
    /// A triangle whose normal points up (terrain, water).
    pub fn tri_up(&mut self, a: Vec3, b: Vec3, c: Vec3, col: Rgba) {
        let below = (a + b + c) / 3.0 - Vec3::Y * 10.0;
        self.tri(a, b, c, col, Some(below));
    }
    pub fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, col: Rgba, inside: Option<Vec3>) {
        self.tri(a, b, c, col, inside);
        self.tri(a, c, d, col, inside);
    }
    /// A box with corners given as the end faces (four each, in order round the face).
    fn hexa(&mut self, p: [Vec3; 4], q: [Vec3; 4], col: Rgba, ends: bool) {
        let centre = (p.iter().chain(q.iter()).fold(Vec3::ZERO, |a, v| a + *v)) / 8.0;
        for k in 0..4 {
            let k2 = (k + 1) % 4;
            self.quad(p[k], p[k2], q[k2], q[k], col, Some(centre));
        }
        if ends {
            self.quad(p[0], p[1], p[2], p[3], col, Some(centre));
            self.quad(q[0], q[1], q[2], q[3], col, Some(centre));
        }
    }
    /// An oriented box: centre, three half-extent axes.
    pub fn obox(&mut self, c: Vec3, ax: Vec3, ay: Vec3, az: Vec3, col: Rgba) {
        let f = |sx: f32, sy: f32, sz: f32| c + ax * sx + ay * sy + az * sz;
        self.hexa([f(-1., -1., -1.), f(1., -1., -1.), f(1., 1., -1.), f(-1., 1., -1.)], [f(-1., -1., 1.), f(1., -1., 1.), f(1., 1., 1.), f(-1., 1., 1.)], col, true);
    }
    /// A box along the line p..q (centre line), `w` wide across, `h` tall along `up`.
    pub fn beam(&mut self, p: Vec3, q: Vec3, w: f32, h: f32, up: Vec3, col: Rgba) {
        let d = q - p;
        let len = d.length();
        if len < 1e-4 {
            return;
        }
        let t = d / len;
        let r = t.cross(up).normalize_or(Vec3::X);
        let u = r.cross(t).normalize();
        self.obox((p + q) / 2.0, r * (w / 2.0), u * (h / 2.0), t * (len / 2.0), col);
    }
    /// An upright prism (posts, trunks): `sides` faces, radius r, from `base` up by `h`.
    pub fn prism(&mut self, base: Vec3, r: f32, h: f32, sides: u32, col: Rgba) {
        let top = base + Vec3::Y * h;
        let centre = base + Vec3::Y * (h / 2.0);
        for s in 0..sides {
            let a0 = s as f32 / sides as f32 * std::f32::consts::TAU;
            let a1 = (s + 1) as f32 / sides as f32 * std::f32::consts::TAU;
            let (d0, d1) = (Vec3::new(a0.cos(), 0.0, a0.sin()) * r, Vec3::new(a1.cos(), 0.0, a1.sin()) * r);
            self.quad(base + d0, base + d1, top + d1, top + d0, col, Some(centre));
            self.tri(top, top + d0, top + d1, col, Some(centre));
        }
    }
    /// A cone (pine tiers): base radius r at `base`, apex `h` above.
    pub fn cone(&mut self, base: Vec3, r: f32, h: f32, sides: u32, col: Rgba, spin: f32) {
        let apex = base + Vec3::Y * h;
        let inside = base + Vec3::Y * (h * 0.3);
        for s in 0..sides {
            let a0 = spin + s as f32 / sides as f32 * std::f32::consts::TAU;
            let a1 = spin + (s + 1) as f32 / sides as f32 * std::f32::consts::TAU;
            let (d0, d1) = (Vec3::new(a0.cos(), 0.0, a0.sin()) * r, Vec3::new(a1.cos(), 0.0, a1.sin()) * r);
            let k = 0.88 + 0.12 * ((s as f32 * 1.7).sin() * 0.5 + 0.5);
            self.tri(base + d0, base + d1, apex, shade(col, k), Some(inside));
        }
    }
    /// A low-poly ellipsoid (crowd marbles, clouds, gate lamps).
    pub fn blob(&mut self, c: Vec3, size: Vec3, col: Rgba, seg: u32, rings: u32) {
        let p = |i: u32, j: u32| {
            let th = i as f32 / seg as f32 * std::f32::consts::TAU;
            let ph = j as f32 / rings as f32 * std::f32::consts::PI;
            c + Vec3::new(th.cos() * ph.sin() * size.x, ph.cos() * size.y, th.sin() * ph.sin() * size.z)
        };
        for i in 0..seg {
            for j in 0..rings {
                let (a, b, cc, d) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
                self.tri(a, b, cc, col, Some(c));
                self.tri(a, cc, d, col, Some(c));
            }
        }
    }
    pub fn mesh(self) -> Mesh {
        let n = self.pos.len() as u32;
        // World-space UVs for the pixel-art detail, each triangle projected along its own face
        // normal's main axis (so no triangle smears), RACE_UV_TILE world units per repeat.
        let mut uv = Vec::with_capacity(self.pos.len());
        for t in self.pos.chunks(3) {
            let p: Vec<Vec3> = t.iter().map(|q| Vec3::from_array(*q)).collect();
            let fnrm = if p.len() == 3 { (p[1] - p[0]).cross(p[2] - p[0]).abs() } else { Vec3::Y };
            for q in &p {
                let (a, b) = if fnrm.y >= fnrm.x && fnrm.y >= fnrm.z { (q.x, q.z) } else if fnrm.x >= fnrm.z { (q.z, q.y) } else { (q.x, q.y) };
                uv.push([a / RACE_UV_TILE, b / RACE_UV_TILE]);
            }
        }
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
            .with_inserted_indices(Indices::U32((0..n).collect()))
    }
}

/// World units per repeat of the course's detail UVs (16 texels: about 0.75 units a texel, a
/// race marble some five texels across).
pub const RACE_UV_TILE: f32 = 12.0;

fn v(p: [f64; 3]) -> Vec3 {
    Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32)
}
fn up(f: &Frame) -> Vec3 {
    v(f.up())
}
fn right(f: &Frame) -> Vec3 {
    v(f.right())
}
fn fwd(f: &Frame) -> Vec3 {
    v(f.tangent())
}
fn at(f: &Frame, u: f64, h: f64) -> Vec3 {
    v(f.world(u, h))
}

/// The frame stood upright (gates and crowds stand plumb whatever the bank).
fn upright(f: &Frame) -> Frame {
    let (rx, rz) = (-f.tz, f.tx);
    let m = (rx * rx + rz * rz).sqrt().max(1e-6);
    Frame { rx: rx / m, ry: 0.0, rz: rz / m, ux: 0.0, uy: 1.0, uz: 0.0, ..*f }
}

/// The meshes the course is drawn with.
#[derive(Default)]
pub struct CourseGeo {
    /// Lit, vertex-coloured: floor, walls, beams, gates, decks, bleachers, crowds.
    pub track: Geo,
    /// Back faces drawn in ink (cull front): the toon outline round floors, walls and gates.
    pub ink: Geo,
    /// Unlit and bright (blooms): tunnel rings, boost chevrons, gate lamps.
    pub glow: Geo,
    /// The terrain, foothills, far peaks, trees, village.
    pub land: Geo,
    /// Water: the river, lake, plunge pool and waterfall (translucent).
    pub water: Geo,
    /// Clouds (soft, unlit-ish white).
    pub clouds: Geo,
    /// Words: section signs and gate banner text (signs.rs draws them).
    pub labels: Vec<Label>,
}

/// The horizontal direction a marble running along `f` sees as its right.
fn viewer_right(f: &Frame) -> Vec3 {
    let t = Vec3::new(f.tx as f32, 0.0, f.tz as f32).normalize_or(Vec3::X);
    t.cross(Vec3::Y).normalize_or(Vec3::Z)
}

/// A label `half_h` tall (half), as wide as its text, no wider than `max_half_w`.
fn label(text: &str, center: Vec3, right: Vec3, half_h: f32, max_half_w: f32, fg: [u8; 3], bg: Option<[u8; 3]>) -> Label {
    let a = super::signs::aspect(text);
    let mut half = Vec2::new(half_h * a, half_h);
    if half.x > max_half_w {
        half *= max_half_w / half.x;
    }
    Label { text: text.to_string(), center, right, up: Vec3::Y, half, fg, bg }
}

/// A roadside board announcing a section, standing just past the right-hand edge, facing the
/// marble coming down the track.
fn section_sign(cg: &mut CourseGeo, f0: &Frame, name: &str) {
    let f = upright(f0);
    let side = viewer_right(&f);
    let t = side.cross(Vec3::Y).normalize_or(Vec3::Z) * -1.0;
    let l = label(name, Vec3::ZERO, side, 2.0, 22.0, [255, 255, 255], None);
    let (hw, hh) = (l.half.x + 1.2, l.half.y + 1.0);
    let c = at(&f, 0.0, 0.0) + side * ((f.w / 2.0) as f32 + 3.0 + hw) + Vec3::Y * 9.0;
    let col = theme(name)[2];
    cg.track.obox(c, side * hw, Vec3::Y * hh, t * 0.35, col);
    cg.ink.obox(c, side * (hw + 0.35), Vec3::Y * (hh + 0.35), t * 0.6, [0.0; 4]);
    for e in [-1.0f32, 1.0] {
        let base = c + side * e * (hw - 1.5) - Vec3::Y * 22.0;
        cg.track.prism(base, 0.5, 22.0 - hh, 6, rgb(240, 240, 245));
        cg.ink.prism(base - Vec3::Y * 0.2, 0.75, 22.0 - hh + 0.2, 6, [0.0; 4]);
    }
    cg.labels.push(Label { center: c - t * 0.5, ..l });
}

/// A sign where each section begins (on any path), a little way in so it's ahead of the
/// camera; before the tunnel mouth rather than inside it.
fn section_signs(cg: &mut CourseGeo, course: &Course, path: &Path) {
    let fs = &path.frames;
    for i in 0..fs.len() {
        let starts = i == 0 || fs[i - 1].section != fs[i].section;
        if !starts || fs[i].section == "Finish" {
            continue;
        }
        let s0 = i as f64 * track::STEP;
        let mut s = (s0 + 24.0).min(path.length);
        if path.frame(s).roof {
            s = (s0 - 16.0).max(0.0);
        }
        // A branch starts on the main path's floor: the sign goes where it has its own.
        while on_main(course, path, &path.frame(s)) && s < (s0 + 120.0).min(path.length) {
            s += 8.0;
        }
        let f = path.frame(s);
        if on_main(course, path, &f) {
            continue;
        }
        section_sign(cg, &f, fs[i].section);
    }
}

/// Whether a branch frame lies on the main path's floor (where it leaves and rejoins): only the
/// branch's own part is drawn.
fn on_main(course: &Course, path: &Path, f: &Frame) -> bool {
    if path.id == PathId::Main {
        return false;
    }
    let main = course.path(PathId::Main);
    let (s, u, h, along) = main.nearest(f.x, f.y, f.z, 0.0, main.length);
    along < track::STEP && h.abs() < 6.0 && u.abs() < main.frame(s).w / 2.0 + 1.0
}

/// A slab between two cross-sections: left/right at the top, `thick` down. Returns nothing;
/// draws into `g` (`ink`: the same slab grown by `grow` for the outline).
fn slab(g: &mut Geo, a: &Frame, b: &Frame, half_a: f64, half_b: f64, top: f64, thick: f64, col: Rgba) {
    let la = at(a, -half_a, top);
    let ra = at(a, half_a, top);
    let lb = at(b, -half_b, top);
    let rb = at(b, half_b, top);
    let da = up(a) * thick as f32;
    let db = up(b) * thick as f32;
    g.hexa([la, ra, ra - da, la - da], [lb, rb, rb - db, lb - db], col, false);
}

fn build_path(cg: &mut CourseGeo, course: &Course, path: &Path) {
    let fs = &path.frames;
    let mut i = 0;
    let n = fs.len();
    while i + SEG < n {
        let (a, b) = (&fs[i], &fs[i + SEG]);
        let k = i / SEG;
        i += SEG;
        if on_main(course, path, a) || on_main(course, path, b) {
            continue;
        }
        let th = theme(a.section);
        let stripe = k % 2 == 0;
        if a.floor && b.floor {
            let col = if stripe { th[0] } else { th[1] };
            slab(&mut cg.track, a, b, a.w / 2.0, b.w / 2.0, 0.0, 1.2, col);
            slab(&mut cg.ink, a, b, a.w / 2.0 + 0.35, b.w / 2.0 + 0.35, 0.1, 1.7, [0.0; 4]);
            // The beam underneath: the track reads as a built thing, not a ribbon.
            let upv = (up(a) + up(b)).normalize();
            cg.track.beam(at(a, 0.0, -2.6), at(b, 0.0, -2.6), (a.w.min(b.w) * 0.45) as f32, 3.0, upv, mix(th[2], [0.0, 0.0, 0.0, 1.0], 0.3));
            if a.walls && b.walls {
                for sd in [-1.0, 1.0] {
                    let (ua, ub) = (sd * (a.w / 2.0 + 0.6), sd * (b.w / 2.0 + 0.6));
                    if course.wall_open(path.id, a, ua) || course.wall_open(path.id, b, ub) {
                        continue;
                    }
                    let wall_h = track::WALL_H;
                    let (wa, wb) = (at(a, ua, wall_h / 2.0 - 0.6), at(b, ub, wall_h / 2.0 - 0.6));
                    let ext = (wb - wa).normalize_or_zero() * 0.3;
                    let kerb = if stripe { th[2] } else { rgb(255, 255, 255) };
                    cg.track.beam(wa - ext, wb + ext, 1.2, (wall_h + 1.2) as f32, upv, kerb);
                    cg.ink.beam(wa - ext, wb + ext, 1.8, (wall_h + 1.8) as f32, upv, [0.0; 4]);
                    let (ra, rb) = (at(a, ua, wall_h - 0.1), at(b, ub, wall_h - 0.1));
                    cg.track.beam(ra - ext, rb + ext, 1.8, 0.6, upv, th[3]);
                    cg.ink.beam(ra - ext, rb + ext, 2.4, 1.2, upv, [0.0; 4]);
                }
            }
        }
        let mid = path.frame((i - SEG) as f64 * track::STEP + SEG as f64 * track::STEP / 2.0);
        if a.roof && k % 2 == 0 {
            // Rings of light: an arch of glowing segments over the tunnel.
            let r = mid.w / 2.0 + 3.0;
            for s in 0..=8 {
                let ang = s as f64 / 8.0 * std::f64::consts::PI;
                let c = at(&mid, ang.cos() * r, ang.sin() * r * 0.8);
                let tan = (right(&mid) * (-(ang.sin()) as f32) + up(&mid) * ((ang.cos() * 0.8) as f32)).normalize();
                let nrm = tan.cross(fwd(&mid)).normalize();
                let col = if (k / 2) % 2 == 0 { th[2] } else { th[3] };
                cg.glow.obox(c, tan * 2.0, nrm * 0.6, fwd(&mid) * 0.6, col);
            }
            let rock = rgb(90, 80, 110);
            let top = r * 0.8 + 2.0;
            cg.track.obox(at(&mid, 0.0, top), right(&mid) * ((mid.w / 2.0 + 7.0) as f32), up(&mid) * 0.5, fwd(&mid) * 8.5, rock);
            cg.ink.obox(at(&mid, 0.0, top), right(&mid) * ((mid.w / 2.0 + 7.3) as f32), up(&mid) * 0.8, fwd(&mid) * 8.4, [0.0; 4]);
            // The tunnel's sides, down to the floor, so it reads as a bore through the rock.
            for sd in [-1.0, 1.0] {
                let c = at(&mid, sd * (mid.w / 2.0 + 6.0), top / 2.0);
                cg.track.obox(c, right(&mid) * 1.2, up(&mid) * (top as f32 / 2.0 + 0.5), fwd(&mid) * 8.5, shade(rock, 0.85));
                cg.ink.obox(c, right(&mid) * 1.5, up(&mid) * (top as f32 / 2.0 + 0.8), fwd(&mid) * 8.4, [0.0; 4]);
            }
        }
        if a.boost > 0.0 && a.floor {
            // Chevrons pointing down the track.
            let yellow = rgb(255, 230, 60);
            for sd in [-1.0f32, 1.0] {
                let c = at(&mid, sd as f64 * 3.0, 0.12);
                let dir = (fwd(&mid) * 0.6f32.cos() - right(&mid) * sd * 0.6f32.sin()).normalize();
                let side = up(&mid).cross(dir).normalize();
                let (h1, h2) = (dir * 3.0, side * 0.6);
                cg.glow.quad(c - h1 - h2, c - h1 + h2, c + h1 + h2, c + h1 - h2, yellow, Some(c - up(&mid)));
            }
        }
    }
}

fn gate(cg: &mut CourseGeo, f0: &Frame, color: Rgba, big: bool, finish: bool, text: &str, plate: [u8; 3]) {
    let f = upright(f0);
    // Banners clear the chase camera (7 + 0.02 x speed studs up, about 9-11 at race pace).
    let h = if big { 24.0 } else { 19.0 };
    let white = rgb(255, 255, 255);
    for sd in [-1.0, 1.0] {
        let base = at(&f, sd * (f.w / 2.0 + 2.0), -1.0);
        cg.track.prism(base, 1.2, h as f32 + 1.0, 8, white);
        cg.ink.prism(base - Vec3::Y * 0.3, 1.55, h as f32 + 1.6, 8, [0.0; 4]);
        cg.glow.blob(at(&f, sd * (f.w / 2.0 + 2.0), h + 1.0), Vec3::splat(1.7), color, 8, 6);
    }
    let bh = if big { 3.0 } else { 2.0 };
    let c = at(&f, 0.0, h - 2.0);
    let (r, u, t) = (right(&f), up(&f), fwd(&f));
    let half_w = (f.w / 2.0 + 2.0) as f32;
    if finish {
        // A chequered banner.
        let n = 12;
        for x in 0..n {
            for y in 0..2 {
                let cx = -half_w + (x as f32 + 0.5) * (2.0 * half_w / n as f32);
                let cy = -bh + (y as f32 + 0.5) * bh;
                let col = if (x + y) % 2 == 0 { white } else { rgb(30, 30, 40) };
                cg.track.obox(c + r * cx + u * cy, r * (half_w / n as f32), u * (bh / 2.0), t * 0.3, col);
            }
        }
    } else {
        cg.track.obox(c, r * half_w, u * bh, t * 0.3, color);
        // A white stripe through it.
        cg.track.obox(c, r * (half_w - 1.0), u * 0.35, t * 0.35, white);
    }
    cg.ink.obox(c, r * (half_w + 0.35), u * (bh + 0.35), t * 0.55, [0.0; 4]);
    // The banner's words, on a plate in its colour, facing the oncoming marble.
    let vr = viewer_right(&f);
    let toward = vr.cross(Vec3::Y).normalize_or(Vec3::Z);
    cg.labels.push(label(text, c + toward * 0.6, vr, bh * 0.8, half_w - 1.0, [255, 255, 255], Some(plate)));
    if big {
        // A chequered band on the floor.
        for k in 0..10 {
            let u0 = -f0.w / 2.0 + (k as f64 + 0.5) * f0.w / 10.0;
            let col = if k % 2 == 0 { white } else { rgb(30, 30, 40) };
            let cc = at(f0, u0, 0.08);
            let (rr, tt, uu) = (right(f0) * (f0.w as f32 / 20.0), fwd(f0) * 1.5, up(f0));
            cg.track.quad(cc - rr - tt, cc + rr - tt, cc + rr + tt, cc - rr + tt, col, Some(cc - uu));
        }
    }
}

const FANS: [(u8, u8, u8); 7] = [(255, 90, 110), (255, 200, 50), (80, 200, 255), (120, 230, 110), (190, 110, 255), (255, 150, 60), (255, 255, 255)];

fn crowd(cg: &mut CourseGeo, f0: &Frame, side: f64, rng: &mut Rng) {
    let f = upright(f0);
    let base = side * (f.w / 2.0 + 10.0);
    let along_dir = Vec3::new(f.tx as f32, 0.0, f.tz as f32).normalize_or(Vec3::X);
    for row in 0..3 {
        let u = base + side * row as f64 * 5.0;
        let h = row as f64 * 3.0;
        let c = at(&f, u, (1.2 + h) / 2.0 - 0.4);
        cg.track.obox(c, right(&f) * 2.3, Vec3::Y * ((1.2 + h) as f32 / 2.0 + 4.0), along_dir * 17.0, rgb(240, 240, 250));
        cg.ink.obox(c, right(&f) * 2.6, Vec3::Y * ((1.2 + h) as f32 / 2.0 + 4.3), along_dir * 17.3, [0.0; 4]);
        for k in 0..6 {
            let along = -14.0 + k as f32 * 5.6 + rng.range(-0.8, 0.8) as f32;
            let (r, g, b) = FANS[rng.int(FANS.len())];
            let p = at(&f, u, h + 3.2) + along_dir * along;
            cg.track.blob(p, Vec3::splat(1.8), rgb(r, g, b), 8, 6);
            cg.ink.blob(p, Vec3::splat(2.1), [0.0; 4], 8, 6);
            let to_track = (at(&f, 0.0, h + 3.2) + along_dir * along - p).normalize_or(Vec3::X);
            let left = Vec3::Y.cross(to_track).normalize_or(Vec3::Z);
            for e in [-1.0f32, 1.0] {
                cg.track.blob(p + to_track * 1.55 + left * e * 0.6 + Vec3::Y * 0.5, Vec3::new(0.45, 0.55, 0.45), rgb(255, 255, 255), 6, 4);
                cg.track.blob(p + to_track * 1.85 + left * e * 0.6 + Vec3::Y * 0.45, Vec3::new(0.25, 0.3, 0.25), rgb(25, 20, 35), 5, 3);
            }
        }
    }
    // Tall flags behind the stands.
    for k in [-1.0f32, 1.0] {
        let p = at(&f, base + side * 18.0, 0.0) + along_dir * k * 12.0;
        cg.track.prism(p - Vec3::Y * 6.0, 0.25, 24.0, 4, rgb(255, 255, 255));
        let (r, g, b) = FANS[rng.int(FANS.len())];
        cg.track.obox(p + Vec3::Y * 15.5 + along_dir * 4.0, along_dir.cross(Vec3::Y).normalize_or(Vec3::X) * 0.1, Vec3::Y * 2.5, along_dir * 4.0, rgb(r, g, b));
    }
}

/// The track, gates, decks and crowds.
pub fn build_course(cg: &mut CourseGeo) {
    let course = Course::get();
    for id in PathId::ORDER {
        build_path(cg, course, course.path(id));
    }
    let main = course.path(PathId::Main);
    gate(cg, &main.frame(course.checkpoints[0] + 6.0), rgb(70, 200, 120), true, false, "START", [70, 200, 120]);
    for (k, &cp) in course.checkpoints[1..].iter().enumerate() {
        gate(cg, &main.frame(cp), rgb(70, 160, 255), false, false, &format!("CHECKPOINT {}", k + 1), [70, 160, 255]);
    }
    gate(cg, &main.frame(course.finish), rgb(255, 80, 120), true, true, "FINISH", [30, 30, 40]);
    for id in PathId::ORDER {
        section_signs(cg, course, course.path(id));
    }
    // The start deck at the summit.
    let s0 = main.frame(0.0);
    let c = at(&s0, 0.0, -2.0) - fwd(&s0) * 20.0;
    cg.track.obox(c, right(&s0) * 30.0, up(&s0) * 2.0, fwd(&s0) * 30.0, rgb(255, 255, 255));
    cg.ink.obox(c, right(&s0) * 30.4, up(&s0) * 2.4, fwd(&s0) * 30.4, [0.0; 4]);
    // Crowds at the start, the jumps, the Corkscrew and the finish.
    let mut rng = Rng::new(9);
    let f40 = main.frame(40.0);
    crowd(cg, &f40, -1.0, &mut rng);
    crowd(cg, &f40, 1.0, &mut rng);
    for (i, f) in main.frames.iter().enumerate() {
        let s = i as f64 * track::STEP;
        if i > 0 && !f.floor && main.frames[i - 1].floor {
            crowd(cg, &main.frame(s - 44.0), -1.0, &mut rng);
            crowd(cg, &main.frame(s + 136.0), 1.0, &mut rng);
        }
        if i > 0 && f.section == "Corkscrew" && main.frames[i - 1].section != "Corkscrew" {
            crowd(cg, &main.frame(s + 224.0), -1.0, &mut rng);
        }
    }
    for d in [-40.0, 40.0] {
        let f = main.frame(course.finish + d);
        crowd(cg, &f, -1.0, &mut rng);
        crowd(cg, &f, 1.0, &mut rng);
    }
}

// ---- the mountain -----------------------------------------------------------------------------

/// The mountain's heightfield (RaceWorld's buildMountain): the highest of the slopes falling
/// away from the track on every side, cut under every track and into chasms under the gaps.
pub struct Mountain {
    x0: f64,
    z0: f64,
    nx: usize,
    nz: usize,
    h: Vec<f64>,
}

impl Mountain {
    fn at(&self, i: usize, k: usize) -> f64 {
        self.h[i * (self.nz + 1) + k]
    }
    pub fn build(course: &Course) -> Mountain {
        let mut sources: Vec<[f64; 4]> = Vec::new();
        let mut cuts: Vec<[f64; 4]> = Vec::new();
        let (mut min_x, mut min_z, mut max_x, mut max_z) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in &course.paths {
            let fs = &p.frames;
            for (i, f) in fs.iter().enumerate() {
                min_x = min_x.min(f.x);
                max_x = max_x.max(f.x);
                min_z = min_z.min(f.z);
                max_z = max_z.max(f.z);
                let near_gap = fs[i.saturating_sub(6)..(i + 7).min(fs.len())].iter().any(|g| !g.floor);
                if !f.floor || p.id == PathId::Bridge {
                    cuts.push([f.x, f.z, f.y - 160.0, f.w / 2.0 + 26.0]);
                } else if i % 2 == 0 && !near_gap && !f.roof {
                    sources.push([f.x, f.z, f.y - 7.0, f.w / 2.0 + 6.0]);
                }
                cuts.push([f.x, f.z, f.y - 5.0, f.w / 2.0 + 3.0]);
            }
        }
        let c = CELL;
        let x0 = ((min_x - 500.0) / c).floor() * c;
        let z0 = ((min_z - 500.0) / c).floor() * c;
        let nx = ((max_x + 500.0 - x0) / c).ceil() as usize;
        let nz = ((max_z + 500.0 - z0) / c).ceil() as usize;
        let mut h = vec![0.0; (nx + 1) * (nz + 1)];
        for i in 0..=nx {
            for k in 0..=nz {
                let (x, z) = (x0 + i as f64 * c, z0 + k as f64 * c);
                let mut best = 0.0f64;
                for s in &sources {
                    // Cheap reject: a source can't beat `best` from this far away.
                    let dx = (x - s[0]).abs();
                    let dz = (z - s[1]).abs();
                    if s[2] - 0.9 * (dx.max(dz) - s[3]).max(0.0) <= best {
                        continue;
                    }
                    let d = (dx * dx + dz * dz).sqrt();
                    best = best.max(s[2] - 0.9 * (d - s[3]).max(0.0));
                }
                h[i * (nz + 1) + k] = best;
            }
        }
        for cu in &cuts {
            let r = cu[3];
            let i0 = (((cu[0] - r - x0) / c).floor().max(0.0)) as usize;
            let i1 = (((cu[0] + r - x0) / c).ceil() as usize).min(nx);
            let k0 = (((cu[1] - r - z0) / c).floor().max(0.0)) as usize;
            let k1 = (((cu[1] + r - z0) / c).ceil() as usize).min(nz);
            for i in i0..=i1 {
                for k in k0..=k1 {
                    let v = &mut h[i * (nz + 1) + k];
                    *v = v.min(cu[2]).max(0.0);
                }
            }
        }
        Mountain { x0, z0, nx, nz, h }
    }
    /// The surface height at (x, z) (0 off the grid), on the same triangle split as the mesh.
    pub fn surface(&self, x: f64, z: f64) -> f64 {
        let (fx, fz) = ((x - self.x0) / CELL, (z - self.z0) / CELL);
        let (i, k) = (fx.floor(), fz.floor());
        if i < 0.0 || k < 0.0 || i >= self.nx as f64 || k >= self.nz as f64 {
            return 0.0;
        }
        let (i, k) = (i as usize, k as usize);
        let (u, w) = (fx - i as f64, fz - k as f64);
        let (h00, h10, h01, h11) = (self.at(i, k), self.at(i + 1, k), self.at(i, k + 1), self.at(i + 1, k + 1));
        if u >= w { h00 + u * (h10 - h00) + w * (h11 - h10) } else { h00 + w * (h01 - h00) + u * (h11 - h01) }
    }
    fn mesh_into(&self, g: &mut Geo) {
        let p = |i: usize, k: usize| Vec3::new((self.x0 + i as f64 * CELL) as f32, self.at(i, k) as f32, (self.z0 + k as f64 * CELL) as f32);
        let snow = rgb(242, 247, 255);
        let rock = rgb(128, 118, 128);
        let grass = rgb(104, 168, 80);
        let fill = |g: &mut Geo, a: Vec3, b: Vec3, c: Vec3, i: usize, k: usize| {
            let n = (b - a).cross(c - a).normalize_or(Vec3::Y);
            let n = if n.y < 0.0 { -n } else { n };
            let cy = (a.y + b.y + c.y) / 3.0;
            let j = (((i * 73 + k * 151) % 17) as f32 / 16.0 - 0.5) * 0.12;
            let col = if cy > 560.0 {
                shade(snow, 0.97 + j * 0.3)
            } else if n.y < 0.62 || cy > 360.0 {
                shade(mix(rock, rgb(150, 132, 120), (cy / 700.0).clamp(0.0, 1.0)), 1.0 + j)
            } else {
                shade(mix(grass, rgb(82, 140, 66), ((cy - 40.0) / 300.0).clamp(0.0, 1.0)), 1.0 + j)
            };
            g.tri_up(a, b, c, col);
        };
        for i in 0..self.nx {
            for k in 0..self.nz {
                let m = self.at(i, k).max(self.at(i + 1, k)).max(self.at(i, k + 1)).max(self.at(i + 1, k + 1));
                if m > VALLEY_Y as f64 + 2.0 {
                    let (p00, p10, p01, p11) = (p(i, k), p(i + 1, k), p(i, k + 1), p(i + 1, k + 1));
                    fill(g, p00, p10, p11, i, k);
                    fill(g, p00, p11, p01, i, k);
                }
            }
        }
    }
}

/// A faceted low-poly peak or hill standing on `at` (RaceWorld's mountain()).
fn peak(g: &mut Geo, rng: &mut Rng, at: Vec3, h: f32, snowy: bool) {
    let n = 6;
    let r = h * if snowy { 0.75 } else { 1.6 };
    let apex = at + Vec3::new(rng.range(-0.15, 0.15) as f32 * r, h, rng.range(-0.15, 0.15) as f32 * r);
    let line_at = rng.range(0.55, 0.68) as f32;
    let spin = rng.next() as f32 * std::f32::consts::PI;
    let mut base = Vec::new();
    let mut line = Vec::new();
    for k in 1..=n {
        let ang = spin + k as f32 / n as f32 * std::f32::consts::TAU + rng.range(-0.25, 0.25) as f32;
        let rr = r * rng.range(0.75, 1.15) as f32;
        let b = at + Vec3::new(ang.cos() * rr, -10.0, ang.sin() * rr);
        base.push(b);
        line.push(b.lerp(apex, line_at + rng.range(-0.06, 0.06) as f32));
    }
    let inside = at + Vec3::Y * (h * 0.3);
    for k in 0..n {
        let k2 = (k + 1) % n;
        let s = rng.range(-12.0, 12.0) as f32;
        let c = |r: f32, g: f32, b: f32| rgb((r + s).clamp(0.0, 255.0) as u8, (g + s).clamp(0.0, 255.0) as u8, (b + s).clamp(0.0, 255.0) as u8);
        let (low, high) = if snowy { (c(112.0, 128.0, 158.0), c(238.0, 244.0, 255.0)) } else { (c(104.0, 168.0, 92.0), c(124.0, 186.0, 104.0)) };
        g.tri(base[k], base[k2], line[k2], low, Some(inside));
        g.tri(base[k], line[k2], line[k], low, Some(inside));
        g.tri(line[k], line[k2], apex, high, Some(inside));
    }
}

fn pine(g: &mut Geo, at: Vec3, h: f32, snow: bool, spin: f32) {
    g.prism(at - Vec3::Y * 2.0, h * 0.05, h * 0.35, 5, rgb(107, 74, 48));
    for i in 0..3 {
        let fr = i as f32 / 3.0;
        let r = h * 0.3 * (1.0 - fr) + h * 0.08;
        let base = at + Vec3::Y * (h * (0.22 + fr * 0.26));
        let col = if i % 2 == 0 { rgb(42, 120, 70) } else { rgb(52, 140, 80) };
        g.cone(base, r, h * 0.42, 7, col, spin + i as f32);
        if snow {
            g.cone(base + Vec3::Y * (h * 0.24), r * 0.45, h * 0.18, 7, rgb(245, 250, 255), spin + i as f32);
        }
    }
}

/// The world round the track.
pub fn build_world(cg: &mut CourseGeo) -> Mountain {
    let course = Course::get();
    let mtn = Mountain::build(course);
    mtn.mesh_into(&mut cg.land);
    let main = course.path(PathId::Main);
    let mut rng = Rng::new(42);
    let surf = |x: f64, z: f64| mtn.surface(x, z).max(VALLEY_Y as f64);
    // Forests beside the track, snowy pines up high; never on the track.
    let mut i = 0;
    while i < main.frames.len() {
        let f = &main.frames[i];
        i += 6;
        if f.roof || !f.floor {
            continue;
        }
        for sd in [-1.0, 1.0] {
            if rng.next() < 0.55 {
                let off = sd * (f.w / 2.0 + rng.range(14.0, 50.0));
                let (x, z) = (f.x + f.rx * off, f.z + f.rz * off);
                let y = surf(x, z);
                let h = rng.range(22.0, 38.0) as f32;
                if y > f.y - 70.0 {
                    pine(&mut cg.land, Vec3::new(x as f32, y as f32 - 1.0, z as f32), h, y > 560.0, rng.next() as f32 * 6.0);
                }
            }
        }
    }
    // The waterfall beside the chute: a sheet of water down the cliff and a pool at its foot.
    let falls = course.path(PathId::Falls);
    let top = &falls.frames[(falls.frames.len() as f64 * 0.35) as usize];
    let foot = &falls.frames[(falls.frames.len() as f64 * 0.75) as usize];
    let wx = Vec3::new((top.x - top.rx * 40.0) as f32, (top.y + 30.0) as f32, (top.z - top.rz * 40.0) as f32);
    let wy = Vec3::new((foot.x - foot.rx * 40.0) as f32, (foot.y - 30.0) as f32, (foot.z - foot.rz * 40.0) as f32);
    let across = Vec3::new(top.rx as f32, 0.0, top.rz as f32).normalize_or(Vec3::X) * 13.0;
    let sheet = rgb(190, 232, 255);
    let foam = [sheet[0], sheet[1], sheet[2], 0.7];
    cg.water.quad(wx - across, wx + across, wy + across, wy - across, foam, None);
    cg.water.quad(wx + across, wx - across, wy - across, wy + across, foam, None);
    let pool = Vec3::new(wy.x, surf(wy.x as f64, wy.z as f64) as f32 + 0.5, wy.z);
    water_disc(&mut cg.water, pool, 34.0);
    // Clouds drifting below the summit.
    for _ in 0..22 {
        let a = rng.next() * std::f64::consts::TAU;
        let d = rng.range(300.0, 1400.0);
        let c = Vec3::new((800.0 + a.cos() * d) as f32, rng.range(560.0, 760.0) as f32, (800.0 + a.sin() * d) as f32);
        for k in 0..4 {
            let p = c + Vec3::new((k as f32 - 1.5) * 22.0, rng.range(-4.0, 6.0) as f32, rng.range(-8.0, 8.0) as f32);
            cg.clouds.blob(p, Vec3::new(20.0, 11.0, 15.0), [1.0, 1.0, 1.0, 1.0], 9, 6);
        }
    }
    // Far peaks all round, so the horizon is mountains, not void.
    for i in 0..24 {
        let a = i as f64 / 24.0 * std::f64::consts::TAU;
        let d = rng.range(2400.0, 3000.0);
        let at = Vec3::new((900.0 + a.cos() * d) as f32, 0.0, (850.0 + a.sin() * d) as f32);
        let h = rng.range(500.0, 950.0) as f32;
        peak(&mut cg.land, &mut rng, at, h, true);
    }
    // Foothills and groves on the plain, clear of the course.
    let clear = |x: f32, z: f32| {
        course.paths.iter().all(|p| p.frames.iter().step_by(8).all(|f| (f.x as f32 - x).powi(2) + (f.z as f32 - z).powi(2) >= 260.0 * 260.0))
    };
    let mut placed = 0;
    for _ in 0..120 {
        if placed >= 26 {
            break;
        }
        let a = rng.next() * std::f64::consts::TAU;
        let d = rng.range(1300.0, 2200.0);
        let at = Vec3::new((900.0 + a.cos() * d) as f32, VALLEY_Y, (850.0 + a.sin() * d) as f32);
        if clear(at.x, at.z) {
            placed += 1;
            let h = rng.range(70.0, 160.0) as f32;
            peak(&mut cg.land, &mut rng, at, h, false);
            for _ in 0..6 {
                let ga = rng.next() as f32 * std::f32::consts::TAU;
                let gd = h * 1.6 * 1.2 + rng.range(10.0, 90.0) as f32;
                pine(&mut cg.land, at + Vec3::new(ga.cos() * gd, 0.0, ga.sin() * gd), rng.range(26.0, 44.0) as f32, false, ga);
            }
        }
    }
    // The valley floor, out past the far peaks.
    let (cx, cz, half) = (900.0f32, 850.0f32, 4600.0f32);
    let valley = rgb(118, 182, 92);
    let n = 8;
    for gx in 0..n {
        for gz in 0..n {
            let x0 = cx - half + gx as f32 * (2.0 * half / n as f32);
            let z0 = cz - half + gz as f32 * (2.0 * half / n as f32);
            let s = 2.0 * half / n as f32;
            let j = if (gx + gz) % 2 == 0 { 1.0 } else { 0.97 };
            let y = VALLEY_Y;
            cg.land.quad(Vec3::new(x0, y, z0), Vec3::new(x0 + s, y, z0), Vec3::new(x0 + s, y, z0 + s), Vec3::new(x0, y, z0 + s), shade(valley, j), Some(Vec3::new(x0 + s / 2.0, y - 10.0, z0 + s / 2.0)));
        }
    }
    // The lake past the finish.
    water_rect(&mut cg.water, Vec3::new(2150.0, VALLEY_Y + 0.6, 1720.0), Vec3::X * 210.0, Vec3::Z * 260.0);
    // A river under each low jump (the River Leap), running off to both sides, with sand banks.
    let fs = &main.frames;
    let mut i = 0;
    while i < fs.len() {
        if !fs[i].floor && fs[i].y < 150.0 {
            let mut j = i;
            while j + 1 < fs.len() && !fs[j + 1].floor {
                j += 1;
            }
            let (a2, b2) = (&fs[i], &fs[j]);
            let mid = Vec3::new(((a2.x + b2.x) / 2.0) as f32, VALLEY_Y + 0.5, ((a2.z + b2.z) / 2.0) as f32);
            let along = Vec3::new((b2.x - a2.x) as f32, 0.0, (b2.z - a2.z) as f32).normalize_or(Vec3::X);
            let across = Vec3::new(-along.z, 0.0, along.x);
            water_rect(&mut cg.water, mid, along * 22.0, across * 450.0);
            for sd in [-1.0f32, 1.0] {
                let c = mid + along * sd * 25.0 - Vec3::Y * 0.2;
                let (a, b) = (along * 3.0, across * 450.0);
                cg.land.quad(c - a - b, c + a - b, c + a + b, c - a + b, rgb(222, 196, 140), Some(c - Vec3::Y * 5.0));
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
    // The finish village: pastel chalets by the lake.
    let fin = &main.frames[main.frames.len() - 1];
    let pastel = [rgb(255, 190, 210), rgb(255, 230, 150), rgb(170, 220, 255)];
    for k in 1..=6 {
        let side = if k % 2 == 0 { 1.0 } else { -1.0 };
        let p = Vec3::new((fin.x + rng.range(-160.0, 60.0)) as f32, VALLEY_Y, (fin.z + side * rng.range(70.0, 140.0)) as f32);
        cg.land.obox(p + Vec3::Y * 11.0, Vec3::X * 15.0, Vec3::Y * 11.0, Vec3::Z * 13.0, pastel[k % 3]);
        cg.ink.obox(p + Vec3::Y * 11.0, Vec3::X * 15.4, Vec3::Y * 11.4, Vec3::Z * 13.4, [0.0; 4]);
        // A pitched roof.
        let (a, b) = (p + Vec3::new(-17.0, 22.0, -15.0), p + Vec3::new(17.0, 22.0, -15.0));
        let (c, d) = (p + Vec3::new(17.0, 22.0, 15.0), p + Vec3::new(-17.0, 22.0, 15.0));
        let (r0, r1) = (p + Vec3::new(-17.0, 31.0, 0.0), p + Vec3::new(17.0, 31.0, 0.0));
        let red = rgb(210, 70, 60);
        let inside = p + Vec3::Y * 24.0;
        cg.land.quad(a, b, r1, r0, red, Some(inside));
        cg.land.quad(d, c, r1, r0, red, Some(inside));
        cg.land.tri(a, d, r0, shade(red, 0.8), Some(inside));
        cg.land.tri(b, c, r1, shade(red, 0.8), Some(inside));
    }
    mtn
}

fn water_rect(g: &mut Geo, c: Vec3, a: Vec3, b: Vec3) {
    let col = [0.16, 0.42, 0.75, 0.82];
    g.quad(c - a - b, c + a - b, c + a + b, c - a + b, col, Some(c - Vec3::Y * 5.0));
}

fn water_disc(g: &mut Geo, c: Vec3, r: f32) {
    let col = [0.3, 0.6, 0.85, 0.8];
    for s in 0..16 {
        let a0 = s as f32 / 16.0 * std::f32::consts::TAU;
        let a1 = (s + 1) as f32 / 16.0 * std::f32::consts::TAU;
        g.tri_up(c, c + Vec3::new(a0.cos(), 0.0, a0.sin()) * r, c + Vec3::new(a1.cos(), 0.0, a1.sin()) * r, col);
    }
}

/// A five-pointed star prism (the pickups), in the XY plane, `thick` deep.
pub fn star_mesh(r: f32, thick: f32) -> Mesh {
    let mut g = Geo::default();
    let pts: Vec<Vec3> = (0..10)
        .map(|i| {
            let a = std::f32::consts::FRAC_PI_2 + i as f32 / 10.0 * std::f32::consts::TAU;
            let rr = if i % 2 == 0 { r } else { r * 0.45 };
            Vec3::new(a.cos() * rr, a.sin() * rr, 0.0)
        })
        .collect();
    let (f, b) = (Vec3::Z * (thick / 2.0), -Vec3::Z * (thick / 2.0));
    let white = [1.0; 4];
    for i in 0..10 {
        let (p, q) = (pts[i], pts[(i + 1) % 10]);
        // Faceted faces: a ridge from each edge to the bulged centre.
        g.tri(f * 1.8, p + f * 0.4, q + f * 0.4, white, Some(Vec3::ZERO));
        g.tri(b * 1.8, p + b * 0.4, q + b * 0.4, white, Some(Vec3::ZERO));
        g.quad(p + f * 0.4, q + f * 0.4, q + b * 0.4, p + b * 0.4, white, Some(Vec3::ZERO));
    }
    g.mesh()
}
