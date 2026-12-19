//! How each map piece looks on each field: the Roblox build's toy palette (roblox/src/
//! ServerScriptService/Server/Pieces.luau) brought to the native table. A piece is its body (the
//! shape view.rs already builds, coloured here, or hidden when a skin draws its own shape) plus a
//! few painted parts: the bumper's red rubber and yellow cap, the rail's red stripe, the log's
//! round body and pale end grain, the cone's white band, a flag over a minigolf cup.
//!
//! Sizes are the Roblox studs divided by its MAP_SCALE (4 studs to a unit). View only: the pieces
//! collide as ringer-core says, whatever they look like.

use bevy::prelude::*;
use ringer_core::{Piece, maps::ArenaId};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// How a part's surface takes the light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Finish {
    /// Painted wood, plastic, stone: the pixel-art detail under it.
    Matte,
    /// Glazed or lacquered (mugs, bumpers): smoother, a little shine.
    Gloss,
    /// Coins, paperclips.
    Metal,
    /// Lit from inside (the bumper cap, the boost pad): unlit.
    Glow,
    /// See-through (ice blocks, puddles), at this opacity.
    Glass(f32),
}

/// One painted part, placed in the piece's own frame (the body's centre).
pub struct Deco {
    pub mesh: Mesh,
    pub tf: Transform,
    pub color: u32,
    pub finish: Finish,
    /// Gets an ink outline (things that stand up; not flat paint).
    pub ink: bool,
}

pub struct PieceLook {
    /// The body's colour and finish; None hides it (the decos draw the whole thing).
    pub body: Option<(u32, Finish)>,
    pub decos: Vec<Deco>,
}

const BOOKS: [u32; 6] = [0xa8322d, 0x244c7a, 0x2f6b3a, 0xc99a2e, 0x5b2a6e, 0x1d1d1f];
const RED: u32 = 0xe5323f;
const CREAM: u32 = 0xf4efe4;
const YELLOW: u32 = 0xffd23f;
/// Roblox MAP_SCALE: studs per unit.
const S: f32 = 4.0;

/// A steady pick from `list` for piece `i` (and a salt, for a second pick on the same piece).
fn pick(list: &[u32], i: usize, salt: usize) -> u32 {
    let h = (i as u32).wrapping_mul(2654435761).wrapping_add((salt as u32).wrapping_mul(40503)) >> 7;
    list[h as usize % list.len()]
}

fn frac(i: usize, salt: usize) -> f32 {
    let h = (i as u32).wrapping_mul(2246822519).wrapping_add((salt as u32).wrapping_mul(3266489917)) >> 8;
    (h % 1000) as f32 / 1000.0
}

fn deco(mesh: impl Into<Mesh>, tf: Transform, color: u32, finish: Finish, ink: bool) -> Deco {
    Deco { mesh: mesh.into(), tf, color, finish, ink }
}

fn rock_tone(arena: ArenaId) -> &'static [u32] {
    match arena {
        ArenaId::Sand => &[0xb4a184, 0xa89070, 0xc2b192],
        ArenaId::Ice => &[0x5f6a74, 0x6f7a84, 0x55606a],
        _ => &[0x9a948a, 0x8a847b, 0xa8a094, 0x7f7a72],
    }
}

fn pebble_tone(arena: ArenaId) -> &'static [u32] {
    match arena {
        ArenaId::Ice => &[0x3d4650, 0x4a535d, 0x56606a],
        ArenaId::Sand => &[0x8d7a62, 0xa08d74, 0x6f604f],
        _ => &[0x857a6c, 0x938674, 0x786e62, 0xa08f7a, 0x9c8670],
    }
}

/// A flat thing's parts laid on the ground: zones and holes have their body turned to lie flat
/// (local +Z up), so their decos are placed in the world's orientation and turned back here.
fn lying(tf: Transform) -> Transform {
    Transform::from_rotation(Quat::from_rotation_x(FRAC_PI_2)) * tf
}

