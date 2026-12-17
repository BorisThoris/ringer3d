//! The props: generic toys made in code (block towers, domino runs, a jointed wooden
//! mannequin, tin-can pyramids, crate stacks, a sand tower), and which of them stand around
//! each of the seven fields.
//!
//! They stand in the strip between the ring and the bank (outside the ring, where knocked-out
//! marbles roll), away from both seats and the camera behind them, and clear of the map's
//! pieces. Everything here is cosmetic: placed in the breakables' own physics world only.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::math::{Quat, Vec3};
use ringer_core::{maps::ArenaId, rng::Rng};

use super::fracture::{Part, Shape, Style};
use super::world::{DebrisWorld, ObjId, Recipe};

/// The kinds of prop set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PropKind {
    /// A stack of chunky blocks with a roof wedge on top.
    BlockTower,
    /// A curving run of dominoes: knock the first, they all go.
    DominoRun,
    /// A wooden artist's mannequin on a stand: sways back when nudged, loses limbs when hit hard.
    Mannequin,
    /// Tin cans in a 3-2-1 pyramid.
    CanPyramid,
    /// Two crates and a plank lid, split along the grain.
    CrateStack,
    /// A round tower with a cone roof (sand, ice, stone).
    RoundTower,
}

/// A set to stand: what, its colours, how big.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropSet {
    pub kind: PropKind,
    pub colors: [u32; 4],
    pub scale: f32,
}

const fn set(kind: PropKind, colors: [u32; 4], scale: f32) -> PropSet {
    PropSet { kind, colors, scale }
}

/// Each field's prop sets, in the order they are placed (Low quality stands the first few).
pub fn arena_sets(a: ArenaId) -> &'static [PropSet] {
    use PropKind::*;
    match a {
        // A school desk: toy blocks, dominoes, the drawing mannequin, a pencil-pot of cans.
        ArenaId::Desk => const { &[
            set(BlockTower, [0xd8453a, 0x2f6fb8, 0xf0c23a, 0x3d9a4f], 1.0),
            set(Mannequin, [0xd9b38c, 0xc49a6c, 0x8a5634, 0x5a3a22], 1.0),
            set(DominoRun, [0xf4efe6, 0x22202a, 0xf4efe6, 0x22202a], 1.0),
            set(CanPyramid, [0xc9ced6, 0xd8453a, 0x2f6fb8, 0xf0c23a], 1.0),
            set(CrateStack, [0xb07a45, 0x9a6638, 0xc48b52, 0x7d5230], 0.8),
        ] },
        ArenaId::Culdesac => const { &[
            set(CrateStack, [0xb07a45, 0x9a6638, 0xc48b52, 0x7d5230], 1.0),
            set(CanPyramid, [0xd8453a, 0x3d9a4f, 0xf0c23a, 0xc9ced6], 1.0),
            set(DominoRun, [0xb5523b, 0xa34a35, 0xc25e45, 0x9c4430], 1.1),
            set(Mannequin, [0xd9b38c, 0xc49a6c, 0x8a5634, 0x5a3a22], 1.0),
            set(BlockTower, [0xc9c3b8, 0xa39a8f, 0xb5523b, 0x8a8278], 1.0),
        ] },
        ArenaId::Grass => const { &[
            set(BlockTower, [0xc0623a, 0xd9794f, 0xb05530, 0x3f8a2e], 1.0),
            set(Mannequin, [0xd9b38c, 0xc49a6c, 0x8a5634, 0x5a3a22], 1.0),
            set(CrateStack, [0xb07a45, 0x9a6638, 0xc48b52, 0x7d5230], 0.9),
            set(DominoRun, [0xf4efe6, 0xd8453a, 0xf4efe6, 0xd8453a], 1.0),
        ] },
        ArenaId::Sand => const { &[
            set(RoundTower, [0xd6b67f, 0xcaa56c, 0xe2c48f, 0xb8955c], 1.0),
            set(RoundTower, [0xd6b67f, 0xcaa56c, 0xe2c48f, 0xb8955c], 0.7),
            set(CanPyramid, [0xd8453a, 0x2f6fb8, 0xf0c23a, 0x3d9a4f], 0.9),
            set(BlockTower, [0xd6b67f, 0xcaa56c, 0xe2c48f, 0xb8955c], 0.9),
        ] },
        ArenaId::Ice => const { &[
            set(BlockTower, [0xbfe3f5, 0xa6d4ef, 0xd8eef9, 0x8cc4e6], 1.1),
            set(RoundTower, [0xe6f3fb, 0xbfe3f5, 0xf7fbfe, 0xa6d4ef], 1.0),
            set(Mannequin, [0xe6f3fb, 0xbfe3f5, 0x8cc4e6, 0x5d8fb3], 1.0),
            set(DominoRun, [0xbfe3f5, 0x8cc4e6, 0xbfe3f5, 0x8cc4e6], 1.0),
        ] },
        ArenaId::Gravel => const { &[
            set(CrateStack, [0x8f877d, 0x7d766d, 0x9c9286, 0x6b655d], 1.0),
            set(BlockTower, [0x8f877d, 0x7d766d, 0x9c9286, 0x6b655d], 1.0),
            set(CanPyramid, [0xc9ced6, 0xa8b0bb, 0xd8453a, 0x8f877d], 1.0),
            set(Mannequin, [0xd9b38c, 0xc49a6c, 0x8a5634, 0x5a3a22], 1.0),
        ] },
        ArenaId::Minigolf => const { &[
            set(DominoRun, [0xff5a5f, 0x2ec4b6, 0xffbf3c, 0x6b5bd6], 1.0),
            set(BlockTower, [0xff5a5f, 0x2ec4b6, 0xffbf3c, 0x6b5bd6], 1.0),
            set(Mannequin, [0xff5a5f, 0xffbf3c, 0x2ec4b6, 0x6b5bd6], 1.0),
            set(CanPyramid, [0xff5a5f, 0x2ec4b6, 0xffbf3c, 0xc9ced6], 1.0),
        ] },
    }
}

