//! Low-poly models from free (CC0) kits, kept as OBJ text in `assets/models/` (see the
//! SOURCES.md beside them): a small OBJ reader, no glTF.
//!
//! Kenney's kits colour a model by pointing each face's UVs into one palette image of gradient
//! swatches. Here each vertex takes its palette colour as a vertex colour (through `recolor`,
//! so a field can repaint the kit in its own colours), and the UVs are replaced by a box
//! projection so the shared pixel-art detail texture lies square on every face.

use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*};

/// The palette's side, in texels (scripts/kenney/bake.py).
const PALETTE: usize = 64;

/// The Minigolf Kit's palette, raw sRGB.
static MINIGOLF_PALETTE: &[u8] = include_bytes!("../assets/models/minigolf/colormap.rgb");

/// The Minigolf Kit models the game uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Minigolf {
    Windmill,
    Castle,
    FlagRed,
    End,
    Straight,
    TunnelWide,
    HoleRound,
    ClubRed,
    ClubBlue,
}

impl Minigolf {
    pub const ALL: [Minigolf; 9] = [Self::Windmill, Self::Castle, Self::FlagRed, Self::End, Self::Straight, Self::TunnelWide, Self::HoleRound, Self::ClubRed, Self::ClubBlue];

    fn obj(self) -> &'static str {
        match self {
            Self::Windmill => include_str!("../assets/models/minigolf/windmill.obj"),
            Self::Castle => include_str!("../assets/models/minigolf/castle.obj"),
            Self::FlagRed => include_str!("../assets/models/minigolf/flag-large-red.obj"),
            Self::End => include_str!("../assets/models/minigolf/end.obj"),
            Self::Straight => include_str!("../assets/models/minigolf/straight.obj"),
            Self::TunnelWide => include_str!("../assets/models/minigolf/tunnel-wide.obj"),
            Self::HoleRound => include_str!("../assets/models/minigolf/hole-round.obj"),
            Self::ClubRed => include_str!("../assets/models/minigolf/club-red.obj"),
            Self::ClubBlue => include_str!("../assets/models/minigolf/club-blue.obj"),
        }
    }

    /// The model's parts (OBJ groups), coloured from the kit's palette through `recolor`
    /// (sRGB in, sRGB out).
    pub fn parts(self, recolor: impl Fn(Vec3) -> Vec3) -> Vec<KitPart> {
        parse(self.obj(), MINIGOLF_PALETTE, &recolor)
    }
}

/// One OBJ group, as triangles (three vertices each, unshared: flat faces stay flat).
#[derive(Clone, Debug, Default)]
pub struct KitPart {
    pub name: String,
    pub pos: Vec<[f32; 3]>,
    pub nor: Vec<[f32; 3]>,
    /// Linear RGBA.
    pub col: Vec<[f32; 4]>,
}

