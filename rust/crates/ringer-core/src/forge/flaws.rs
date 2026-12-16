//! Surface flaws: what the glass picked up when it was made (packages/marble-forge/src/flaws.ts).
//! Every marble has its own, from its id alone, in their own random stream: ripple (orange
//! peel), seam, pits, smudge, seeds (tiny bubbles) and stone. One marble in FLAWLESS_ODDS came
//! out of the furnace perfect.

use serde::{Deserialize, Serialize};

use crate::rng::{Rng, hash_string};

use super::generate::r3;

pub const FLAWLESS_ODDS: usize = 25;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SurfaceFlaws {
    pub flawless: bool,
    /// Orange-peel waviness 0..1.
    pub ripple: f64,
    /// Shear seam strength 0 (none) .. 1.
    pub seam: f64,
    /// Open bubbles on the surface, 0..7.
    pub pits: u32,
    /// Fingerprints and haze 0..1.
    pub smudge: f64,
    /// Tiny bubbles in a trail inside the glass, 0..14.
    pub seeds: u32,
    /// An unmelted grain inside.
    pub stone: bool,
    /// Where the seam runs: the shell's turn about x and z, radians.
    pub turn: [f64; 2],
}

pub fn surface_flaws(id: &str) -> SurfaceFlaws {
    use std::f64::consts::PI;
    let mut rng = Rng::new(hash_string(&format!("flaws:{id}")));
    let flawless = rng.int(FLAWLESS_ODDS) == 0;
    let ripple = rng.range(0.15, 0.75);
    let seam = if rng.next() < 0.7 { rng.range(0.35, 1.0) } else { 0.0 };
    let pits = rng.int(8) as u32;
    let smudge = if rng.next() < 0.6 { rng.range(0.15, 0.7) } else { 0.0 };
    let seeds = if rng.next() < 0.45 { 5 + rng.int(10) as u32 } else { 0 };
    let stone = rng.int(12) == 0;
    let t0 = r3(rng.range(-PI, PI));
    let t1 = r3(rng.range(-PI, PI));
    let turn = [t0, t1];
    if flawless {
        return SurfaceFlaws { flawless, ripple: 0.0, seam: 0.0, pits: 0, smudge: 0.0, seeds: 0, stone: false, turn };
    }
    SurfaceFlaws { flawless, ripple: r3(ripple), seam: r3(seam), pits, smudge: r3(smudge), seeds, stone, turn }
}

/// The flaws in words, for an inspector: "Flawless", or "seam, 3 pits, fingerprints". Opaque
/// marbles (clay, steelies) hide what is inside, so their seeds and stones go unmentioned.
pub fn describe_flaws(f: &SurfaceFlaws, opaque: bool) -> String {
    if f.flawless {
        return "Flawless".into();
    }
    let mut out: Vec<String> = Vec::new();
    if f.seam > 0.0 {
        out.push(if f.seam > 0.7 { "heavy seam" } else { "seam" }.into());
    }
    if f.pits != 0 {
        out.push(if f.pits == 1 { "1 pit".into() } else { format!("{} pits", f.pits) });
    }
    if f.smudge > 0.0 {
        out.push("fingerprints".into());
    }
    if f.seeds != 0 && !opaque {
        out.push("seed bubbles".into());
    }
    if f.stone && !opaque {
        out.push("stone".into());
    }
    out.push(if f.ripple > 0.55 { "heavy orange peel" } else { "orange peel" }.into());
    out.join(", ")
}
