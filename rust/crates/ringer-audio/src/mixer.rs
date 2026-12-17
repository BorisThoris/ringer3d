//! A small mixer model the game can drive: voices with a limit, per-category volume, the
//! clack throttle, the rolling rumble and the pad. The Bevy glue either pulls samples from
//! [`Mixer::fill_stereo`] into its own stream, or ignores the mixer and plays
//! [`crate::render`] buffers with [`Volumes::gain`].
//!
//! Ported from audio.ts: the sfx and music buses and their defaults (0.8 / 0.35, the
//! `Settings.sfx` / `Settings.music` fields in ringer-core save.rs), the 12 ms clack throttle,
//! the rolling and pad sources. New: master and ui trims, the voice limit, distance gain and
//! stereo pan (the TS game was mono and had no limit).

use crate::continuous::{Mood, PadSynth, RollingSynth};
use crate::dsp::SR;
use crate::sfx::{CLACK_GATE, Category, Sfx, Surface, clack_volume, render_seeded};

/// Slider values, 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volumes {
    /// New: everything.
    pub master: f64,
    /// `Settings.sfx`: game sounds, and (as in TS, where UI sounds went to the sfx bus) UI too.
    pub sfx: f64,
    /// `Settings.music`: the pad.
    pub music: f64,
    /// New: a trim on UI sounds, applied on top of `sfx`.
    pub ui: f64,
}

impl Default for Volumes {
    fn default() -> Self {
        Self {
            master: 1.0,
            sfx: 0.8,
            music: 0.35,
            ui: 1.0,
        }
    }
}

impl Volumes {
    /// From ringer-core `Settings { sfx, music, .. }`.
    pub fn from_settings(sfx: f64, music: f64) -> Self {
        Self {
            sfx,
            music,
            ..Self::default()
        }
    }

    /// The gain a sound of `category` gets.
    pub fn gain(&self, category: Category) -> f32 {
        let c = match category {
            Category::Sfx => self.sfx,
            Category::Ui => self.sfx * self.ui,
            Category::Music => self.music,
        };
        (self.master * c).clamp(0.0, 1.0) as f32
    }
}

/// New: Web Audio's "inverse" distance model, `ref / (ref + rolloff * (max(d, ref) - ref))`.
pub fn distance_gain(distance: f64, ref_distance: f64, rolloff: f64) -> f64 {
    let r = ref_distance.max(1e-6);
    r / (r + rolloff.max(0.0) * (distance.max(r) - r))
}

/// New: equal-power pan, -1 left .. +1 right, to (left, right) gains.
pub fn pan_gains(pan: f64) -> (f32, f32) {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * core::f64::consts::FRAC_PI_4;
    (libm::cos(a) as f32, libm::sin(a) as f32)
}

pub type VoiceId = u64;

#[derive(Clone, Debug)]
struct Voice {
    id: VoiceId,
    samples: Vec<f32>,
    pos: usize,
    gain: f32,
    pan: (f32, f32),
    category: Category,
}

/// Default number of one-shot voices before the nearest-to-finished one is stolen.
pub const DEFAULT_MAX_VOICES: usize = 32;

#[derive(Clone, Debug)]
pub struct Mixer {
    pub volumes: Volumes,
    pub max_voices: usize,
    voices: Vec<Voice>,
    roll: RollingSynth,
    pad: Option<PadSynth>,
    seed: u32,
    next_id: VoiceId,
    /// Samples mixed so far: the mixer's clock.
    clock: u64,
    last_clack: Option<u64>,
    scratch: Vec<f32>,
}

impl Mixer {
    pub fn new(volumes: Volumes, seed: u32) -> Self {
        Self {
            volumes,
            max_voices: DEFAULT_MAX_VOICES,
            voices: Vec::new(),
            roll: RollingSynth::new(seed ^ 0x5eed_0001),
            pad: None,
            seed,
            next_id: 1,
            clock: 0,
            last_clack: None,
            scratch: Vec::new(),
        }
    }

    /// Seconds mixed so far.
    pub fn time(&self) -> f64 {
        self.clock as f64 / SR
    }

    pub fn active_voices(&self) -> usize {
        self.voices.len()
    }