/// How many sets stand at each level.
pub fn sets_for(level_high: bool) -> usize {
    if level_high { 5 } else { 2 }
}

/// Where a set may stand: (radius, angle). Outside the ring (5.5), inside the bank (13), at
/// least `SEAT_CLEAR` rad from every seat (the shooter's lag line and the camera behind it).
pub fn slots(seats: &[f32], n: usize, rng: &mut Rng) -> Vec<(f32, f32)> {
    const SEAT_CLEAR: f32 = 0.75;
    let mut out = Vec::new();
    let mut tries = 0;
    let base = rng.next() as f32 * TAU;
    while out.len() < n && tries < 400 {
        tries += 1;
        let a = base + tries as f32 * 2.39996 + rng.range(-0.1, 0.1) as f32;
        let a = a.rem_euclid(TAU);
        let near_seat = seats.iter().any(|s| {
            let d = (a - s).rem_euclid(TAU);
            d.min(TAU - d) < SEAT_CLEAR
        });
        if near_seat {
            continue;
        }
        let r = rng.range(9.0, 11.6) as f32;
        let p = Vec3::new(a.cos() * r, 0.0, a.sin() * r);
        if out.iter().any(|(rr, aa): &(f32, f32)| Vec3::new(aa.cos() * rr, 0.0, aa.sin() * rr).distance(p) < 2.6) {
            continue;
        }
        out.push((r, a));
    }
    out
}

fn bx(h: Vec3, color: u32) -> Part {
    Part { shape: Shape::Box(h), offset: Vec3::ZERO, color }
}

/// Densities: light toys, so a marble bowls them over.
const WOOD: f32 = 0.6;
const TIN: f32 = 0.4;

/// The force (N) a contact needs to shatter a solid of `mass` (a jolt of `dv` m/s in a tick).
fn break_force(mass: f32, dv: f32) -> f32 {
    mass * dv * 60.0
}

