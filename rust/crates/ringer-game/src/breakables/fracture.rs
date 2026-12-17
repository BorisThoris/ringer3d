//! Pre-fractured procedural solids, generated from a seed.
//!
//! A solid is one or more convex parts. Each part is cut into convex chunks by Voronoi cells
//! (seeds scattered inside the part, every cell clipped by the bisector planes) or by slab cuts
//! (a few tilted, roughly parallel planes: planks and slices). Chunks keep the outer faces in
//! the solid's colour and get the cut faces in a lighter inner colour; every face is flat
//! shaded with its own small shade jitter, so the pieces read chunky.
//!
//! Pure geometry: no Bevy assets, no physics. Same recipe + seed = the same pieces, bit for bit.

use bevy::math::Vec3;
use ringer_core::rng::Rng;

const EPS: f32 = 1e-5;

/// A convex polygon face. `inner`: a cut face (drawn in the lighter inner colour).
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub verts: Vec<Vec3>,
    pub inner: bool,
}

/// A closed convex polyhedron as its faces.
#[derive(Clone, Debug, PartialEq)]
pub struct Convex {
    pub faces: Vec<Face>,
}

impl Convex {
    pub fn points(&self) -> Vec<Vec3> {
        let mut out: Vec<Vec3> = Vec::new();
        for f in &self.faces {
            for v in &f.verts {
                if !out.iter().any(|o| o.distance_squared(*v) < 1e-10) {
                    out.push(*v);
                }
            }
        }
        out
    }

    pub fn centroid(&self) -> Vec3 {
        let p = self.points();
        if p.is_empty() {
            return Vec3::ZERO;
        }
        p.iter().copied().sum::<Vec3>() / p.len() as f32
    }

    /// Volume (fan tetrahedra from an interior point).
    pub fn volume(&self) -> f32 {
        let c = self.centroid();
        let mut v = 0.0;
        for f in &self.faces {
            for i in 1..f.verts.len().saturating_sub(1) {
                let (a, b, d) = (f.verts[0] - c, f.verts[i] - c, f.verts[i + 1] - c);
                v += a.dot(b.cross(d)).abs() / 6.0;
            }
        }
        v
    }

    pub fn translated(&self, by: Vec3) -> Convex {
        Convex { faces: self.faces.iter().map(|f| Face { verts: f.verts.iter().map(|v| *v + by).collect(), inner: f.inner }).collect() }
    }

    /// Is `p` strictly inside (behind every face plane)?
    pub fn contains(&self, p: Vec3) -> bool {
        let c = self.centroid();
        self.faces.iter().all(|f| {
            let n = face_normal(&f.verts);
            let n = if n.dot(f.verts[0] - c) < 0.0 { -n } else { n };
            n.dot(p - f.verts[0]) <= -EPS
        })
    }

    /// Keep the part with `n.x <= d`; the cut gets a cap face (inner). None if nothing is left.
    pub fn clip(&self, n: Vec3, d: f32) -> Option<Convex> {
        let mut faces = Vec::new();
        let mut on_plane: Vec<Vec3> = Vec::new();
        for f in &self.faces {
            let k = clip_poly(&f.verts, n, d, &mut on_plane);
            if k.len() >= 3 {
                faces.push(Face { verts: k, inner: f.inner });
            }
        }
        if faces.is_empty() {
            return None;
        }
        // The cap: the points the faces left on the plane, wound around +n (outward here).
        let mut cap: Vec<Vec3> = Vec::new();
        for p in on_plane {
            if !cap.iter().any(|q| q.distance_squared(p) < 1e-9) {
                cap.push(p);
            }
        }
        if cap.len() >= 3 {
            let c = cap.iter().copied().sum::<Vec3>() / cap.len() as f32;
            let (u, w) = basis(n);
            cap.sort_by(|a, b| {
                let (pa, pb) = (*a - c, *b - c);
                let aa = pa.dot(w).atan2(pa.dot(u));
                let ab = pb.dot(w).atan2(pb.dot(u));
                aa.partial_cmp(&ab).unwrap_or(std::cmp::Ordering::Equal)
            });
            if face_normal(&cap).dot(n) < 0.0 {
                cap.reverse();
            }
            faces.push(Face { verts: cap, inner: true });
        }
        let out = Convex { faces };
        if out.volume() < 1e-7 { None } else { Some(out) }
    }
}

