//! The two endless sounds, as pull generators: the rolling rumble and the ambient pad.
//! Both are ported from audio.ts (`startRoll`/`setRolling`/`setSurface`, `startPad`).

use crate::dsp::{self, Biquad, FilterKind, Rng, SR, Wave, approach};
use crate::sfx::Surface;

/// The rolling rumble: looped white noise through a surface-shaped filter, its gain driven
/// every frame by total marble speed (`min(0.35, speed * 0.02) * tone.gain`, 0.08 s smoothing;
/// filter frequency and Q glide with 0.05 s, the filter type switches at once).
#[derive(Clone, Debug)]
pub struct RollingSynth {
    rng: Rng,
    filter: Biquad,
    freq: f64,
    q: f64,
    target_freq: f64,
    target_q: f64,
    surface: Surface,
    gain: f64,
    target_gain: f64,
}

impl RollingSynth {
    pub fn new(seed: u32) -> Self {
        // startRoll(): lowpass 420 Hz, default Q, silent; unlock() then sets the surface.
        let mut s = Self {
            rng: Rng::new(seed),
            filter: Biquad::new(FilterKind::Lowpass, 420.0, 1.0),
            freq: 420.0,
            q: 1.0,
            target_freq: 420.0,
            target_q: 1.0,
            surface: Surface::Concrete,
            gain: 0.0,
            target_gain: 0.0,
        };
        s.set_surface(Surface::Concrete);
        s
    }

    pub fn set_surface(&mut self, surface: Surface) {
        self.surface = surface;
        let t = surface.roll_tone();
        self.filter.set_kind(t.filter);
        self.target_freq = t.freq;
        self.target_q = t.q;
    }

    pub fn surface(&self) -> Surface {
        self.surface
    }

    /// `setRolling(speed)`: total marble speed this frame.
    pub fn set_speed(&mut self, speed: f64) {
        self.target_gain = (speed.max(0.0) * 0.02).min(0.35) * self.surface.roll_tone().gain;
    }

    /// Add the next `out.len()` mono samples, scaled by `volume`.
    pub fn fill(&mut self, out: &mut [f32], volume: f32) {
        for o in out.iter_mut() {
            self.freq = approach(self.freq, self.target_freq, 0.05);
            self.q = approach(self.q, self.target_q, 0.05);
            self.gain = approach(self.gain, self.target_gain, 0.08);
            self.filter.set(self.freq, self.q);
            let y = self.filter.process(self.rng.noise()) * self.gain;
            *o += (y as f32) * volume;
        }
    }
}

/// The arena moods `startPad` knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mood {
    Bright,
    Calm,
    Night,
    Cold,
    Ominous,
}

impl Mood {
    pub const ALL: [Mood; 5] = [
        Mood::Bright,
        Mood::Calm,
        Mood::Night,
        Mood::Cold,
        Mood::Ominous,
    ];

    pub fn chord(self) -> [f64; 4] {
        match self {
            Mood::Bright => [261.6, 329.6, 392.0, 493.9],
            Mood::Calm => [220.0, 277.2, 329.6, 415.3],
            Mood::Night => [196.0, 233.1, 293.7, 349.2],
            Mood::Cold => [246.9, 311.1, 370.0, 466.2],
            Mood::Ominous => [110.0, 130.8, 155.6, 185.0],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mood::Bright => "bright",
            Mood::Calm => "calm",
            Mood::Night => "night",
            Mood::Cold => "cold",
            Mood::Ominous => "ominous",
        }
    }
}

#[derive(Clone, Debug)]
struct PadVoice {
    freq: f64,
    phase: f64,
    lfo_rate: f64,
    lfo_phase: f64,
}

/// The game's only music: a slow, warm pad, code-generated (no recording, no model). Each
/// chord note sounds an octave down as two sawtooths detuned -6/+6 cents, gain 0.05 with a
/// 0.03 tremolo at 0.07..0.17 Hz, through a lowpass (900 Hz, 500 for ominous), fading in to
/// 0.12 over 3 s. Endless; the game stops it by dropping it.
#[derive(Clone, Debug)]
pub struct PadSynth {
    mood: Mood,
    voices: Vec<PadVoice>,
    filter: Biquad,
    t: u64,
}

impl PadSynth {
    pub fn new(mood: Mood, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let mut voices = Vec::new();
        for f in mood.chord() {
            for det in [-6.0, 6.0] {
                voices.push(PadVoice {
                    freq: f / 2.0 * libm::pow(2.0, det / 1200.0),
                    phase: 0.0,
                    lfo_rate: 0.07 + rng.next() * 0.1,
                    lfo_phase: 0.0,
                });
            }
        }
        let cutoff = if mood == Mood::Ominous { 500.0 } else { 900.0 };
        Self {
            mood,
            voices,
            filter: Biquad::new(FilterKind::Lowpass, cutoff, 1.0),
            t: 0,
        }
    }

    pub fn mood(&self) -> Mood {
        self.mood
    }

    /// Add the next `out.len()` mono samples, scaled by `volume`.
    pub fn fill(&mut self, out: &mut [f32], volume: f32) {
        for o in out.iter_mut() {
            let secs = self.t as f64 / SR;
            let fade = (secs / 3.0).min(1.0) * 0.12;
            let mut sum = 0.0;
            for v in &mut self.voices {
                let dt = v.freq / SR;
                let g = 0.05 + 0.03 * libm::sin(2.0 * core::f64::consts::PI * v.lfo_phase);
                sum += g * dsp::wave_sample(Wave::Sawtooth, v.phase, v.freq, dt);
                v.phase += dt;
                v.phase -= libm::floor(v.phase);
                v.lfo_phase += v.lfo_rate / SR;
                v.lfo_phase -= libm::floor(v.lfo_phase);
            }
            *o += (self.filter.process(sum) * fade) as f32 * volume;
            self.t += 1;
        }
    }
}
