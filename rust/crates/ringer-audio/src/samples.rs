//! The recorded contact sounds, chosen exactly as audio.ts chooses them.
//!
//! The TS game plays a Kenney *Impact Sounds* recording (CC0, `assets/sfx/`, see
//! `assets/CREDITS.md`) for every contact and for the flick, and only synthesises one when no
//! recording is loaded. This module is that choice as data: [`sample_for`] says which file to
//! play, how loud and how fast; `None` means "render the synth" ([`crate::render`]). Decoding
//! and playback (ogg) are the game's job; this crate ships the files but no decoder.

use crate::dsp::Rng;
use crate::sfx::{CLACK_GATE, ContactKind, Sfx, Surface, clack_volume};

/// Recordings per sound set (`TAKES` in audio.ts): files `<set>_000.ogg` .. `<set>_004.ogg`.
pub const TAKES: usize = 5;

/// Folder of the recordings, relative to the crate root.
pub const SAMPLE_DIR: &str = "assets/sfx";

/// `SURFACE_SOUNDS` in audio.ts: each ground's boundary hit (`kerb`) and flick (`tap`)
/// recordings and their loudness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceSounds {
    pub kerb: &'static str,
    pub tap: &'static str,
    pub kerb_vol: f64,
    pub tap_vol: f64,
}

impl Surface {
    pub fn sounds(self) -> SurfaceSounds {
        let (kerb, tap, kerb_vol, tap_vol) = match self {
            Surface::Wood => ("impactWood_medium", "impactWood_light", 0.9, 0.5),
            Surface::Concrete => ("impactPlate_medium", "footstep_concrete", 0.8, 0.35),
            Surface::Grass => ("impactSoft_heavy", "footstep_grass", 0.9, 0.4),
            Surface::Sand => ("impactSoft_heavy", "impactSoft_medium", 0.8, 0.35),
            Surface::Ice => ("impactPlate_light", "footstep_snow", 0.8, 0.3),
            Surface::Gravel => ("impactMining", "footstep_concrete", 0.8, 0.45),
            Surface::Turf => ("impactWood_medium", "footstep_carpet", 0.9, 0.45),
        };
        SurfaceSounds {
            kerb,
            tap,
            kerb_vol,
            tap_vol,
        }
    }
}

/// Every sound set the game uses (75 files with [`TAKES`] each).
pub const SAMPLE_SETS: [&str; 15] = [
    "impactGlass_light",
    "impactGlass_medium",
    "impactGlass_heavy",
    "impactPunch_medium",
    "impactWood_medium",
    "impactWood_light",
    "impactPlate_medium",
    "impactPlate_light",
    "impactSoft_heavy",
    "impactSoft_medium",
    "impactMining",
    "footstep_concrete",
    "footstep_grass",
    "footstep_snow",
    "footstep_carpet",
];

/// The file of take `i` of `set`, relative to [`SAMPLE_DIR`].
pub fn take_file(set: &str, i: usize) -> String {
    format!("{set}_{i:03}.ogg")
}

/// Every recording file name, relative to [`SAMPLE_DIR`].
pub fn all_sample_files() -> Vec<String> {
    SAMPLE_SETS
        .iter()
        .flat_map(|s| (0..TAKES).map(move |i| take_file(s, i)))
        .collect()
}

/// How to play one recording: `file` (relative to [`SAMPLE_DIR`]) at `gain`, with playback
/// `rate` (speed and pitch together, like Web Audio's `playbackRate`). `gain` goes on the
/// sfx bus, like the synth.
#[derive(Clone, Debug, PartialEq)]
pub struct SamplePlay {
    pub set: &'static str,
    pub take: usize,
    pub file: String,
    pub gain: f64,
    pub rate: f64,
}

/// `play(name, vol, rate)` in audio.ts: a random take, the rate jittered by 0.94..1.06.
fn play(set: &'static str, gain: f64, rate: f64, seed: u32) -> SamplePlay {
    let mut rng = Rng::new(seed);
    let take = ((rng.next() * TAKES as f64) as usize).min(TAKES - 1);
    let rate = rate * (0.94 + rng.next() * 0.12);
    SamplePlay {
        set,
        take,
        file: take_file(set, take),
        gain,
        rate,
    }
}

/// The recording audio.ts plays for `event` on the current `surface` (boundary hits use the
/// ground's own material; a launch uses its own `surface` field). `None`: no recording is
/// used for this event, or the clack is too soft to sound; play [`crate::render`] instead
/// (which is silent for a too-soft clack). If the game fails to load a file, it falls back to
/// the synth too, as TS did. The 12 ms clack throttle is separate: see [`ClackGate`].
pub fn sample_for(event: &Sfx, surface: Surface, seed: u32) -> Option<SamplePlay> {
    match *event {
        Sfx::Clack { strength, kind } => {
            let vol = clack_volume(strength);
            if vol < CLACK_GATE {
                return None;
            }
            Some(match kind {
                // A mini-golf bumper: a rubbery punch.
                ContactKind::Bumper => play("impactPunch_medium", 0.35 + vol * 0.65, 1.1, seed),
                ContactKind::Kerb => {
                    let s = surface.sounds();
                    play(s.kerb, vol * s.kerb_vol, 1.0, seed)
                }
                ContactKind::Marble => {
                    let set = if vol > 0.75 {
                        "impactGlass_heavy"
                    } else if vol > 0.4 {
                        "impactGlass_medium"
                    } else {
                        "impactGlass_light"
                    };
                    play(set, 0.25 + vol * 0.75, 1.15, seed)
                }
            })
        }
        // The thumb flick: the shooter scuffs the ground as it leaves.
        Sfx::Launch { power, surface } => {
            let s = surface.sounds();
            Some(play(s.tap, s.tap_vol * (0.4 + power * 0.6), 1.0, seed))
        }
        _ => None,
    }
}

/// audio.ts `clack`'s first lines: at most one clack per 12 ms (a too-soft one still counts),
/// and nothing under the volume gate. Applies to recordings and synth alike.
#[derive(Clone, Debug, Default)]
pub struct ClackGate {
    last: Option<f64>,
}

impl ClackGate {
    /// May a clack of `strength` sound at time `now` (seconds)?
    pub fn allow(&mut self, now: f64, strength: f64) -> bool {
        if let Some(last) = self.last {
            if now - last < 0.012 {
                return false;
            }
        }
        self.last = Some(now);
        clack_volume(strength) >= CLACK_GATE
    }
}