/// Stand one set at `at`, facing the field centre. Returns the objects (for tests and demos).
pub fn spawn_set(w: &mut DebrisWorld, s: &PropSet, at: Vec3, seed: u32, set_id: u32, fine: usize) -> Vec<ObjId> {
    let mut rng = Rng::new(seed.max(1));
    let face = Quat::from_rotation_y(-(at.z.atan2(at.x)) + FRAC_PI_2 + PI);
    let k = s.scale;
    let mut ids = Vec::new();
    let coarse = 3;
    let mut put = |w: &mut DebrisWorld, parts: Vec<Part>, style: Style, local: Vec3, rot: Quat, density: f32, dv: Option<f32>, seed: u32| -> Option<ObjId> {
        let kit = w.kit(&Recipe { parts, fine, coarse, style, seed });
        let mass = kit.volume * density;
        let id = w.place(kit, at + face * local, face * rot, density, dv.map(|dv| break_force(mass, dv)), set_id)?;
        ids.push(id);
        Some(id)
    };
    match s.kind {
        PropKind::BlockTower => {
            let e = 0.17 * k;
            let mut y = e;
            for lvl in 0..4 {
                let c = s.colors[lvl % 4];
                for i in 0..2 {
                    let off = if lvl % 2 == 0 { Vec3::new((i as f32 - 0.5) * 2.05 * e, y, 0.0) } else { Vec3::new(0.0, y, (i as f32 - 0.5) * 2.05 * e) };
                    put(w, vec![bx(Vec3::splat(e), c)], Style::Chunks, off, Quat::IDENTITY, WOOD, Some(3.2), seed.wrapping_add(lvl as u32 * 7 + i));
                }
                y += 2.0 * e + 0.002;
            }
            let roof = Part { shape: Shape::Wedge(Vec3::new(e * 2.0, e * 0.9, e)), offset: Vec3::ZERO, color: s.colors[0] };
            put(w, vec![roof], Style::Chunks, Vec3::new(0.0, y + e * 0.9, 0.0), Quat::IDENTITY, WOOD, Some(3.0), seed ^ 0x77);
        }
        PropKind::DominoRun => {
            let n = 12;
            let h = Vec3::new(0.035, 0.2, 0.11) * k;
            for i in 0..n {
                let t = i as f32 / (n - 1) as f32;
                // An S along the strip, each tile turned to follow it.
                let x = (t - 0.5) * 2.6 * k;
                let z = (t * PI * 1.5).sin() * 0.45 * k;
                let dz = (t * PI * 1.5).cos() * 0.45 * k * PI * 1.5 / (2.6 * k);
                let yaw = -dz.atan();
                let c = s.colors[i % 2];
                put(w, vec![bx(h, c)], Style::Slabs, Vec3::new(x, h.y, z), Quat::from_rotation_y(yaw), WOOD, Some(4.5), seed.wrapping_add(i as u32));
            }
        }
        PropKind::CanPyramid => {
            let r = 0.1 * k;
            let hh = 0.13 * k;
            let mut y = hh;
            for (row, count) in [3, 2, 1].into_iter().enumerate() {
                for i in 0..count {
                    let x = (i as f32 - (count as f32 - 1.0) / 2.0) * r * 2.08;
                    let c = s.colors[(row + i) % 4];
                    let can = vec![
                        Part { shape: Shape::Prism { sides: 10, r, hh: hh * 0.86 }, offset: Vec3::ZERO, color: c },
                        Part { shape: Shape::Prism { sides: 10, r: r * 0.94, hh: hh * 0.07 }, offset: Vec3::new(0.0, hh * 0.93, 0.0), color: s.colors[0] },
                        Part { shape: Shape::Prism { sides: 10, r: r * 0.94, hh: hh * 0.07 }, offset: Vec3::new(0.0, -hh * 0.93, 0.0), color: s.colors[0] },
                    ];
                    put(w, can, Style::Chunks, Vec3::new(x, y, 0.0), Quat::IDENTITY, TIN, Some(3.5), seed.wrapping_add(row as u32 * 11 + i as u32));
                }
                y += hh * 2.0 + 0.003;
            }
        }
        PropKind::CrateStack => {
            let e = 0.24 * k;
            let crate_parts = |c: u32, c2: u32| -> Vec<Part> {
                // A box with darker corner posts (still convex parts, cut along the grain).
                let mut v = vec![Part { shape: Shape::Box(Vec3::splat(e * 0.92)), offset: Vec3::ZERO, color: c }];
                for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    v.push(Part { shape: Shape::Box(Vec3::new(e * 0.1, e, e * 0.1)), offset: Vec3::new(sx * e * 0.92, 0.0, sz * e * 0.92), color: c2 });
                }
                v
            };
            put(w, crate_parts(s.colors[0], s.colors[3]), Style::Slabs, Vec3::new(-e * 1.05, e, 0.0), Quat::from_rotation_y(0.1), WOOD, Some(3.0), seed);
            put(w, crate_parts(s.colors[2], s.colors[3]), Style::Slabs, Vec3::new(e * 1.1, e, 0.05), Quat::from_rotation_y(-0.15), WOOD, Some(3.0), seed ^ 1);
            put(w, crate_parts(s.colors[1], s.colors[3]), Style::Slabs, Vec3::new(0.0, e * 3.02, 0.0), Quat::from_rotation_y(0.4), WOOD, Some(3.0), seed ^ 2);
        }
        PropKind::RoundTower => {
            let r = 0.32 * k;
            let mut y = 0.0;
            for lvl in 0..3 {
                let hh = 0.17 * k;
                let rr = r * (1.0 - lvl as f32 * 0.14);
                let ring = vec![Part { shape: Shape::Prism { sides: 9, r: rr, hh }, offset: Vec3::ZERO, color: s.colors[lvl % 4] }];
                put(w, ring, Style::Chunks, Vec3::new(0.0, y + hh, 0.0), Quat::from_rotation_y(rng.range(0.0, 1.0) as f32), WOOD * 0.8, Some(2.6), seed.wrapping_add(lvl as u32));
                y += hh * 2.0 + 0.002;
            }
            let cone = vec![Part { shape: Shape::Pyramid { sides: 9, r: r * 0.72, h: 0.42 * k }, offset: Vec3::ZERO, color: s.colors[3] }];
            put(w, cone, Style::Chunks, Vec3::new(0.0, y + 0.21 * k, 0.0), Quat::IDENTITY, WOOD * 0.8, Some(2.6), seed ^ 0x33);
        }
        PropKind::Mannequin => {
            ids.extend(mannequin(w, s, at, face, seed, set_id, fine));
        }
    }
    ids
}