/// The look of piece `i` on `arena`.
pub fn look(arena: ArenaId, p: &Piece, i: usize) -> PieceLook {
    let skin = p.skin().unwrap_or(p.kind());
    let mut decos = Vec::new();
    let body = match p {
        Piece::Wall { len, thick, h, .. } => {
            let (l, t, hh) = (*len as f32, *thick as f32, *h as f32);
            match skin {
                "book" => {
                    // The pages: a cream block a little in from the spine.
                    decos.push(deco(Cuboid::new(l * 0.96, hh * 0.84, t * 1.01), Transform::from_xyz(l * 0.02, 0.0, 0.0), 0xefe6cf, Finish::Matte, false));
                    Some((pick(&BOOKS, i, 0), Finish::Matte))
                }
                "eraser" => {
                    decos.push(deco(Cuboid::new(l * 0.5, hh * 1.04, t * 1.04), Transform::from_xyz(l * 0.2, 0.0, 0.0), 0x2a6fd6, Finish::Matte, false));
                    Some((0xf2a7b8, Finish::Matte))
                }
                "ruler" => {
                    // Inked ticks along one edge of the top, every tenth a long one.
                    for k in 0..15 {
                        let long = k % 5 == 0;
                        let tick = t * if long { 0.45 } else { 0.25 };
                        decos.push(deco(
                            Cuboid::new(l * 0.008, 0.006, tick),
                            Transform::from_xyz(-l / 2.0 + l * (k as f32 + 0.5) / 15.0, hh / 2.0 + 0.002, -t / 2.0 + tick / 2.0),
                            0x2b2b2b,
                            Finish::Matte,
                            false,
                        ));
                    }
                    Some((0xf4efe2, Finish::Matte))
                }
                "log" | "driftwood" => {
                    // A round log lying along the wall's line, as tall as the wall, pale end grain.
                    let rad = hh.max(t) / 2.0;
                    let (bark, grain) = if skin == "log" { (0x6b4a2c, 0xd9b27c) } else { (0xc4b8a4, 0xe6ddcc) };
                    let along = Quat::from_rotation_z(FRAC_PI_2);
                    let y = rad - hh / 2.0;
                    decos.push(deco(Cylinder::new(rad, l), Transform::from_xyz(0.0, y, 0.0).with_rotation(along), bark, Finish::Matte, true));
                    for e in [-1.0f32, 1.0] {
                        decos.push(deco(Cylinder::new(rad * 0.82, 0.02), Transform::from_xyz(e * (l / 2.0 + 0.004), y, 0.0).with_rotation(along), grain, Finish::Matte, false));
                        decos.push(deco(Cylinder::new(rad * 0.4, 0.024), Transform::from_xyz(e * (l / 2.0 + 0.006), y, 0.0).with_rotation(along), bark, Finish::Matte, false));
                    }
                    None
                }
                "iceblock" => Some((0xcfe8fb, Finish::Glass(0.72))),
                "rail" => {
                    // White rail, red stripe along the top.
                    decos.push(deco(Cuboid::new(l * 1.002, hh * 0.24, t * 1.03), Transform::from_xyz(0.0, hh * 0.26, 0.0), RED, Finish::Gloss, false));
                    Some((CREAM, Finish::Gloss))
                }
                "brick" => {
                    // Two mortar courses across the face.
                    for y in [-hh / 6.0, hh / 6.0] {
                        decos.push(deco(Cuboid::new(l * 1.004, hh * 0.05, t * 1.01), Transform::from_xyz(0.0, y, 0.0), 0xd9cfc0, Finish::Matte, false));
                    }
                    Some((pick(&[0xb5462f, 0xa5402c, 0xc2543a], i, 0), Finish::Matte))
                }
                "kerbstone" => {
                    decos.push(deco(Cuboid::new(l * 1.002, hh * 0.18, t * 1.02), Transform::from_xyz(0.0, hh * 0.41, 0.0), YELLOW, Finish::Matte, false));
                    Some((0xd6d0c4, Finish::Matte))
                }
                _ => Some((0x9a948b, Finish::Matte)),
            }
        }
        Piece::Post { r, h, .. } => {
            let (r, hh) = (*r as f32, *h as f32);
            let foot = -hh / 2.0;
            match skin {
                "rock" => {
                    decos.push(deco(
                        Sphere::new(1.0).mesh().ico(3).unwrap(),
                        Transform::from_xyz(0.0, foot + hh * 0.32, 0.0).with_rotation(Quat::from_rotation_y(frac(i, 1) * TAU)).with_scale(Vec3::new(r * 1.08, hh * 0.62, r * 1.0)),
                        pick(rock_tone(arena), i, 0),
                        Finish::Matte,
                        true,
                    ));
                    None
                }
                "mug" => {
                    let c = pick(&[0xf4f1ea, 0x2a6fd6, RED, YELLOW], i, 0);
                    decos.push(deco(Cylinder::new(r * 0.86, 0.01), Transform::from_xyz(0.0, hh / 2.0 - 0.03, 0.0), 0x3b2414, Finish::Gloss, false));
                    decos.push(deco(
                        Torus::new(r * 0.22, r * 0.42),
                        Transform::from_xyz(r * 1.05, 0.0, 0.0).with_rotation(Quat::from_rotation_x(FRAC_PI_2)),
                        c,
                        Finish::Gloss,
                        true,
                    ));
                    Some((c, Finish::Gloss))
                }
                "pot" => {
                    // A pencil pot: pencils leaning out of the top.
                    for k in 0..4 {
                        let a = k as f32 / 4.0 * TAU + frac(i, k) * 0.6;
                        let tilt = Quat::from_rotation_z(a.sin() * 0.18) * Quat::from_rotation_x(a.cos() * 0.18);
                        decos.push(deco(
                            Cylinder::new(0.035, hh * 0.9),
                            Transform::from_xyz(a.cos() * r * 0.4, hh * 0.35, a.sin() * r * 0.4).with_rotation(tilt),
                            pick(&[0xffcc33, 0xff5a2a, 0x1a7cff, 0x14c06c], i, k + 3),
                            Finish::Gloss,
                            true,
                        ));
                    }
                    Some((0x1f6fd1, Finish::Gloss))
                }
                "cone" => {
                    // A traffic cone: square foot, orange cone, white reflective band.
                    decos.push(deco(Cuboid::new(r * 2.4, 0.06, r * 2.4), Transform::from_xyz(0.0, foot + 0.03, 0.0), 0xff6a1a, Finish::Gloss, true));
                    decos.push(deco(
                        ConicalFrustum { radius_top: r * 0.22, radius_bottom: r, height: hh - 0.06 },
                        Transform::from_xyz(0.0, foot + 0.06 + (hh - 0.06) / 2.0, 0.0),
                        0xff6a1a,
                        Finish::Gloss,
                        true,
                    ));
                    let (y0, y1) = (0.47, 0.65);
                    let rr = |f: f32| r + (r * 0.22 - r) * f;
                    decos.push(deco(
                        ConicalFrustum { radius_top: rr(y1) * 1.03, radius_bottom: rr(y0) * 1.03, height: (hh - 0.06) * (y1 - y0) },
                        Transform::from_xyz(0.0, foot + 0.06 + (hh - 0.06) * (y0 + y1) / 2.0, 0.0),
                        0xf6f6f2,
                        Finish::Gloss,
                        false,
                    ));
                    None
                }
                "flowerpot" => {
                    let terracotta = 0xc0603a;
                    decos.push(deco(Cylinder::new(r * 0.8, hh * 0.5), Transform::from_xyz(0.0, foot + hh * 0.25, 0.0), terracotta, Finish::Matte, true));
                    decos.push(deco(Cylinder::new(r, hh * 0.5), Transform::from_xyz(0.0, foot + hh * 0.75, 0.0), terracotta, Finish::Matte, true));
                    decos.push(deco(Cylinder::new(r * 0.92, 0.01), Transform::from_xyz(0.0, foot + hh + 0.002, 0.0), 0x3a2718, Finish::Matte, false));
                    for k in 0..5 {
                        let a = k as f32 / 5.0 * TAU + frac(i, k);
                        let d = if k == 0 { 0.0 } else { r * 0.45 };
                        decos.push(deco(
                            Sphere::new(r * 0.38).mesh().ico(2).unwrap(),
                            Transform::from_xyz(a.cos() * d, foot + hh + r * (0.3 + frac(i, k + 7) * 0.3), a.sin() * d),
                            pick(&[0x3f9a2e, 0x52b236, 0x2f8426], i, k),
                            Finish::Matte,
                            true,
                        ));
                    }
                    // One flower in the middle.
                    decos.push(deco(Sphere::new(r * 0.2).mesh().ico(2).unwrap(), Transform::from_xyz(0.0, foot + hh + r * 0.75, 0.0), pick(&[0xff5a7a, YELLOW, 0xffffff], i, 9), Finish::Gloss, true));
                    None
                }
                "sandcastle" => {
                    let sand = 0xdcc49a;
                    let tiers = [(1.0, 0.45), (0.72, 0.33), (0.45, 0.22)];
                    let mut y = foot;
                    for (k, (fr, fh)) in tiers.iter().enumerate() {
                        let th = hh * fh;
                        decos.push(deco(Cylinder::new(r * fr, th), Transform::from_xyz(0.0, y + th / 2.0, 0.0), sand, Finish::Matte, true));
                        y += th;
                        if k == 0 {
                            // Battlements round the first tier.
                            for b in 0..6 {
                                let a = b as f32 / 6.0 * TAU;
                                decos.push(deco(Cuboid::new(r * 0.24, r * 0.2, r * 0.24), Transform::from_xyz(a.cos() * r * 0.86, y + r * 0.1, a.sin() * r * 0.86).with_rotation(Quat::from_rotation_y(-a)), sand, Finish::Matte, false));
                            }
                        }
                    }
                    // A little flag on top.
                    decos.push(deco(Cylinder::new(0.012, hh * 0.4), Transform::from_xyz(0.0, y + hh * 0.2, 0.0), 0x5a3f28, Finish::Matte, false));
                    decos.push(deco(Cuboid::new(r * 0.5, r * 0.3, 0.01), Transform::from_xyz(r * 0.25, y + hh * 0.35, 0.0), RED, Finish::Matte, false));
                    None
                }
                "railpost" => {
                    decos.push(deco(Sphere::new(r * 1.1).mesh().ico(3).unwrap(), Transform::from_xyz(0.0, hh / 2.0, 0.0), RED, Finish::Gloss, true));
                    Some((CREAM, Finish::Gloss))
                }
                _ => Some((0x9a948b, Finish::Matte)),
            }
        }
        Piece::Bumper { r, .. } => {
            let r = *r as f32;
            let hh = 0.45;
            // The red rubber ring and the yellow cap that lights up.
            decos.push(deco(Cylinder::new(r * 1.05, 0.64 / S), Transform::from_xyz(0.0, hh * 0.45 - hh / 2.0, 0.0), 0xff3d55, Finish::Gloss, true));
            decos.push(deco(Cylinder::new(r * 0.5, 0.16 / S), Transform::from_xyz(0.0, hh / 2.0 + 0.08 / S, 0.0), YELLOW, Finish::Glow, false));
            Some((0xf4f1ea, Finish::Gloss))
        }
        Piece::Bump { .. } => match skin {
            "coin" => Some((0xd9ae3f, Finish::Metal)),
            "coin-silver" => Some((0xc9ccd2, Finish::Metal)),
            "cap" => Some((pick(&[0xd1262f, 0x1f5fbf, 0x2a8f3a, 0xe3b21f], i, 0), Finish::Metal)),
            "molehill" => Some((0x6a4a30, Finish::Matte)),
            "shell" => Some((pick(&[0xf6e3cf, 0xf4cdbb, 0xecd8c0], i, 0), Finish::Gloss)),
            "stone" => Some((pick(&[0x7a736a, 0x8a8278, 0x6b655d, 0x948b80], i, 0), Finish::Matte)),
            _ => Some((pick(pebble_tone(arena), i, 0), Finish::Matte)),
        },
        Piece::Ridge { .. } => match skin {
            "pencil" => Some((pick(&[0xffcc33, 0xffcc33, 0x2a6fd6, RED], i, 0), Finish::Gloss)),
            "paperclip" => Some((0xc8ccd2, Finish::Metal)),
            "twig" => Some((0x5a3f28, Finish::Matte)),
            "icecrack" => Some((0xf2fbff, Finish::Glass(0.9))),
            "crack" => Some((0x2a2826, Finish::Matte)),
            _ => Some((0x7a6a58, Finish::Matte)),
        },
        Piece::Zone { r, .. } => {
            let r = *r as f32;
            match skin {
                "pad" => {
                    // A boost pad: glowing yellow with two red chevrons pointing the way.
                    for (k, x) in [-0.28f32, 0.12].iter().enumerate() {
                        for side in [-1.0f32, 1.0] {
                            decos.push(deco(
                                Cuboid::new(r * 0.5, 0.004, r * 0.14),
                                lying(Transform::from_xyz(x * r + 0.12 * r, 0.004 + k as f32 * 0.0005, side * r * 0.16).with_rotation(Quat::from_rotation_y(side * 0.8))),
                                0xff3d2a,
                                Finish::Glow,
                                false,
                            ));
                        }
                    }
                    Some((YELLOW, Finish::Glow))
                }
                "paper" => {
                    // Ruled lines and a red margin (the body is a plane already lying flat).
                    for k in 1..9 {
                        decos.push(deco(Cuboid::new(r * 1.7, 0.002, 0.012), Transform::from_xyz(0.0, 0.002, -r * 0.9 + r * 1.8 * k as f32 / 9.0), 0x9cc3e6, Finish::Matte, false));
                    }
                    decos.push(deco(Cuboid::new(0.012, 0.0025, r * 1.8), Transform::from_xyz(-r * 0.5, 0.0025, 0.0), 0xe58b8b, Finish::Matte, false));
                    Some((0xfbfaf4, Finish::Matte))
                }
                "coffee" => Some((0x6b4425, Finish::Glass(0.7))),
                "puddle" => Some((0x28323c, Finish::Glass(0.6))),
                "mud" => Some((0x6e5236, Finish::Matte)),
                "wetsand" => Some((0x8a7553, Finish::Glass(0.85))),
                "blackice" => Some((0x24384a, Finish::Glass(0.75))),
                "snow" => Some((0xf6f9fc, Finish::Matte)),
                _ => Some((0x8a7a68, Finish::Matte)),
            }
        }
        Piece::Hole { r, .. } => {
            let r = *r as f32;
            // A white metal lip, and on a minigolf course the flag.
            decos.push(deco(Annulus::new(r, r * 1.14), Transform::from_xyz(0.0, 0.0, 0.002), 0xf2f2f2, Finish::Gloss, false));
            if skin == "cup" || arena == ArenaId::Minigolf {
                let pole = 2.2 / S * 2.0;
                decos.push(deco(Cylinder::new(0.018, pole), lying(Transform::from_xyz(0.0, pole / 2.0, 0.0)), 0xf4f1ea, Finish::Gloss, true));
                decos.push(deco(
                    Cuboid::new(1.68 / S, 1.04 / S, 0.012),
                    lying(Transform::from_xyz(0.84 / S, pole - 0.52 / S, 0.0).with_rotation(Quat::from_rotation_y(frac(i, 2) * PI))),
                    pick(&[RED, YELLOW, 0x1a7cff], i, 0),
                    Finish::Matte,
                    true,
                ));
            }
            None
        }
    };
    PieceLook { body, decos }
}