impl KitPart {
    /// The part's bounding box (min, max).
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.pos.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))))
    }

    /// Moves the part so `pivot` is its origin (a part that turns, as the windmill's sails).
    pub fn recentre(&mut self, pivot: Vec3) {
        for p in &mut self.pos {
            *p = (Vec3::from(*p) - pivot).into();
        }
    }

    /// The part as a mesh, the detail texture box-projected `k` texture repeats per model unit.
    pub fn mesh(&self, k: f32) -> Mesh {
        let uv: Vec<[f32; 2]> = self
            .pos
            .iter()
            .zip(&self.nor)
            .map(|(p, n)| {
                let (n, p) = (Vec3::from(*n).abs(), Vec3::from(*p) * k);
                if n.y >= n.x && n.y >= n.z {
                    [p.x, p.z]
                } else if n.x >= n.z {
                    [p.z, -p.y]
                } else {
                    [p.x, -p.y]
                }
            })
            .collect();
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nor.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col.clone())
    }
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Reads an OBJ (v, vt, vn, f; groups by `g`/`o`; polygons fanned into triangles).
fn parse(obj: &str, palette: &[u8], recolor: &dyn Fn(Vec3) -> Vec3) -> Vec<KitPart> {
    let (mut v, mut vt, mut vn) = (Vec::<Vec3>::new(), Vec::<Vec2>::new(), Vec::<Vec3>::new());
    let mut parts: Vec<KitPart> = Vec::new();
    let mut current = String::new();
    let num = |s: Option<&str>| s.and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
    let colour = |uv: Vec2| -> [f32; 4] {
        let x = ((uv.x.rem_euclid(1.0)) * PALETTE as f32) as usize % PALETTE;
        let y = (((1.0 - uv.y).rem_euclid(1.0)) * PALETTE as f32) as usize % PALETTE;
        let i = (y * PALETTE + x) * 3;
        let c = recolor(Vec3::new(palette[i] as f32, palette[i + 1] as f32, palette[i + 2] as f32) / 255.0);
        [srgb_to_linear(c.x), srgb_to_linear(c.y), srgb_to_linear(c.z), 1.0]
    };
    for line in obj.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("v") => v.push(Vec3::new(num(it.next()), num(it.next()), num(it.next()))),
            Some("vt") => vt.push(Vec2::new(num(it.next()), num(it.next()))),
            Some("vn") => vn.push(Vec3::new(num(it.next()), num(it.next()), num(it.next())).normalize_or_zero()),
            Some("g") | Some("o") => current = it.next().unwrap_or("").to_string(),
            Some("f") => {
                // v/vt/vn, 1-based (negative counts back from the end).
                let idx = |s: &str, len: usize| -> Option<usize> {
                    let i: i64 = s.parse().ok()?;
                    if i > 0 { Some(i as usize - 1) } else if i < 0 { (len as i64 + i).try_into().ok() } else { None }
                };
                let corners: Vec<(Vec3, Option<Vec2>, Option<Vec3>)> = it
                    .filter_map(|c| {
                        let mut f = c.split('/');
                        let p = *v.get(idx(f.next()?, v.len())?)?;
                        let t = f.next().and_then(|s| idx(s, vt.len())).and_then(|i| vt.get(i).copied());
                        let n = f.next().and_then(|s| idx(s, vn.len())).and_then(|i| vn.get(i).copied());
                        Some((p, t, n))
                    })
                    .collect();
                if corners.len() < 3 {
                    continue;
                }
                let part = match parts.iter().position(|p| p.name == current) {
                    Some(i) => &mut parts[i],
                    None => {
                        parts.push(KitPart { name: current.clone(), ..default() });
                        parts.last_mut().unwrap()
                    }
                };
                for k in 1..corners.len() - 1 {
                    let tri = [corners[0], corners[k], corners[k + 1]];
                    let face_n = (tri[1].0 - tri[0].0).cross(tri[2].0 - tri[0].0).normalize_or_zero();
                    for (p, t, n) in tri {
                        part.pos.push(p.into());
                        part.nor.push(n.unwrap_or(face_n).into());
                        part.col.push(colour(t.unwrap_or(Vec2::ZERO)));
                    }
                }
            }
            _ => {}
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_minigolf_model_reads() {
        for m in Minigolf::ALL {
            let parts = m.parts(|c| c);
            assert!(!parts.is_empty(), "{m:?} has no parts");
            for p in &parts {
                assert!(p.pos.len() >= 3 && p.pos.len() % 3 == 0, "{m:?}/{} is not whole triangles", p.name);
                assert_eq!(p.pos.len(), p.nor.len());
                assert_eq!(p.pos.len(), p.col.len());
                let (lo, hi) = p.bounds();
                assert!(lo.is_finite() && hi.is_finite() && (hi - lo).length() > 0.01, "{m:?}/{} is degenerate", p.name);
            }
            // Kenney's pieces stand on y = 0, a tile wide (the clubs hang from their grip).
            let lo = parts.iter().map(|p| p.bounds().0.y).fold(f32::MAX, f32::min);
            assert!(lo > -1.0, "{m:?} sits at {lo}");
        }
    }

    #[test]
    fn the_windmill_sails_are_their_own_part() {
        let parts = Minigolf::Windmill.parts(|c| c);
        let blades = parts.iter().find(|p| p.name == "blades").expect("a blades group");
        let (lo, hi) = blades.bounds();
        // The sails turn in the XY plane (Spin turns about local Z): thin in Z.
        assert!(hi.z - lo.z < 0.25 * (hi.x - lo.x), "sails {lo} {hi}");
    }

    #[test]
    fn colours_come_from_the_palette() {
        // The turf of a straight is the kit's mint green; recolor sees it.
        let seen = std::cell::Cell::new(false);
        let parts = Minigolf::Straight.parts(|c| {
            if c.y > c.x + 0.15 && c.y > c.z + 0.1 {
                seen.set(true);
            }
            c
        });
        assert!(seen.get());
        let all_white = parts.iter().flat_map(|p| &p.col).all(|c| c[0] > 0.99 && c[1] > 0.99 && c[2] > 0.99);
        assert!(!all_white);
    }
}