fn basis(n: Vec3) -> (Vec3, Vec3) {
    let a = if n.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    let u = n.cross(a).normalize();
    (u, n.cross(u))
}

/// Newell's normal (its direction follows the winding).
fn face_normal(v: &[Vec3]) -> Vec3 {
    let mut n = Vec3::ZERO;
    for i in 0..v.len() {
        let (a, b) = (v[i], v[(i + 1) % v.len()]);
        n += Vec3::new((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y));
    }
    n.normalize_or_zero()
}

/// Sutherland-Hodgman against one plane, keeping `n.x <= d`; points made on the plane are
/// also pushed to `on_plane` (for the cap).
fn clip_poly(v: &[Vec3], n: Vec3, d: f32, on_plane: &mut Vec<Vec3>) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(v.len() + 2);
    for i in 0..v.len() {
        let (a, b) = (v[i], v[(i + 1) % v.len()]);
        let (sa, sb) = (n.dot(a) - d, n.dot(b) - d);
        if sa <= EPS {
            out.push(a);
            if sa.abs() <= EPS {
                on_plane.push(a);
            }
        }
        if (sa < -EPS && sb > EPS) || (sa > EPS && sb < -EPS) {
            let t = sa / (sa - sb);
            let p = a + (b - a) * t;
            out.push(p);
            on_plane.push(p);
        }
    }
    out
}

/// The solids props are made of (all convex; a toy is a few of them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Half extents.
    Box(Vec3),
    /// An n-sided upright prism: radius, half height (n = 8..12 reads as a drum or can).
    Prism { sides: u32, r: f32, hh: f32 },
    /// An n-sided pyramid (a cone): base radius, height; base at y = -h/2.
    Pyramid { sides: u32, r: f32, h: f32 },
    /// A ramp: half extents, the high side at -x.
    Wedge(Vec3),
}