/// Half the size of a mesh's box about its origin (the most a vertex reaches on each axis), for
/// sizing its ink outline.
pub fn half_extents(mesh: &Mesh) -> Option<Vec3> {
    match mesh.attribute(Mesh::ATTRIBUTE_POSITION)? {
        bevy::mesh::VertexAttributeValues::Float32x3(v) => Some(v.iter().fold(Vec3::ZERO, |m, p| m.max(Vec3::from_array(*p).abs()))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_skin_gets_its_own_look() {
        // No standing prop falls back to the plain grey the Roblox build keeps for unknown skins.
        let wall = |s: &str| Piece::Wall { x: 0.0, z: 0.0, len: 1.0, thick: 0.2, h: 0.3, a: 0.0, skin: Some(s.into()) };
        for s in ["book", "eraser", "ruler", "log", "driftwood", "iceblock", "rail", "brick", "kerbstone"] {
            let l = look(ArenaId::Grass, &wall(s), 3);
            assert!(l.body.is_none_or(|(c, _)| c != 0x9a948b), "{s}");
        }
        let bumper = look(ArenaId::Minigolf, &Piece::Bumper { x: 0.0, z: 0.0, r: 0.3, skin: Some("bumper".into()) }, 0);
        assert_eq!(bumper.decos.len(), 2);
        let cup = look(ArenaId::Minigolf, &Piece::Hole { x: 0.0, z: 0.0, r: 0.3, skin: Some("cup".into()) }, 0);
        assert_eq!(cup.decos.len(), 3, "lip, pole and flag");
    }

    #[test]
    fn picks_are_steady() {
        assert_eq!(pick(&BOOKS, 7, 0), pick(&BOOKS, 7, 0));
        let spread: std::collections::HashSet<u32> = (0..24).map(|i| pick(&BOOKS, i, 0)).collect();
        assert!(spread.len() >= 4, "books come in several colours");
    }
}
