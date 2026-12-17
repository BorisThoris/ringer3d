//! Marble looks: the subset of marble-forge's `MarbleLook` the renderer reads.
//! Values are copied from src/game/marbles.ts and src/core/premium.ts.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Core {
    Clearie,
    Catseye,
    Swirl,
    Galaxy,
    Onionskin,
    Opal,
    Neon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    Inferno,
    Storm,
}

#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub id: &'static str,
    pub core: Core,
    pub base: u32,
    pub accent: u32,
    pub accent2: u32,
    /// 0 = opaque, 1 = clear glass.
    pub clarity: f32,
    /// Emissive glow of the inner features, 0..1.
    pub glow: f32,
    pub effect: Effect,
    pub effect_color: u32,
}

const fn look(id: &'static str, core: Core, base: u32, accent: u32, accent2: u32, clarity: f32, glow: f32) -> Look {
    Look { id, core, base, accent, accent2, clarity, glow, effect: Effect::None, effect_color: 0 }
}

pub const EMBER: Look = look("ember", Core::Catseye, 0xffe3cf, 0xff4d1f, 0xffb000, 0.9, 0.25);
pub const NOVA: Look = look("nova", Core::Galaxy, 0x120a2e, 0x8b5cff, 0xffd36b, 0.4, 0.8);
pub const RIME: Look = look("rime", Core::Opal, 0xf2f8ff, 0x9fd8ff, 0xf7c6ff, 0.6, 0.15);
/// premium.ts "Lava Lamp": a clearie with the inferno phenomenon.
pub const LAVALAMP: Look = Look {
    effect: Effect::Inferno,
    effect_color: 0xff781e,
    ..look("lavalamp", Core::Clearie, 0x5a1438, 0xff781e, 0xffd23f, 0.8, 1.0)
};

/// The 13 targets wear MIB_LOOKS[(t * 5) % 8].
pub const MIB_LOOKS: [Look; 8] = [
    look("mib-a", Core::Catseye, 0x1f6fe0, 0xffe14d, 0xffffff, 0.34, 0.25),
    look("mib-b", Core::Catseye, 0xe8401a, 0xffffff, 0xffd23f, 0.32, 0.25),
    look("mib-c", Core::Catseye, 0x06582e, 0xffffff, 0xc2ff7a, 0.3, 0.2),
    look("mib-d", Core::Swirl, 0x7b3ff0, 0xffd23f, 0xff7ad9, 0.34, 0.25),
    look("mib-e", Core::Swirl, 0xf0b400, 0xc41f2f, 0xffffff, 0.3, 0.25),
    look("mib-f", Core::Catseye, 0x009fb3, 0xff3d7f, 0xffffff, 0.34, 0.25),
    look("mib-g", Core::Swirl, 0xe0215f, 0xffffff, 0xffe14d, 0.34, 0.25),
    look("mib-h", Core::Onionskin, 0xf06a00, 0x1f5fbf, 0xffffff, 0.3, 0.2),
];

/// sRGB hex to linear RGB.
pub fn lin(hex: u32) -> [f32; 3] {
    let c = |v: u32| {
        let s = (v & 255) as f32 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    [c(hex >> 16), c(hex >> 8), c(hex)]
}

/// marble-forge rng.ts hashString (FNV-1a).
pub fn hash_string(s: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for b in s.encode_utf16() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    h
}

/// marble-forge rng.ts `Rng` (mulberry32).
pub struct Rng(u32);
impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng(if seed == 0 { 0x9e3779b9 } else { seed })
    }
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        ((t ^ (t >> 14)) as f64 / 4294967296.0) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

/// The glass body (marble-forge body.ts): milk, clouds and the glass's own optics, from the id.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub milk: f32,
    pub opalescent: bool,
    pub clouds: f32,
    pub cloud_scale: f32,
    pub cloud_soft: f32,
    pub cloud_stretch: f32,
    pub cloud_axis: [f32; 3],
    /// 0 white, 1 base, 2 accent, 3 accent2.
    pub cloud_colour: u32,
    pub cloud_tint: f32,
    pub drift: f32,
    pub ior: f32,
    pub thickness: f32,
    pub depth: f32,
    pub dispersion: f32,
}

pub fn marble_body(id: &str) -> Body {
    let mut rng = Rng::new(hash_string(&format!("body:{id}")));
    let m = rng.next();
    let milk = if m < 0.45 { rng.range(0.0, 0.06) } else if m < 0.8 { rng.range(0.08, 0.3) } else { rng.range(0.35, 0.8) };
    let opalescent = milk > 0.3 && rng.next() < 0.45;
    let c = rng.next();
    let clouds = if c < 0.3 { 0.0 } else if c < 0.75 { rng.range(0.2, 0.5) } else { rng.range(0.5, 0.85) };
    let cloud_scale = rng.range(1.6, 3.6);
    let cloud_soft = rng.range(0.1, 0.32);
    let wispy = rng.next() < 0.4;
    let cloud_stretch = if wispy { rng.range(1.8, 3.6) } else { rng.range(1.0, 1.3) };
    let z = rng.range(-1.0, 1.0);
    let t = rng.next() * std::f32::consts::TAU;
    let s = (1.0 - z * z).sqrt();
    let cloud_axis = [s * t.cos(), z, s * t.sin()];
    let colours = [0u32, 0, 1, 2, 3];
    let cloud_colour = colours[(rng.next() * 5.0).floor() as usize];
    let cloud_tint = rng.range(0.25, 0.85);
    let drift = rng.range(0.01, 0.07);
    let ior = rng.range(1.44, 1.62);
    let thickness = rng.range(0.4, 0.85);
    let depth = rng.range(0.55, 1.6);
    let dispersion = rng.range(0.15, 0.7);
    Body { milk, opalescent, clouds, cloud_scale, cloud_soft, cloud_stretch, cloud_axis, cloud_colour, cloud_tint, drift, ior, thickness, depth, dispersion }
}