impl Shape {
    pub fn convex(&self) -> Convex {
        match *self {
            Shape::Box(h) => {
                let c = |x: f32, y: f32, z: f32| Vec3::new(x * h.x, y * h.y, z * h.z);
                let q = |a: Vec3, b: Vec3, cc: Vec3, d: Vec3| Face { verts: vec![a, b, cc, d], inner: false };
                orient(Convex {
                    faces: vec![
                        q(c(1., -1., -1.), c(1., 1., -1.), c(1., 1., 1.), c(1., -1., 1.)),
                        q(c(-1., -1., 1.), c(-1., 1., 1.), c(-1., 1., -1.), c(-1., -1., -1.)),
                        q(c(-1., 1., -1.), c(-1., 1., 1.), c(1., 1., 1.), c(1., 1., -1.)),
                        q(c(-1., -1., 1.), c(-1., -1., -1.), c(1., -1., -1.), c(1., -1., 1.)),
                        q(c(-1., -1., 1.), c(1., -1., 1.), c(1., 1., 1.), c(-1., 1., 1.)),
                        q(c(1., -1., -1.), c(-1., -1., -1.), c(-1., 1., -1.), c(1., 1., -1.)),
                    ],
                })
            }
            Shape::Prism { sides, r, hh } => {
                let n = sides.max(3) as usize;
                let ring = |y: f32| -> Vec<Vec3> {
                    (0..n)
                        .map(|i| {
                            let a = i as f32 / n as f32 * std::f32::consts::TAU;
                            Vec3::new(a.cos() * r, y, a.sin() * r)
                        })
                        .collect()
                };
                let (top, bot) = (ring(hh), ring(-hh));
                let mut faces = vec![Face { verts: top.clone(), inner: false }, Face { verts: bot.clone(), inner: false }];
                for i in 0..n {
                    let j = (i + 1) % n;
                    faces.push(Face { verts: vec![bot[i], top[i], top[j], bot[j]], inner: false });
                }
                orient(Convex { faces })
            }
            Shape::Pyramid { sides, r, h } => {
                let n = sides.max(3) as usize;
                let base: Vec<Vec3> = (0..n)
                    .map(|i| {
                        let a = i as f32 / n as f32 * std::f32::consts::TAU;
                        Vec3::new(a.cos() * r, -h / 2.0, a.sin() * r)
                    })
                    .collect();
                let apex = Vec3::new(0.0, h / 2.0, 0.0);
                let mut faces = vec![Face { verts: base.clone(), inner: false }];
                for i in 0..n {
                    faces.push(Face { verts: vec![base[i], apex, base[(i + 1) % n]], inner: false });
                }
                orient(Convex { faces })
            }
            Shape::Wedge(h) => {
                // Bottom rectangle, the tall edge along -x.
                let (a, b) = (Vec3::new(-h.x, -h.y, -h.z), Vec3::new(h.x, -h.y, -h.z));
                let (d, e) = (Vec3::new(-h.x, -h.y, h.z), Vec3::new(h.x, -h.y, h.z));
                let (c, f) = (Vec3::new(-h.x, h.y, -h.z), Vec3::new(-h.x, h.y, h.z));
                orient(Convex {
                    faces: vec![
                        Face { verts: vec![a, b, c], inner: false },
                        Face { verts: vec![d, f, e], inner: false },
                        Face { verts: vec![a, d, e, b], inner: false },
                        Face { verts: vec![a, c, f, d], inner: false },
                        Face { verts: vec![b, e, f, c], inner: false },
                    ],
                })
            }
        }
    }
}

/// Wind every face outward (around the centroid).
fn orient(mut c: Convex) -> Convex {
    let ctr = c.centroid();
    for f in &mut c.faces {
        let fc = f.verts.iter().copied().sum::<Vec3>() / f.verts.len() as f32;
        if face_normal(&f.verts).dot(fc - ctr) < 0.0 {
            f.verts.reverse();
        }
    }
    c
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Voronoi cells: irregular chunks.
    Chunks,
    /// Tilted slab cuts: planks and slices.
    Slabs,
}

/// One convex part of a solid, placed in the solid's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub shape: Shape,
    pub offset: Vec3,
    pub color: u32,
}

/// A piece ready to draw and collide: geometry relative to `center` (its spot in the solid).
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub center: Vec3,
    pub hull: Vec<Vec3>,
    pub mesh: MeshData,
    pub volume: f32,
}

/// Flat-shaded triangles with vertex colours (linear RGBA).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshData {
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub col: Vec<[f32; 4]>,
}

impl MeshData {
    pub fn tris(&self) -> usize {
        self.pos.len() / 3
    }
}

pub fn srgb_lin(hex: u32) -> [f32; 3] {
    let f = |c: u32| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    [f((hex >> 16) & 255), f((hex >> 8) & 255), f(hex & 255)]
}

/// The lighter inner colour of a cut (fresh, unweathered material).
pub fn inner_of(hex: u32) -> [f32; 3] {
    let c = srgb_lin(hex);
    [c[0] * 0.45 + 0.55 * 0.92, c[1] * 0.45 + 0.55 * 0.86, c[2] * 0.45 + 0.55 * 0.74]
}

