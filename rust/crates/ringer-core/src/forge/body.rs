//! The glass body: how the light gets through a marble (packages/marble-forge/src/body.ts).
//! Follows from the marble's id alone in its own random stream: milk (scattering), clouds
//! suspended in the glass, and the glass itself (index, magnification, depth, dispersion).

use serde::{Deserialize, Serialize};

use crate::jsmath;
use crate::rng::{Rng, hash_string};

use super::generate::r3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloudColour {
    White,
    Base,
    Accent,
    Accent2,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarbleBody {
    /// Light scattering in the glass, 0 (water-clear) .. 1 (milk glass).
    pub milk: f64,
    /// Opal glass: scatters blue, lets warm light through.
    pub opalescent: bool,
    /// Cloud cover 0 (none) .. 1.
    pub clouds: f64,
    /// Cloud size: low = a few big puffs, high = many small ones. 1.6..3.6.
    pub cloud_scale: f64,
    /// Edge softness 0.1 (crisp) .. 0.32 (hazy).
    pub cloud_soft: f64,
    /// Wisps: the clouds are stretched along one axis by this much (1 = round puffs).
    pub cloud_stretch: f64,
    /// The axis the wisps run along, a unit vector.
    pub cloud_axis: [f64; 3],
    pub cloud_colour: CloudColour,
    /// How far the cloud colour leans from white toward its colour, 0..1.
    pub cloud_tint: f64,
    /// Drift speed of the clouds.
    pub drift: f64,
    /// Refractive index 1.44..1.62.
    pub ior: f64,
    /// Magnification: the transmission thickness as a share of the radius, 0.4..0.85.
    pub thickness: f64,
    /// How quickly the glass colour deepens: multiplies the absorption distance, 0.55..1.6.
    pub depth: f64,
    /// Rainbow edges, 0.15..0.7.
    pub dispersion: f64,
}

pub fn marble_body(id: &str) -> MarbleBody {
    let mut rng = Rng::new(hash_string(&format!("body:{id}")));
    // Most glass is clear or a little hazy; one in five is milky.
    let m = rng.next();
    let milk = if m < 0.45 {
        rng.range(0.0, 0.06)
    } else if m < 0.8 {
        rng.range(0.08, 0.3)
    } else {
        rng.range(0.35, 0.8)
    };
    let opalescent = milk > 0.3 && rng.next() < 0.45;
    let c = rng.next();
    let clouds = if c < 0.3 {
        0.0
    } else if c < 0.75 {
        rng.range(0.2, 0.5)
    } else {
        rng.range(0.5, 0.85)
    };
    let cloud_scale = rng.range(1.6, 3.6);
    let cloud_soft = rng.range(0.1, 0.32);
    let wispy = rng.next() < 0.4;
    let cloud_stretch = if wispy { rng.range(1.8, 3.6) } else { rng.range(1.0, 1.3) };
    let z = rng.range(-1.0, 1.0);
    let t = rng.next() * std::f64::consts::PI * 2.0;
    let s = jsmath::sqrt(1.0 - z * z);
    let cloud_axis = [r3(s * jsmath::cos(t)), r3(z), r3(s * jsmath::sin(t))];
    const COLOURS: [CloudColour; 5] = [CloudColour::White, CloudColour::White, CloudColour::Base, CloudColour::Accent, CloudColour::Accent2];
    let cloud_colour = COLOURS[rng.int(COLOURS.len())];
    let cloud_tint = rng.range(0.25, 0.85);
    let drift = rng.range(0.01, 0.07);
    let ior = rng.range(1.44, 1.62);
    let thickness = rng.range(0.4, 0.85);
    let depth = rng.range(0.55, 1.6);
    let dispersion = rng.range(0.15, 0.7);
    MarbleBody {
        milk: r3(milk),
        opalescent,
        clouds: r3(clouds),
        cloud_scale: r3(cloud_scale),
        cloud_soft: r3(cloud_soft),
        cloud_stretch: r3(cloud_stretch),
        cloud_axis,
        cloud_colour,
        cloud_tint: r3(cloud_tint),
        drift: r3(drift),
        ior: r3(ior),
        thickness: r3(thickness),
        depth: r3(depth),
        dispersion: r3(dispersion),
    }
}

/// The body in words, for an inspector: "milky opal glass, wispy accent clouds".
pub fn describe_body(b: &MarbleBody) -> String {
    let glass = if b.milk < 0.07 {
        "clear glass"
    } else if b.milk < 0.32 {
        "hazy glass"
    } else if b.opalescent {
        "opal glass"
    } else {
        "milk glass"
    };
    // `!b.clouds`: zero or NaN.
    if b.clouds == 0.0 || b.clouds.is_nan() {
        return glass.to_string();
    }
    let size = if b.cloud_stretch > 1.6 {
        "wisps"
    } else if b.cloud_scale < 2.2 {
        "big clouds"
    } else {
        "little clouds"
    };
    let cover = if b.clouds > 0.5 { "thick " } else { "" };
    let colour = match b.cloud_colour {
        CloudColour::White => "",
        CloudColour::Base => "tinted ",
        _ => "coloured ",
    };
    format!("{glass}, {cover}{colour}{size}")
}
