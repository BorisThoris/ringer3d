//! The Desk field (arenas.ts `desk`, arenaBuilder.ts, groundArt.ts): painted wood ground,
//! the string ring, the wooden tray rim, window light and the field's HDRI.

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

/// groundArt desk recipe: one tile covers 30 world units (a renderer constant, not a rule).
pub const WOOD_TILE: f32 = 30.0;
/// GameView FOG_NEAR / FOG_FAR: the view's fog, the same on every field.
pub const FOG_NEAR: f32 = 24.0;
pub const FOG_FAR: f32 = 46.0;

/// "#rrggbb" (arenas.rs, forge looks) to 0xrrggbb.
pub fn hex(s: &str) -> u32 {
    u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0xff00ff)
}

/// sRGB hex to linear RGB.
pub fn lin(hex: u32) -> [f32; 3] {
    let c = |v: u32| {
        let s = (v & 255) as f32 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    [c(hex >> 16), c(hex >> 8), c(hex)]
}

/// The arena's key light as arenaBuilder makes it: min(2.4, i) * 0.6 + 0.35.
pub fn sun_intensity(arena: &ringer_core::arenas::Arena) -> f32 {
    (arena.sun.1.min(2.4) * 0.6 + 0.35) as f32
}

pub fn sun_dir(arena: &ringer_core::arenas::Arena) -> Vec3 {
    let d = arena.sun.2;
    Vec3::new(d[0] as f32, d[1] as f32, d[2] as f32)
}

// ---- groundArt.ts tileable noise, ported 1:1 -----------------------------------------------
fn ghash(x: i32, y: i32, seed: i32) -> f32 {
    let mut h = x.wrapping_mul(374761393).wrapping_add(y.wrapping_mul(668265263)).wrapping_add(seed.wrapping_mul(1442695041));
    h = (h ^ ((h as u32) >> 13) as i32).wrapping_mul(1274126177);
    h ^= ((h as u32) >> 16) as i32;
    (h as u32) as f32 / 4294967296.0
}
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}
fn modi(a: i32, n: i32) -> i32 {
    ((a % n) + n) % n
}
fn vnoise2(u: f32, v: f32, px: i32, py: i32, seed: i32) -> f32 {
    let x = u * px as f32;
    let y = v * py as f32;
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = fade(x - ix as f32);
    let fy = fade(y - iy as f32);
    let (x0, y0, x1, y1) = (modi(ix, px), modi(iy, py), modi(ix + 1, px), modi(iy + 1, py));
    let a = ghash(x0, y0, seed);
    let b = ghash(x1, y0, seed);
    let c = ghash(x0, y1, seed);
    let d = ghash(x1, y1, seed);
    a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy
}
fn fbm(u: f32, v: f32, period: i32, octaves: i32, seed: i32) -> f32 {
    let (mut s, mut w, mut norm, mut p) = (0.0, 0.5, 0.0, period);
    for o in 0..octaves {
        s += vnoise2(u, v, p, p, seed + o * 31) * w;
        norm += w;
        w *= 0.5;
        p *= 2;
    }
    s / norm
}