    /// Play `event` now. `gain` is extra (e.g. [`distance_gain`]), `pan` -1..1. Returns
    /// `None` when the event makes no sound: a clack under the gate or within 12 ms of the
    /// last one (audio.ts), or a zero gain.
    pub fn trigger(&mut self, event: Sfx, gain: f64, pan: f64) -> Option<VoiceId> {
        if let Sfx::Clack { strength, .. } = event {
            if let Some(last) = self.last_clack {
                if (self.clock - last) as f64 / SR < 0.012 {
                    return None;
                }
            }
            // As audio.ts: the throttle is armed before the gate, so a too-soft clack still
            // holds off the next one for 12 ms.
            self.last_clack = Some(self.clock);
            if clack_volume(strength) < CLACK_GATE {
                return None;
            }
        }
        if gain <= 0.0 {
            return None;
        }
        let id = self.next_id;
        self.next_id += 1;
        let samples = render_seeded(
            &event,
            event.default_seed() ^ self.seed ^ (id as u32).wrapping_mul(0x9e37_79b9),
        );
        if samples.is_empty() {
            return None;
        }
        if self.voices.len() >= self.max_voices.max(1) {
            // Steal the voice closest to its end.
            let steal = (0..self.voices.len())
                .min_by_key(|&i| self.voices[i].samples.len() - self.voices[i].pos)
                .unwrap();
            self.voices.swap_remove(steal);
        }
        self.voices.push(Voice {
            id,
            samples,
            pos: 0,
            gain: gain.min(4.0) as f32,
            pan: pan_gains(pan),
            category: event.category(),
        });
        Some(id)
    }

    pub fn stop(&mut self, id: VoiceId) {
        self.voices.retain(|v| v.id != id);
    }

    pub fn set_surface(&mut self, surface: Surface) {
        self.roll.set_surface(surface);
    }

    /// Total marble speed this frame (audio.ts `setRolling`).
    pub fn set_rolling(&mut self, speed: f64) {
        self.roll.set_speed(speed);
    }

    pub fn start_pad(&mut self, mood: Mood) {
        self.pad = Some(PadSynth::new(mood, self.seed ^ 0x9ad0_0000 ^ mood as u32));
    }

    pub fn stop_pad(&mut self) {
        self.pad = None;
    }

    /// Mix the next `out.len()` mono samples into `out` (overwritten), clipped to ±1.
    pub fn fill_mono(&mut self, out: &mut [f32]) {
        out.iter_mut().for_each(|o| *o = 0.0);
        self.fill_beds(out);
        let vols = self.volumes;
        for v in &mut self.voices {
            let g = v.gain * vols.gain(v.category);
            let n = (v.samples.len() - v.pos).min(out.len());
            for (o, s) in out[..n].iter_mut().zip(&v.samples[v.pos..v.pos + n]) {
                *o += s * g;
            }
            v.pos += n;
        }
        self.finish(out.len());
        out.iter_mut().for_each(|o| *o = o.clamp(-1.0, 1.0));
    }

    /// Mix the next `out.len() / 2` stereo frames, interleaved L R, clipped to ±1. The beds
    /// (rolling, pad) are centred.
    pub fn fill_stereo(&mut self, out: &mut [f32]) {
        let frames = out.len() / 2;
        let mut bed = core::mem::take(&mut self.scratch);
        bed.clear();
        bed.resize(frames, 0.0);
        self.fill_beds(&mut bed);
        let c = core::f32::consts::FRAC_1_SQRT_2;
        for (i, b) in bed.iter().enumerate() {
            out[2 * i] = b * c;
            out[2 * i + 1] = b * c;
        }
        self.scratch = bed;
        let vols = self.volumes;
        for v in &mut self.voices {
            let g = v.gain * vols.gain(v.category);
            let n = (v.samples.len() - v.pos).min(frames);
            for (i, s) in v.samples[v.pos..v.pos + n].iter().enumerate() {
                out[2 * i] += s * g * v.pan.0;
                out[2 * i + 1] += s * g * v.pan.1;
            }
            v.pos += n;
        }
        self.finish(frames);
        out.iter_mut().for_each(|o| *o = o.clamp(-1.0, 1.0));
    }

    fn fill_beds(&mut self, out: &mut [f32]) {
        let sfx = self.volumes.gain(Category::Sfx);
        self.roll.fill(out, sfx);
        if let Some(pad) = &mut self.pad {
            pad.fill(out, self.volumes.gain(Category::Music));
        }
    }

    fn finish(&mut self, frames: usize) {
        self.voices.retain(|v| v.pos < v.samples.len());
        self.clock += frames as u64;
    }
}