/// The jointed mannequin: a stand, hips, chest, head and four limbs on springy ball joints.
/// Limbs snap off at their joints on a hard hit; the chest shatters on a harder one.
fn mannequin(w: &mut DebrisWorld, s: &PropSet, at: Vec3, face: Quat, seed: u32, set_id: u32, fine: usize) -> Vec<ObjId> {
    let k = s.scale;
    let (wood, dark, stand) = (s.colors[0], s.colors[1], s.colors[2]);
    let mut ids = Vec::new();
    let mut part = |w: &mut DebrisWorld, shape: Shape, color: u32, local: Vec3, dv: Option<f32>, density: f32, salt: u32| -> Option<ObjId> {
        let kit = w.kit(&Recipe { parts: vec![Part { shape, offset: Vec3::ZERO, color }], fine: fine.min(6), coarse: 2, style: Style::Chunks, seed: seed.wrapping_add(salt) });
        let mass = kit.volume * density;
        let id = w.place(kit, at + face * local, face, density, dv.map(|dv| break_force(mass, dv)), set_id)?;
        ids.push(id);
        Some(id)
    };
    let limb = |r: f32, len: f32| Shape::Prism { sides: 6, r, hh: len / 2.0 };
    let base_h = 0.05 * k;
    let Some(base) = part(w, Shape::Prism { sides: 10, r: 0.22 * k, hh: base_h }, stand, Vec3::new(0.0, base_h, 0.0), None, 3.0, 1) else { return ids };
    let pole_len = 0.32 * k;
    let pole_y = base_h * 2.0 + pole_len / 2.0;
    let Some(pole) = part(w, limb(0.025 * k, pole_len), dark, Vec3::new(0.0, pole_y, 0.0), None, 1.0, 2) else { return ids };
    let hip_y = pole_y + pole_len / 2.0 + 0.06 * k;
    let Some(hips) = part(w, Shape::Box(Vec3::new(0.11, 0.06, 0.07) * k), wood, Vec3::new(0.0, hip_y, 0.0), None, WOOD, 3) else { return ids };
    let chest_y = hip_y + 0.06 * k + 0.17 * k;
    let Some(chest) = part(w, Shape::Box(Vec3::new(0.13, 0.15, 0.08) * k), wood, Vec3::new(0.0, chest_y, 0.0), Some(7.0), WOOD, 4) else { return ids };
    let head_y = chest_y + 0.15 * k + 0.13 * k;
    let head = part(w, Shape::Prism { sides: 8, r: 0.09 * k, hh: 0.1 * k }, wood, Vec3::new(0.0, head_y, 0.0), None, WOOD, 5);
    let arm_len = 0.3 * k;
    let shoulder_y = chest_y + 0.12 * k;
    let arm_x = 0.13 * k + 0.035 * k;
    // The stand's pole is its leg (a drawing mannequin); the arms hang from the shoulders.
    let arm_l = part(w, limb(0.032 * k, arm_len), wood, Vec3::new(-arm_x, shoulder_y - arm_len / 2.0, 0.0), None, WOOD, 6);
    let arm_r = part(w, limb(0.032 * k, arm_len), wood, Vec3::new(arm_x, shoulder_y - arm_len / 2.0, 0.0), None, WOOD, 7);
    let arms = [arm_l, arm_r];
    let wj = |w: &mut DebrisWorld, a: Option<ObjId>, b: Option<ObjId>, y: f32, x: f32, stiff: f32, limit: f32| {
        if let (Some(a), Some(b)) = (a, b) {
            w.joint(a, b, at + face * Vec3::new(x, y, 0.0), stiff, stiff * 0.12, limit);
        }
    };
    // Stand, pole, hips: stiff (it sways back). Neck and shoulders: limbs come off.
    wj(w, Some(base), Some(pole), base_h * 2.0, 0.0, 60.0, 400.0);
    wj(w, Some(pole), Some(hips), hip_y - 0.06 * k, 0.0, 30.0, 300.0);
    wj(w, Some(hips), Some(chest), hip_y + 0.06 * k, 0.0, 20.0, 160.0);
    wj(w, Some(chest), head, chest_y + 0.15 * k, 0.0, 6.0, 40.0);
    for (i, sx) in [-1.0f32, 1.0].into_iter().enumerate() {
        wj(w, Some(chest), arms[i], shoulder_y, sx * arm_x, 3.0, 30.0);
    }
    ids
}