/// The desk's varnished wood as an sRGB tile with a full mip chain.
pub fn wood_texture(size: u32) -> Image {
    let hex = |h: u32| Vec3::new((h >> 16 & 255) as f32, (h >> 8 & 255) as f32, (h & 255) as f32);
    let (dark, light) = (hex(0x6f4c33), hex(0x86603f));
    let mut level = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let (u, v) = (x as f32 / size as f32, y as f32 / size as f32);
            let warp = fbm(u, v, 2, 3, 1) * 0.08;
            let grain = ((v + warp) * std::f32::consts::TAU * 46.0 + fbm(u, v, 3, 3, 5) * 9.0).sin();
            let streak = vnoise2(u, v, 45, 180, 9);
            let t = 0.5 + grain * 0.5;
            let c = dark.lerp(light, t * 0.6 + streak * 0.4);
            let i = ((y * size + x) * 4) as usize;
            level[i] = c.x.round() as u8;
            level[i + 1] = c.y.round() as u8;
            level[i + 2] = c.z.round() as u8;
            level[i + 3] = 255;
        }
    }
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
    let mut img = Image::new(
        Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        TextureDimension::D2,
        Vec::new(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.data = Some(data);
    img.texture_descriptor.mip_level_count = mips;
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    img
}

/// A soft radial disc (white, alpha from the stops); `color_ramp` puts the ramp in rgb instead.
pub fn radial_texture(size: u32, stops: &[(f32, f32)], color_ramp: bool) -> Image {
    let mut data = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 + 0.5) / size as f32 * 2.0 - 1.0;
            let dy = (y as f32 + 0.5) / size as f32 * 2.0 - 1.0;
            let d = (dx * dx + dy * dy).sqrt().min(1.0);
            let mut a = 0.0;
            for w in stops.windows(2) {
                if d >= w[0].0 && d <= w[1].0 {
                    let k = (d - w[0].0) / (w[1].0 - w[0].0);
                    a = w[0].1 + (w[1].1 - w[0].1) * k;
                }
            }
            let i = ((y * size + x) * 4) as usize;
            let v = (a * 255.0).round() as u8;
            if color_ramp {
                data[i..i + 4].copy_from_slice(&[v, v, v, 255]);
            } else {
                data[i..i + 4].copy_from_slice(&[255, 255, 255, v]);
            }
        }
    }
    Image::new(
        Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// The field's HDRI as half floats (filterable on WebGL2 too), plus the mean radiance of the
/// upper and lower hemispheres, which stands in for diffuse light from the sky.
pub fn convert_sky(src: &Image) -> Option<(Image, Vec3, Vec3)> {
    let data = src.data.as_ref()?;
    let w = src.texture_descriptor.size.width as usize;
    let h = src.texture_descriptor.size.height as usize;
    let floats: Vec<f32> = match src.texture_descriptor.format {
        TextureFormat::Rgba32Float => data.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect(),
        _ => return None,
    };
    let mut out = Vec::with_capacity(w * h * 8);
    let (mut up, mut down, mut wu, mut wd) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
    for y in 0..h {
        let lat = std::f32::consts::FRAC_PI_2 - (y as f32 + 0.5) / h as f32 * std::f32::consts::PI;
        let cw = lat.cos();
        for x in 0..w {
            let i = (y * w + x) * 4;
            let c = Vec3::new(floats[i], floats[i + 1], floats[i + 2]).min(Vec3::splat(60000.0));
            // Cosine-weighted toward the pole, so the mean approximates irradiance / pi.
            let k = cw * lat.sin().abs();
            if lat > 0.0 {
                up += c * k;
                wu += k;
            } else {
                down += c * k;
                wd += k;
            }
            for v in [c.x, c.y, c.z, 1.0] {
                out.extend_from_slice(&f32_to_f16(v).to_le_bytes());
            }
        }
    }
    let mut img = Image::new(
        Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        out,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    Some((img, up / wu.max(1e-6), down / wd.max(1e-6)))
}

fn f32_to_f16(v: f32) -> u16 {
    let x = v.to_bits();
    let sign = ((x >> 16) & 0x8000) as u16;
    let exp = ((x >> 23) & 0xff) as i32 - 127 + 15;
    let man = x & 0x7f_ffff;
    if exp <= 0 {
        if exp < -10 {
            return sign;
        }
        let m = (man | 0x80_0000) >> (1 - exp);
        return sign | ((m + 0x1000) >> 13) as u16;
    }
    if exp >= 31 {
        return sign | 0x7bff;
    }
    let r = sign as u32 | ((exp as u32) << 10) | ((man + 0x1000) >> 13);
    r.min(sign as u32 | 0x7bff) as u16
}

/// World units per repeat of a lathe's UVs (a 16-texel detail tile: about 0.12 units a texel).
pub const LATHE_UV_TILE: f32 = 2.0;

/// A lathe (arenaBuilder's bank): profile (radius, height) swept round the y axis. UVs run in
/// world units / LATHE_UV_TILE: u round the ring at the profile's mean radius, v down the profile.
pub fn lathe(profile: &[(f32, f32)], segments: u32) -> Mesh {
    let mut pos = Vec::new();
    let mut nor = Vec::new();
    let mut uv = Vec::new();
    let mut idx = Vec::new();
    let r_mid = profile.iter().map(|p| p.0).sum::<f32>() / profile.len().max(1) as f32;
    let round = std::f32::consts::TAU * r_mid / LATHE_UV_TILE;
    let mut along = 0.0;
    for w in profile.windows(2) {
        let (r0, h0) = w[0];
        let (r1, h1) = w[1];
        let (v0, v1) = (along, along + Vec2::new(r1 - r0, h1 - h0).length() / LATHE_UV_TILE);
        along = v1;
        // Outward normal of this profile segment.
        let n2 = Vec2::new(h1 - h0, -(r1 - r0)).normalize_or_zero();
        let n2 = if n2 == Vec2::ZERO { Vec2::X } else { n2 };
        let base = pos.len() as u32;
        for s in 0..=segments {
            let a = s as f32 / segments as f32 * std::f32::consts::TAU;
            let (c, si) = (a.cos(), a.sin());
            pos.push([r0 * c, h0, r0 * si]);
            pos.push([r1 * c, h1, r1 * si]);
            let n = [n2.x * c, n2.y, n2.x * si];
            nor.push(n);
            nor.push(n);
            let u = s as f32 / segments as f32 * round;
            uv.push([u, v0]);
            uv.push([u, v1]);
        }
        for s in 0..segments {
            let a = base + s * 2;
            idx.extend_from_slice(&[a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(idx))
}

/// Flat ground disc with world-space UVs (one texture repeat per tile).
pub fn ground_mesh(radius: f32, segments: u32, rings: u32, tile: f32) -> Mesh {
    let mut pos = vec![[0.0, 0.0, 0.0]];
    let mut uv = vec![[0.0, 0.0]];
    let mut idx = Vec::new();
    for ri in 1..=rings {
        let rr = radius * (ri as f32 / rings as f32).powf(1.6);
        for s in 0..segments {
            let a = s as f32 / segments as f32 * std::f32::consts::TAU;
            let (x, z) = (rr * a.cos(), rr * a.sin());
            pos.push([x, 0.0, z]);
            uv.push([x / tile, -z / tile]);
        }
    }
    for s in 0..segments {
        idx.extend_from_slice(&[0, 1 + (s + 1) % segments, 1 + s]);
    }
    for ri in 1..rings {
        let a0 = 1 + (ri - 1) * segments;
        let a1 = 1 + ri * segments;
        for s in 0..segments {
            let s1 = (s + 1) % segments;
            idx.extend_from_slice(&[a0 + s, a0 + s1, a1 + s, a0 + s1, a1 + s1, a1 + s]);
        }
    }
    let n = pos.len();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(idx))
}

pub fn srgb(hex: u32) -> Color {
    Color::srgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