/// Draw a convex (relative to `origin`): one flat colour per face, jittered by `rng`.
pub fn mesh_of(c: &Convex, origin: Vec3, color: u32, rng: &mut Rng, out: &mut MeshData) {
    let outer = srgb_lin(color);
    let inner = inner_of(color);
    let ctr = c.centroid();
    for f in &c.faces {
        if f.verts.len() < 3 {
            continue;
        }
        let mut n = face_normal(&f.verts);
        let fc = f.verts.iter().copied().sum::<Vec3>() / f.verts.len() as f32;
        let flip = n.dot(fc - ctr) < 0.0;
        if flip {
            n = -n;
        }
        let base = if f.inner { inner } else { outer };
        let k = 1.0 + rng.range(-0.07, 0.07) as f32;
        let col = [base[0] * k, base[1] * k, base[2] * k, 1.0];
        let v = &f.verts;
        for i in 1..v.len() - 1 {
            // Counter-clockwise seen from outside (Bevy's front faces).
            let tri = if flip { [v[0], v[i + 1], v[i]] } else { [v[0], v[i], v[i + 1]] };
            for p in tri {
                out.pos.push((p - origin).to_array());
                out.nrm.push(n.to_array());
                out.col.push(col);
            }
        }
    }
}

fn bounds(pts: &[Vec3]) -> (Vec3, Vec3) {
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for p in pts {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    (lo, hi)
}

/// Seeds for Voronoi cells, inside the part (rejection sampled; deterministic).
fn seeds_inside(c: &Convex, n: usize, rng: &mut Rng) -> Vec<Vec3> {
    let (lo, hi) = bounds(&c.points());
    let spread = (hi - lo).min_element() * 0.12;
    let mut out: Vec<Vec3> = Vec::new();
    let mut tries = 0;
    while out.len() < n && tries < n * 80 {
        tries += 1;
        let p = Vec3::new(rng.range(lo.x as f64, hi.x as f64) as f32, rng.range(lo.y as f64, hi.y as f64) as f32, rng.range(lo.z as f64, hi.z as f64) as f32);
        if c.contains(p) && out.iter().all(|q| q.distance(p) > spread) {
            out.push(p);
        }
    }
    if out.is_empty() {
        out.push(c.centroid());
    }
    out
}

/// Cut a convex into about `n` convex chunks.
pub fn fracture_convex(c: &Convex, n: usize, style: Style, rng: &mut Rng) -> Vec<Convex> {
    if n <= 1 {
        return vec![c.clone()];
    }
    match style {
        Style::Chunks => {
            let seeds = seeds_inside(c, n, rng);
            let mut out = Vec::new();
            for (i, si) in seeds.iter().enumerate() {
                let mut cell = Some(c.clone());
                for (j, sj) in seeds.iter().enumerate() {
                    if i == j {
                        continue;
                    }
                    let Some(cc) = cell.take() else { break };
                    let nn = (*sj - *si).normalize_or_zero();
                    if nn == Vec3::ZERO {
                        cell = Some(cc);
                        continue;
                    }
                    cell = cc.clip(nn, nn.dot((*si + *sj) * 0.5));
                }
                if let Some(cc) = cell {
                    out.push(cc);
                }
            }
            out
        }
        Style::Slabs => {
            let pts = c.points();
            let (blo, bhi) = bounds(&pts);
            let e = bhi - blo;
            // Slice across the longest side, tilted a little.
            let base = if e.x >= e.y && e.x >= e.z { Vec3::X } else if e.y >= e.z { Vec3::Y } else { Vec3::Z };
            let jitter = |rng: &mut Rng, k: f64| Vec3::new(rng.range(-k, k) as f32, rng.range(-k, k) as f32, rng.range(-k, k) as f32);
            let axis = (base + jitter(rng, 0.2)).normalize();
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for p in &pts {
                lo = lo.min(axis.dot(*p));
                hi = hi.max(axis.dot(*p));
            }
            let mid = c.centroid();
            let mut rest = Some(c.clone());
            let mut out = Vec::new();
            for k in 1..n {
                let Some(r) = rest.take() else { break };
                let t = (k as f32 + rng.range(-0.3, 0.3) as f32) / n as f32;
                let tilt = (axis + jitter(rng, 0.16)).normalize();
                // The plane through the point at depth t along the axis (from the middle).
                let at = mid + axis * (lo + (hi - lo) * t - axis.dot(mid));
                let d = tilt.dot(at);
                if let Some(a) = r.clip(tilt, d) {
                    out.push(a);
                }
                rest = r.clip(-tilt, -d);
            }
            if let Some(r) = rest {
                out.push(r);
            }
            out
        }
    }
}

/// A solid and its pieces, both ready to draw (the intact mesh is drawn while it stands).
#[derive(Clone, Debug, PartialEq)]
pub struct Fractured {
    pub intact: MeshData,
    /// Hull points of each part (the intact body's colliders), in the solid's frame.
    pub intact_hulls: Vec<Vec<Vec3>>,
    pub pieces: Vec<Piece>,
    /// A coarse cut of the same solid, for when the body budget is tight.
    pub coarse: Vec<Piece>,
    pub volume: f32,
}

/// Build a solid from parts and cut every part (about `n` pieces per part; `coarse` per part
/// for the budget fallback). Same inputs = the same output.
pub fn fracture(parts: &[Part], n: usize, coarse: usize, style: Style, seed: u32) -> Fractured {
    let mut rng = Rng::new(seed.max(1));
    let mut intact = MeshData::default();
    let mut hulls = Vec::new();
    let mut volume = 0.0;
    for p in parts {
        let c = p.shape.convex().translated(p.offset);
        mesh_of(&c, Vec3::ZERO, p.color, &mut rng, &mut intact);
        hulls.push(c.points());
        volume += c.volume();
    }
    let cut = |count: usize, rng: &mut Rng| -> Vec<Piece> {
        let mut out = Vec::new();
        for p in parts {
            let c = p.shape.convex().translated(p.offset);
            for chunk in fracture_convex(&c, count, style, rng) {
                let center = chunk.centroid();
                let mut mesh = MeshData::default();
                mesh_of(&chunk, center, p.color, rng, &mut mesh);
                let hull = chunk.points().into_iter().map(|v| v - center).collect();
                out.push(Piece { center, hull, volume: chunk.volume(), mesh });
            }
        }
        out
    };
    let pieces = cut(n, &mut rng);
    let coarse = cut(coarse.max(1), &mut rng);
    Fractured { intact, intact_hulls: hulls, pieces, coarse, volume }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_box_keeps_its_volume() {
        let parts = [Part { shape: Shape::Box(Vec3::new(0.3, 0.2, 0.25)), offset: Vec3::ZERO, color: 0xc0392b }];
        let f = fracture(&parts, 9, 3, Style::Chunks, 42);
        let total: f32 = f.pieces.iter().map(|p| p.volume).sum();
        assert!((total - f.volume).abs() / f.volume < 0.02, "pieces {total} vs solid {}", f.volume);
        assert!(f.pieces.len() >= 5, "{} pieces", f.pieces.len());
        let total: f32 = f.coarse.iter().map(|p| p.volume).sum();
        assert!((total - f.volume).abs() / f.volume < 0.02);
    }

    #[test]
    fn slabs_and_prisms_cut_cleanly() {
        for shape in [Shape::Prism { sides: 10, r: 0.2, hh: 0.3 }, Shape::Wedge(Vec3::new(0.3, 0.15, 0.2)), Shape::Pyramid { sides: 6, r: 0.25, h: 0.5 }] {
            for style in [Style::Chunks, Style::Slabs] {
                let parts = [Part { shape, offset: Vec3::ZERO, color: 0x2e6fb5 }];
                let f = fracture(&parts, 6, 2, style, 7);
                let total: f32 = f.pieces.iter().map(|p| p.volume).sum();
                assert!((total - f.volume).abs() / f.volume < 0.03, "{shape:?} {style:?}: {total} vs {}", f.volume);
                assert!(f.pieces.iter().all(|p| p.hull.len() >= 4 && p.mesh.tris() >= 4));
            }
        }
    }
}
