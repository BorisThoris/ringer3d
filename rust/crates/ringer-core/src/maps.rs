//! Generated maps (port of the TS `src/game/maps.ts`). A map is a field, a difficulty and a
//! seed; the generator lays out what you would really find there (books and coins on a desk,
//! cracks and puddles on a street...). Pieces repeat with rotational symmetry round the cross,
//! so no seat gets an easier line. Same spec, same map, on every device: the rng draws happen
//! in exactly the TS order, and `tests/maps.rs` checks every golden map piece for piece.

use std::f64::consts::PI;

use crate::jsmath as m;
use crate::rng::{Rng, hash_string};
use crate::types::{Piece, ZoneEffect, world};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
}

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Easy, Difficulty::Medium, Difficulty::Hard];
    pub fn id(self) -> &'static str {
        match self {
            Difficulty::Easy => "easy",
            Difficulty::Medium => "medium",
            Difficulty::Hard => "hard",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArenaId {
    Desk,
    Culdesac,
    Grass,
    Sand,
    Ice,
    Gravel,
    Minigolf,
}

impl ArenaId {
    pub const ALL: [ArenaId; 7] = [ArenaId::Desk, ArenaId::Culdesac, ArenaId::Grass, ArenaId::Sand, ArenaId::Ice, ArenaId::Gravel, ArenaId::Minigolf];
    pub fn id(self) -> &'static str {
        match self {
            ArenaId::Desk => "desk",
            ArenaId::Culdesac => "culdesac",
            ArenaId::Grass => "grass",
            ArenaId::Sand => "sand",
            ArenaId::Ice => "ice",
            ArenaId::Gravel => "gravel",
            ArenaId::Minigolf => "minigolf",
        }
    }
    pub fn from_id(s: &str) -> Option<ArenaId> {
        ArenaId::ALL.into_iter().find(|a| a.id() == s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapSpec {
    pub arena: ArenaId,
    pub difficulty: Difficulty,
    pub seed: u32,
}

/// Map codes: field, difficulty and seed in five characters, so players can share a map. No vowels
/// (a code never spells a word) and no I, L, O or U to misread. The order of fields, difficulties
/// and letters is part of every code already shared: never change it.
const CODE_CHARS: &[u8; 30] = b"0123456789BCDFGHJKMNPQRSTVWXYZ";
pub const CODE_LEN: usize = 5;
/// Seeds a code can hold (0 to this, exclusive): what Quick match and the Tower draw from.
pub const CODE_SEEDS: u32 = 1_000_000;
const CODE_DIFFS: [Difficulty; 3] = [Difficulty::Easy, Difficulty::Medium, Difficulty::Hard];
const CODE_MAPS: u64 = 7 * 3 * CODE_SEEDS as u64;
/// Spreads neighbouring seeds over unlike codes; the second undoes the first, modulo `CODE_MAPS`.
const CODE_MIX: (u64, u64) = (12_345_679, 15_999_919);

impl MapSpec {
    /// This map's code, or None when its seed is outside the shareable range.
    pub fn code(&self) -> Option<String> {
        if self.seed >= CODE_SEEDS {
            return None;
        }
        let a = ArenaId::ALL.iter().position(|a| *a == self.arena)? as u64;
        let d = CODE_DIFFS.iter().position(|d| *d == self.difficulty)? as u64;
        let mut n = ((a * 3 + d) * CODE_SEEDS as u64 + self.seed as u64) * CODE_MIX.0 % CODE_MAPS;
        let mut out = [0u8; CODE_LEN];
        for c in out.iter_mut().rev() {
            *c = CODE_CHARS[(n % 30) as usize];
            n /= 30;
        }
        Some(out.iter().map(|c| *c as char).collect())
    }

    /// The map a typed code names (any case; spaces and dashes are skipped).
    pub fn from_code(s: &str) -> Option<MapSpec> {
        let mut n = 0u64;
        let mut len = 0;
        for c in s.chars().filter(|c| !c.is_whitespace() && *c != '-') {
            let c = c.to_ascii_uppercase();
            n = n * 30 + CODE_CHARS.iter().position(|k| *k as char == c)? as u64;
            len += 1;
            if len > CODE_LEN {
                return None;
            }
        }
        if len != CODE_LEN || n >= CODE_MAPS {
            return None;
        }
        let n = n * CODE_MIX.1 % CODE_MAPS;
        let kind = (n / CODE_SEEDS as u64) as usize;
        Some(MapSpec { arena: ArenaId::ALL[kind / 3], difficulty: CODE_DIFFS[kind % 3], seed: (n % CODE_SEEDS as u64) as u32 })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapDef {
    pub spec: MapSpec,
    pub name: String,
    pub pieces: Vec<Piece>,
}

const R: f64 = world::RING_RADIUS;
const B: f64 = world::BOUNDARY_RADIUS;
/// Nothing solid near the starting cross (arms reach 1.5) or on the ring line.
const CROSS_CLEAR: f64 = 2.7;
const LINE_CLEAR: f64 = 0.6;
/// Gap left between solid pieces so a marble (and a shooter) can always pass.
const PASSAGE: f64 = 0.5;

struct Budget {
    fold: &'static [usize],
    objects: (usize, usize),
    hazard: f64,
    bumpers: (usize, usize),
    cups: (usize, usize),
    pads: (usize, usize),
    backstops: (usize, usize),
}

fn budget(d: Difficulty) -> Budget {
    match d {
        Difficulty::Easy => Budget { fold: &[2], objects: (0, 2), hazard: 0.45, bumpers: (0, 2), cups: (2, 2), pads: (0, 0), backstops: (2, 2) },
        Difficulty::Medium => Budget { fold: &[2, 4], objects: (2, 4), hazard: 0.75, bumpers: (4, 6), cups: (2, 4), pads: (0, 2), backstops: (2, 4) },
        Difficulty::Hard => Budget { fold: &[4], objects: (4, 8), hazard: 1.0, bumpers: (4, 8), cups: (4, 4), pads: (4, 4), backstops: (4, 4) },
    }
}

/// Each field's backstop: what lies outside its ring (skin, length range, thickness, height).
fn backstop_of(a: ArenaId) -> (&'static str, (f64, f64), f64, f64) {
    match a {
        ArenaId::Desk => ("book", (1.1, 1.5), 0.38, 0.5),
        ArenaId::Culdesac => ("kerbstone", (1.1, 1.5), 0.3, 0.32),
        ArenaId::Grass => ("log", (1.3, 1.8), 0.3, 0.3),
        ArenaId::Sand => ("driftwood", (1.4, 2.0), 0.24, 0.24),
        ArenaId::Ice => ("iceblock", (1.0, 1.4), 0.32, 0.38),
        ArenaId::Gravel => ("slab", (1.0, 1.4), 0.28, 0.25),
        ArenaId::Minigolf => ("rail", (1.2, 1.8), 0.16, 0.36),
    }
}

fn footprint(p: &Piece) -> f64 {
    match p {
        Piece::Wall { len, .. } => len / 2.0,
        Piece::Post { r, .. } | Piece::Bumper { r, .. } | Piece::Hole { r, .. } => *r,
        Piece::Bump { r, .. } => r * 0.8,
        _ => 0.0,
    }
}

fn solid(p: &Piece) -> bool {
    matches!(p, Piece::Wall { .. } | Piece::Post { .. } | Piece::Bumper { .. } | Piece::Hole { .. })
}

fn centre(p: &Piece) -> (f64, f64) {
    match p {
        Piece::Ridge { x1, z1, x2, z2, .. } => ((x1 + x2) / 2.0, (z1 + z2) / 2.0),
        Piece::Wall { x, z, .. } | Piece::Post { x, z, .. } | Piece::Bumper { x, z, .. } | Piece::Bump { x, z, .. } | Piece::Zone { x, z, .. } | Piece::Hole { x, z, .. } => (*x, *z),
    }
}

fn q(v: f64) -> f64 {
    m::round(v * 1000.0) / 1000.0
}

/// Rotate a piece about the centre of the ring.
fn rotate(p: &Piece, a: f64) -> Piece {
    let c = m::cos(a);
    let s = m::sin(a);
    let rx = |x: f64, z: f64| q(x * c - z * s);
    let rz = |x: f64, z: f64| q(x * s + z * c);
    let mut p = p.clone();
    match &mut p {
        Piece::Ridge { x1, z1, x2, z2, .. } => {
            let (a1, b1, a2, b2) = (*x1, *z1, *x2, *z2);
            *x1 = rx(a1, b1);
            *z1 = rz(a1, b1);
            *x2 = rx(a2, b2);
            *z2 = rz(a2, b2);
        }
        Piece::Wall { x, z, a: pa, .. } | Piece::Zone { x, z, a: pa, .. } => {
            let (ox, oz) = (*x, *z);
            *x = rx(ox, oz);
            *z = rz(ox, oz);
            *pa = q(*pa + a);
        }
        Piece::Post { x, z, .. } | Piece::Bumper { x, z, .. } | Piece::Bump { x, z, .. } | Piece::Hole { x, z, .. } => {
            let (ox, oz) = (*x, *z);
            *x = rx(ox, oz);
            *z = rz(ox, oz);
        }
    }
    p
}

fn skin(s: &str) -> Option<String> {
    Some(s.to_string())
}

struct Builder {
    pieces: Vec<Piece>,
    rng: Rng,
    fold: usize,
}

impl Builder {
    /// Polar point (radius, angle) on the field.
    fn at(&self, r: f64, a: f64) -> (f64, f64) {
        (q(m::cos(a) * r), q(m::sin(a) * r))
    }
    /// Somewhere inside the ring, clear of the cross and the line.
    fn in_ring(&mut self) -> (f64, f64) {
        let r = self.rng.range(CROSS_CLEAR + 0.35, R - 0.95);
        let a = self.rng.range(0.0, PI * 2.0);
        self.at(r, a)
    }
    /// Anywhere on the field outside the cross.
    fn anywhere(&mut self, r_min: f64, r_max: f64) -> (f64, f64) {
        let r = self.rng.range(r_min, r_max);
        let a = self.rng.range(0.0, PI * 2.0);
        self.at(r, a)
    }
    fn anywhere_default(&mut self) -> (f64, f64) {
        self.anywhere(2.2, B - 1.4)
    }
    /// How many to place per symmetric copy for a whole-map total.
    fn per(&mut self, total: f64) -> i64 {
        m::floor(total / self.fold as f64 + self.rng.next()) as i64
    }

    fn fits(&self, p: &Piece, staged: &[Piece]) -> bool {
        let (x, z) = centre(p);
        let d = m::hypot2(x, z);
        let f = footprint(p);
        if d + f > B - 0.9 {
            return false;
        }
        let others = || self.pieces.iter().chain(staged.iter());
        if solid(p) {
            if d - f < CROSS_CLEAR {
                return false;
            }
            if (d - R).abs() < f + LINE_CLEAR {
                return false;
            }
            for o in others() {
                if !solid(o) {
                    continue;
                }
                let (cx, cz) = centre(o);
                if m::hypot2(cx - x, cz - z) < f + footprint(o) + PASSAGE {
                    return false;
                }
            }
        } else if let Piece::Zone { r: pr, .. } = p {
            // Patches may reach toward the cross but never sit on it, nor under a standing piece.
            if d - pr < 1.9 {
                return false;
            }
            for o in others() {
                let boost = matches!(o, Piece::Zone { effect: ZoneEffect::Boost, .. });
                if !solid(o) && !boost {
                    continue;
                }
                let (cx, cz) = centre(o);
                let r = if let Piece::Zone { r, .. } = o { *r } else { footprint(o) };
                if m::hypot2(cx - x, cz - z) < pr + r + 0.1 {
                    return false;
                }
            }
        } else if let Piece::Bump { .. } = p {
            if d - f < CROSS_CLEAR - 0.4 {
                return false;
            }
            // Never under the line a shooter knuckles down on.
            if (d - R).abs() < f + 0.3 {
                return false;
            }
            for o in others() {
                if !solid(o) {
                    continue;
                }
                let (cx, cz) = centre(o);
                if m::hypot2(cx - x, cz - z) < f + footprint(o) + 0.1 {
                    return false;
                }
            }
        } else if let Piece::Ridge { x1, z1, x2, z2, .. } = p {
            // A line lying across the knuckle-down spot would be unfair to whoever sits there.
            for (px, pz) in [(*x1, *z1), (*x2, *z2), (x, z)] {
                let dd = m::hypot2(px, pz);
                if (dd - R).abs() < 0.35 || dd < CROSS_CLEAR - 0.6 {
                    return false;
                }
            }
        }
        true
    }

    /// Place `make()` and its rotational copies; retry a few times if it does not fit.
    fn place(&mut self, mut make: impl FnMut(&mut Builder) -> Piece, tries: usize) -> bool {
        for _ in 0..tries {
            let p = make(self);
            let mut staged: Vec<Piece> = Vec::with_capacity(self.fold);
            let mut ok = true;
            for k in 0..self.fold {
                let c = rotate(&p, (k as f64 / self.fold as f64) * PI * 2.0);
                if !self.fits(&c, &staged) {
                    ok = false;
                    break;
                }
                staged.push(c);
            }
            if ok {
                self.pieces.extend(staged);
                return true;
            }
        }
        false
    }

    // ---- Piece makers ----
    /// A lump: a sunk sphere whose cap stands proud.
    fn lump(&mut self, sk: &str, r: f64, sink: f64, at: Option<(f64, f64)>) -> bool {
        let (x, z) = at.unwrap_or_else(|| self.anywhere_default());
        self.place(|_| Piece::Bump { x, z, r: q(r), sink, skin: skin(sk) }, 4)
    }
    fn patch_of(&mut self, sk: &str, effect: ZoneEffect, k: f64, r: (f64, f64), at: Option<fn(&mut Builder) -> (f64, f64)>) -> bool {
        self.place(
            |b| {
                let (x, z) = match at {
                    Some(f) => f(b),
                    None => b.anywhere(2.4, R + 1.5),
                };
                Piece::Zone { x, z, r: q(b.rng.range(r.0, r.1)), effect, a: 0.0, k: Some(k), skin: skin(sk) }
            },
            14,
        )
    }
    /// A straight thing lying on the ground (pencil, twig, ruler edge).
    fn lying(&mut self, sk: &str, len: f64, r: f64) -> bool {
        let (ax, az) = self.anywhere(2.6, R - 0.6);
        self.place(
            |b| {
                let a = b.rng.range(0.0, PI);
                let hx = (m::cos(a) * len) / 2.0;
                let hz = (m::sin(a) * len) / 2.0;
                Piece::Ridge { x1: q(ax - hx), z1: q(az - hz), x2: q(ax + hx), z2: q(az + hz), r, skin: skin(sk) }
            },
            14,
        )
    }
    /// A wandering crack: a few short ridge segments, each turning a little.
    fn crack(&mut self, sk: &str, segs: usize, step: f64, width: f64) {
        let (mut x, mut z) = self.anywhere(2.4, B - 2.0);
        let mut dir = self.rng.range(0.0, PI * 2.0);
        for _ in 0..segs {
            dir += self.rng.range(-0.55, 0.55);
            let nx = q(x + m::cos(dir) * step);
            let nz = q(z + m::sin(dir) * step);
            if m::hypot2(nx, nz) > B - 1.2 {
                break;
            }
            let (x1, z1) = (x, z);
            self.place(|_| Piece::Ridge { x1, z1, x2: nx, z2: nz, r: width, skin: skin(sk) }, 1);
            x = nx;
            z = nz;
        }
    }
    /// Standing objects inside the ring.
    fn post(&mut self, sk: &str, r: (f64, f64), h: f64) -> bool {
        self.place(
            |b| {
                let (x, z) = b.in_ring();
                Piece::Post { x, z, r: q(b.rng.range(r.0, r.1)), h, skin: skin(sk) }
            },
            14,
        )
    }
    /// A backstop just outside the ring, lying across the way out.
    fn backstop(&mut self, sk: &str, len: (f64, f64), thick: f64, h: f64) -> bool {
        self.place(
            |b| {
                let pr = b.rng.range(R + 1.4, R + 3.0);
                let pa = b.rng.range(0.0, PI * 2.0);
                let (x, z) = b.at(pr, pa);
                let l = q(b.rng.range(len.0, len.1));
                Piece::Wall { x, z, len: l, thick, h, a: q(m::atan2(z, x) + PI / 2.0), skin: skin(sk) }
            },
            14,
        )
    }
    fn block(&mut self, sk: &str, len: (f64, f64), thick: f64, h: f64) -> bool {
        self.place(
            |b| {
                let (x, z) = b.in_ring();
                let a = m::atan2(z, x);
                // Mostly across the lines into the cross, sometimes pointing at it.
                let along = b.rng.next() < 0.7;
                let l = q(b.rng.range(len.0, len.1));
                Piece::Wall { x, z, len: l, thick, h, a: q(if along { a + PI / 2.0 } else { a }), skin: skin(sk) }
            },
            14,
        )
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.rng.int(xs.len())]
    }
    /// `n` in the TS: a whole-map total, rounded, split across the copies.
    fn n(&mut self, total: f64) -> i64 {
        self.per(m::round(total))
    }
}

fn count(rng: &mut Rng, (lo, hi): (usize, usize)) -> f64 {
    (lo + rng.int(hi - lo + 1)) as f64
}

/// Build the map for a spec. Same spec, same map, on every device.
pub fn generate_map(spec: MapSpec) -> MapDef {
    let mut rng = Rng::new(hash_string(&format!("{}:{}:{}", spec.arena.id(), spec.difficulty.id(), spec.seed)));
    let bud = budget(spec.difficulty);
    let fold = bud.fold[rng.int(bud.fold.len())];
    let mut b = Builder { pieces: Vec::new(), rng, fold };
    // Ground hazards first, then the standing objects, which find room around them.
    ground(spec.arena, &mut b, bud.hazard);
    let c = count(&mut b.rng, bud.objects);
    let mut i = b.per(c);
    while i > 0 {
        object(spec.arena, &mut b);
        i -= 1;
    }
    if spec.arena == ArenaId::Minigolf {
        course(&mut b, &bud);
    }
    let (sk, len, thick, h) = backstop_of(spec.arena);
    let c = count(&mut b.rng, bud.backstops);
    let mut i = b.per(c);
    while i > 0 {
        b.backstop(sk, len, thick, h);
        i -= 1;
    }
    let name = map_name(spec.arena, &mut b.rng);
    MapDef { spec, name, pieces: b.pieces }
}

/// Repeat `f` `n` times (`for (let i = n; i > 0; i--)`).
fn times(b: &mut Builder, n: i64, mut f: impl FnMut(&mut Builder)) {
    let mut i = n;
    while i > 0 {
        f(b);
        i -= 1;
    }
}

/// The Mini-Golf course's hardware: cups, bumpers (in and beyond the ring), speed pads.
fn course(b: &mut Builder, bud: &Budget) {
    let c = count(&mut b.rng, bud.cups);
    let n = b.per(c);
    times(b, n, |b| {
        b.place(
            |b| {
                let (x, z) = b.in_ring();
                Piece::Hole { x, z, r: 0.3, skin: skin("cup") }
            },
            14,
        );
    });
    let c = count(&mut b.rng, bud.bumpers);
    let n = b.per(c);
    times(b, n, |b| {
        let outside = b.rng.next() < 0.5;
        b.place(
            |b| {
                let (x, z) = if outside { b.anywhere(R + 1.2, B - 2.2) } else { b.in_ring() };
                Piece::Bumper { x, z, r: q(b.rng.range(0.24, 0.34)), skin: skin("bumper") }
            },
            14,
        );
    });
    // Speed pads point round the ring, so they bend shots rather than aim them.
    let c = count(&mut b.rng, bud.pads);
    let n = b.per(c);
    times(b, n, |b| {
        let (x, z) = b.in_ring();
        let a = m::atan2(z, x);
        b.place(|_| Piece::Zone { x, z, r: 0.45, effect: ZoneEffect::Boost, a: q(a + PI / 2.0), k: None, skin: skin("pad") }, 14);
    });
}

fn ground(arena: ArenaId, b: &mut Builder, h: f64) {
    use ZoneEffect::{Slick, Sticky};
    match arena {
        // A desk: loose paper, dropped coins and paperclips, pencils, the odd coffee ring.
        ArenaId::Desk => {
            let n = b.n(2.0 + h * 2.0);
            times(b, n, |b| {
                b.patch_of("paper", Slick, 0.6, (0.8, 1.15), None);
            });
            let n = b.n(2.0 + h * 4.0);
            times(b, n, |b| {
                let s = b.pick(&["coin", "coin", "coin-silver"]);
                b.lump(s, 0.6, 0.96, None);
            });
            let n = b.n(h * 4.0);
            times(b, n, |b| {
                b.lying("paperclip", 0.42, 0.028);
            });
            let n = b.n(1.0 + h * 3.0);
            times(b, n, |b| {
                b.lying("pencil", 1.8, 0.07);
            });
            if h >= 0.75 {
                let n = b.n(2.0);
                times(b, n, |b| {
                    b.patch_of("coffee", Sticky, 1.7, (0.45, 0.65), None);
                });
            }
        }
        // A street: cracks in the slab, puddles, loose stones and bottle caps.
        ArenaId::Culdesac => {
            let n = b.n(1.0 + h * 3.0);
            times(b, n, |b| {
                let segs = 2 + b.rng.int(3);
                b.crack("crack", segs, 1.1, 0.045);
            });
            let n = b.n(h * 4.0);
            times(b, n, |b| {
                b.patch_of("puddle", Slick, 0.35, (0.6, 1.05), None);
            });
            let n = b.n(2.0 + h * 5.0);
            times(b, n, |b| {
                let r = b.rng.range(0.1, 0.16);
                b.lump("stone", r, 0.55, None);
            });
            let n = b.n(h * 3.0);
            times(b, n, |b| {
                b.lump("cap", 0.35, 0.93, None);
            });
        }
        // A back lawn: molehills, mud, fallen twigs.
        ArenaId::Grass => {
            let n = b.n(1.0 + h * 3.0);
            times(b, n, |b| {
                let r = b.rng.range(0.32, 0.45);
                let at = b.anywhere(2.6, B - 2.0);
                b.lump("molehill", r, 0.78, Some(at));
            });
            let n = b.n(1.0 + h * 2.5);
            times(b, n, |b| {
                b.patch_of("mud", Sticky, 2.2, (0.55, 0.9), None);
            });
            let n = b.n(1.0 + h * 4.0);
            times(b, n, |b| {
                let len = b.rng.range(0.6, 1.2);
                b.lying("twig", len, 0.045);
            });
        }
        // A beach: wet sand that grips, shells, pebbles.
        ArenaId::Sand => {
            let n = b.n(1.0 + h * 2.5);
            times(b, n, |b| {
                b.patch_of("wetsand", Sticky, 1.8, (0.7, 1.1), None);
            });
            let n = b.n(2.0 + h * 6.0);
            times(b, n, |b| {
                let r = b.rng.range(0.1, 0.15);
                b.lump("shell", r, 0.55, None);
            });
            let n = b.n(h * 4.0);
            times(b, n, |b| {
                let r = b.rng.range(0.08, 0.12);
                b.lump("pebble", r, 0.6, None);
            });
        }
        // A frozen lake: cracks, black ice, snow drifts, stones frozen in.
        ArenaId::Ice => {
            let n = b.n(1.0 + h * 3.0);
            times(b, n, |b| {
                let segs = 3 + b.rng.int(3);
                b.crack("icecrack", segs, 0.8, 0.035);
            });
            let n = b.n(h * 3.0);
            times(b, n, |b| {
                b.patch_of("blackice", Slick, 0.25, (0.7, 1.2), None);
            });
            let n = b.n(1.0 + h * 2.0);
            times(b, n, |b| {
                b.patch_of("snow", Sticky, 2.6, (0.7, 1.2), Some(|b: &mut Builder| b.anywhere(R + 0.8, B - 2.0)));
            });
            let n = b.n(h * 4.0);
            times(b, n, |b| {
                let r = b.rng.range(0.07, 0.11);
                b.lump("pebble", r, 0.62, None);
            });
        }
        // A gravel pit: beds of pebbles, stray stones everywhere.
        ArenaId::Gravel => {
            let n = b.n(h * 2.4).max(1);
            times(b, n, |b| {
                let cr = b.rng.range(3.0, 4.4);
                let ca = b.rng.range(0.0, PI * 2.0);
                let (cx, cz) = b.at(cr, ca);
                let mut j = m::round(6.0 + h * 4.0) as i64;
                while j > 0 {
                    let a = b.rng.range(0.0, PI * 2.0);
                    let d = m::sqrt(b.rng.next()) * 0.7;
                    let r = b.rng.range(0.07, 0.11);
                    b.lump("pebble", r, 0.64, Some((q(cx + m::cos(a) * d), q(cz + m::sin(a) * d))));
                    j -= 1;
                }
            });
            let n = b.n(12.0 + h * 16.0);
            times(b, n, |b| {
                let r = b.rng.range(0.05, 0.08);
                b.lump("pebble", r, 0.62, None);
            });
        }
        ArenaId::Minigolf => {}
    }
}

fn object(arena: ArenaId, b: &mut Builder) {
    match arena {
        ArenaId::Desk => {
            let r = b.rng.next();
            if r < 0.4 {
                b.block("book", (0.9, 1.3), 0.38, 0.5);
            } else if r < 0.6 {
                b.block("eraser", (0.45, 0.55), 0.25, 0.18);
            } else if r < 0.75 {
                b.block("ruler", (2.2, 2.6), 0.12, 0.05);
            } else if r < 0.9 {
                b.post("mug", (0.34, 0.38), 0.85);
            } else {
                b.post("pot", (0.24, 0.28), 0.6);
            }
        }
        ArenaId::Culdesac => {
            let r = b.rng.next();
            if r < 0.45 {
                b.block("brick", (0.5, 0.55), 0.26, 0.2);
            } else if r < 0.75 {
                b.block("kerbstone", (0.9, 1.2), 0.3, 0.32);
            } else {
                b.post("cone", (0.22, 0.26), 0.8);
            }
        }
        ArenaId::Grass => {
            let r = b.rng.next();
            if r < 0.5 {
                b.post("rock", (0.26, 0.42), 0.4);
            } else if r < 0.75 {
                b.block("log", (1.0, 1.5), 0.3, 0.3);
            } else {
                b.post("flowerpot", (0.28, 0.32), 0.5);
            }
        }
        ArenaId::Sand => {
            let r = b.rng.next();
            if r < 0.4 {
                b.block("driftwood", (1.1, 1.7), 0.24, 0.24);
            } else if r < 0.75 {
                b.post("rock", (0.28, 0.45), 0.42);
            } else {
                b.post("sandcastle", (0.4, 0.46), 0.55);
            }
        }
        ArenaId::Ice => {
            if b.rng.next() < 0.6 {
                b.block("iceblock", (0.7, 1.2), 0.32, 0.38);
            } else {
                b.post("rock", (0.24, 0.36), 0.36);
            }
        }
        ArenaId::Gravel => {
            if b.rng.next() < 0.6 {
                b.post("rock", (0.28, 0.45), 0.45);
            } else {
                b.block("slab", (0.7, 1.1), 0.28, 0.25);
            }
        }
        ArenaId::Minigolf => {
            if b.rng.next() < 0.6 {
                b.block("rail", (0.9, 1.5), 0.16, 0.36);
            } else {
                b.post("railpost", (0.14, 0.18), 0.5);
            }
        }
    }
}

fn map_name(arena: ArenaId, rng: &mut Rng) -> String {
    let (a, n): (&[&str], &[&str]) = match arena {
        ArenaId::Desk => (&["Homework", "Lamp-lit", "Messy", "Midnight", "Inkwell"], &["Desk", "Blotter", "Study", "Drawer", "Ledger"]),
        ArenaId::Culdesac => (&["Kerbside", "Cracked", "Drain", "Sunday", "Dead-end"], &["Slab", "Close", "Street", "Corner", "Drive"]),
        ArenaId::Grass => (&["Molehill", "Muddy", "Back", "Mown", "Daisy"], &["Lawn", "Patch", "Green", "Garden", "Yard"]),
        ArenaId::Sand => (&["Driftwood", "Low-tide", "Shell", "Sunbaked", "Dune"], &["Beach", "Cove", "Shore", "Bay", "Spit"]),
        ArenaId::Ice => (&["Black", "Cracked", "Thin", "Glass", "Snowbound"], &["Ice", "Lake", "Pond", "Floe", "Rink"]),
        ArenaId::Gravel => (&["Pebble", "Loose", "Quarry", "Crunch", "Shingle"], &["Path", "Yard", "Drive", "Pit", "Run"]),
        ArenaId::Minigolf => (&["Windmill", "Pirate", "Neon", "Boardwalk", "Lucky"], &["Links", "Hole", "Course", "Green", "Putt"]),
    };
    let first = a[rng.int(a.len())];
    let second = n[rng.int(n.len())];
    format!("{first} {second}")
}

#[cfg(test)]
mod code_tests {
    use super::*;

    #[test]
    fn every_kind_of_map_survives_its_code() {
        for arena in ArenaId::ALL {
            for difficulty in CODE_DIFFS {
                for seed in [0, 1, 7, 4242, 99_999, 500_000, CODE_SEEDS - 1] {
                    let spec = MapSpec { arena, difficulty, seed };
                    let code = spec.code().unwrap();
                    assert_eq!(code.len(), CODE_LEN);
                    assert_eq!(MapSpec::from_code(&code), Some(spec), "{code}");
                }
            }
        }
    }

    #[test]
    fn codes_are_stable_and_forgiving_to_type() {
        // Shared codes must keep naming the same map: if this fails, old codes broke.
        let spec = MapSpec { arena: ArenaId::Ice, difficulty: Difficulty::Hard, seed: 4242 };
        let code = spec.code().unwrap();
        assert_eq!(code, "DT2K8");
        assert_eq!(MapSpec::from_code(&format!(" {}-{} ", &code[..2].to_lowercase(), &code[2..])), Some(spec));
        assert_eq!(generate_map(MapSpec::from_code(&code).unwrap()), generate_map(spec));
    }

    #[test]
    fn bad_codes_name_no_map() {
        for s in ["", "BCDF", "BCDFGH", "ABCDE", "ZZZZZ", "12\u{e9}45"] {
            assert_eq!(MapSpec::from_code(s), None, "{s}");
        }
        assert_eq!(MapSpec { arena: ArenaId::Desk, difficulty: Difficulty::Easy, seed: CODE_SEEDS }.code(), None);
    }
}