/// Stand a field's sets. `seats`: the match's seat angles; `blocked`: map pieces (x, z, radius)
/// to keep clear of. Returns the sets stood (kind, where).
pub fn place_arena(w: &mut DebrisWorld, arena: ArenaId, high: bool, seed: u32, seats: &[f32], blocked: &[(f32, f32, f32)]) -> Vec<(PropKind, Vec3)> {
    let sets = arena_sets(arena);
    let n = sets_for(high).min(sets.len());
    let mut rng = Rng::new(seed ^ 0xb7ea_c4e5);
    let fine = if high { 9 } else { 4 };
    let mut out = Vec::new();
    let slots = slots(seats, n + 4, &mut rng);
    let mut si = 0;
    for (i, s) in sets.iter().take(n).enumerate() {
        while si < slots.len() {
            let (r, a) = slots[si];
            si += 1;
            let p = Vec3::new(a.cos() * r, 0.0, a.sin() * r);
            if blocked.iter().any(|(x, z, rr)| Vec3::new(*x, 0.0, *z).distance(p) < rr + 1.6) {
                continue;
            }
            spawn_set(w, s, p, seed.wrapping_add(i as u32 * 101), i as u32 + 1, fine);
            out.push((s.kind, p));
            break;
        }
    }
    out
}
