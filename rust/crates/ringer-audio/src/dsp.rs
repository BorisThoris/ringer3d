//! The Web Audio building blocks the TS game used, rebuilt offline: automation curves
//! (`AudioParam`), band-limited oscillators, white noise and the spec's biquad filter.
//! All arithmetic is f64 through `libm`, so every target produces the same bits.

use core::f64::consts::PI;

/// Output sample rate for everything in this crate.
pub const SAMPLE_RATE: u32 = 48_000;
pub(crate) const SR: f64 = SAMPLE_RATE as f64;
pub(crate) const NYQUIST: f64 = SR / 2.0;

/// Seconds to whole samples (rounded up, so a stop time is never cut short).
pub(crate) fn samples(secs: f64) -> usize {
    libm::ceil(secs * SR - 1e-9).max(0.0) as usize
}

/// mulberry32, the same generator as ringer-core's `Rng` (copied to keep this crate free of
/// the physics dependency). Stands in for every `Math.random()` in the TS audio code.
#[derive(Clone, Debug)]
pub struct Rng {
    state: u32,
}

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self {
            state: if seed == 0 { 0x9e37_79b9 } else { seed },
        }
    }
    /// Uniform in [0, 1).
    pub fn next(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f64 / 4294967296.0
    }
    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
    /// An independent stream (for one noise source, one LFO, ...).
    pub fn fork(&mut self) -> Rng {
        let s = (self.next() * 4294967296.0) as u32;
        Rng::new(s.wrapping_mul(0x85eb_ca6b) ^ 0xc2b2_ae35)
    }
    /// White noise in [-1, 1), like the TS noise buffer (`Math.random() * 2 - 1`).
    pub fn noise(&mut self) -> f64 {
        self.next() * 2.0 - 1.0
    }
}

#[derive(Clone, Copy, Debug)]
enum Ev {
    Set,
    Linear,
    Exp,
}

/// An `AudioParam` automation timeline: `setValueAtTime`, `linearRampToValueAtTime` and
/// `exponentialRampToValueAtTime`, evaluated exactly as the Web Audio spec defines them.
#[derive(Clone, Debug)]
pub(crate) struct Param {
    default: f64,
    events: Vec<(Ev, f64, f64)>,
}

impl Param {
    pub fn constant(v: f64) -> Self {
        Self {
            default: v,
            events: Vec::new(),
        }
    }
    pub fn set(mut self, t: f64, v: f64) -> Self {
        self.events.push((Ev::Set, t, v));
        self
    }
    pub fn linear(mut self, t: f64, v: f64) -> Self {
        self.events.push((Ev::Linear, t, v));
        self
    }
    pub fn exp(mut self, t: f64, v: f64) -> Self {
        self.events.push((Ev::Exp, t, v));
        self
    }
    /// Value at time `t` (seconds). Events must be added in time order, as the TS code does.
    pub fn at(&self, t: f64) -> f64 {
        let (mut t0, mut v0) = (0.0, self.default);
        for &(kind, te, ve) in &self.events {
            if t >= te {
                t0 = te;
                v0 = ve;
                continue;
            }
            // `t` lies before this event: ramp towards it, or hold.
            return match kind {
                Ev::Set => v0,
                Ev::Linear => v0 + (ve - v0) * (t - t0) / (te - t0),
                Ev::Exp => {
                    if v0 == 0.0 || ve == 0.0 || (v0 < 0.0) != (ve < 0.0) {
                        v0
                    } else {
                        v0 * libm::pow(ve / v0, (t - t0) / (te - t0))
                    }
                }
            };
        }
        v0
    }
}

/// `envelope()` from uiSounds.ts: silence, a linear attack (at least 2 ms), then an
/// exponential fall to 0.0001 at the raw `t + attack + decay`.
pub(crate) fn envelope(t: f64, vol: f64, attack: f64, decay: f64) -> Param {
    Param::constant(0.0)
        .set(t, 0.0)
        .linear(t + attack.max(0.002), vol)
        .exp(t + attack + decay, 0.0001)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wave {
    Sine,
    Triangle,
    Sawtooth,
}

/// One oscillator: started at phase 0 at `start`, stopped at `stop`, frequency and gain
/// automated, written additively into `out` (which begins at time 0).
pub(crate) struct Osc<'a> {
    pub wave: Wave,
    pub freq: &'a Param,
    pub detune_cents: f64,
    pub gain: &'a Param,
    pub start: f64,
    pub stop: f64,
}

impl Osc<'_> {
    pub fn add_into(&self, out: &mut [f64]) {
        let a = samples(self.start).min(out.len());
        let b = samples(self.stop).min(out.len());
        let det = libm::pow(2.0, self.detune_cents / 1200.0);
        let mut phase = 0.0f64;
        for (i, o) in out.iter_mut().enumerate().take(b).skip(a) {
            let t = i as f64 / SR;
            let f = (self.freq.at(t) * det).clamp(-NYQUIST, NYQUIST);
            let dt = f / SR;
            *o += self.gain.at(t) * wave_sample(self.wave, phase, f, dt);
            phase += dt;
            phase -= libm::floor(phase);
        }
    }
}

/// One sample of a band-limited wave at `phase` in [0, 1). Web Audio's built-in waves are
/// band-limited Fourier series; triangle is additive up to Nyquist (and at most the 63rd
/// harmonic: its amplitude is 1/n^2, so the 63rd is already -72 dB and the rest only cost CPU),
/// sawtooth uses polyBLEP (cheap enough for the endless pad), sine is exact.
pub(crate) fn wave_sample(wave: Wave, phase: f64, f: f64, dt: f64) -> f64 {
    match wave {
        Wave::Sine => libm::sin(2.0 * PI * phase),
        Wave::Triangle => {
            // 8/pi^2 * sum over odd n of (-1)^k sin(n x)/n^2, sin(n x) by Chebyshev recurrence.
            let x = 2.0 * PI * phase;
            let n_max = if f.abs() > 0.0 {
                ((NYQUIST / f.abs()) as usize).min(63)
            } else {
                1
            }
            .max(1);
            let (s1, c2) = (libm::sin(x), 2.0 * libm::cos(x));
            let (mut prev, mut cur) = (0.0, s1);
            let mut sum = 0.0;
            let mut n = 1usize;
            while n <= n_max {
                if n % 2 == 1 {
                    let sign = if (n / 2) % 2 == 0 { 1.0 } else { -1.0 };
                    sum += sign * cur / (n * n) as f64;
                }
                let next = c2 * cur - prev;
                prev = cur;
                cur = next;
                n += 1;
            }
            sum * 8.0 / (PI * PI)
        }
        Wave::Sawtooth => {
            // Rising from 0, wrapping +1 -> -1 at phase 0.5 (Web Audio's phase).
            let q = phase + 0.5;
            let q = q - libm::floor(q);
            2.0 * q - 1.0 - poly_blep(q, dt.abs())
        }
    }
}

fn poly_blep(t: f64, dt: f64) -> f64 {
    if dt <= 0.0 {
        0.0
    } else if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    Lowpass,
    Highpass,
    Bandpass,
}

/// `BiquadFilterNode`, with the Web Audio spec's coefficients: for lowpass/highpass `q` is a
/// resonance in dB, for bandpass it is the linear Q.
#[derive(Clone, Debug)]
pub(crate) struct Biquad {
    pub kind: FilterKind,
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
    last: (f64, f64),
}

impl Biquad {
    pub fn new(kind: FilterKind, freq: f64, q: f64) -> Self {
        let mut f = Self {
            kind,
            b: [0.0; 3],
            a: [0.0; 2],
            x: [0.0; 2],
            y: [0.0; 2],
            last: (f64::NAN, f64::NAN),
        };
        f.set(freq, q);
        f
    }
    pub fn set_kind(&mut self, kind: FilterKind) {
        if kind != self.kind {
            self.kind = kind;
            self.last = (f64::NAN, f64::NAN);
        }
    }
    pub fn set(&mut self, freq: f64, q: f64) {
        if self.last.0 == freq && self.last.1 == q {
            return;
        }
        self.last = (freq, q);
        let f0 = freq.clamp(1.0, NYQUIST - 1.0);
        let w0 = 2.0 * PI * f0 / SR;
        let (sn, cs) = (libm::sin(w0), libm::cos(w0));
        let (b0, b1, b2, alpha) = match self.kind {
            FilterKind::Lowpass => {
                let al = sn / (2.0 * libm::pow(10.0, q / 20.0));
                ((1.0 - cs) / 2.0, 1.0 - cs, (1.0 - cs) / 2.0, al)
            }
            FilterKind::Highpass => {
                let al = sn / (2.0 * libm::pow(10.0, q / 20.0));
                ((1.0 + cs) / 2.0, -(1.0 + cs), (1.0 + cs) / 2.0, al)
            }
            FilterKind::Bandpass => {
                let al = sn / (2.0 * q.max(1e-4));
                (al, 0.0, -al, al)
            }
        };
        let a0 = 1.0 + alpha;
        self.b = [b0 / a0, b1 / a0, b2 / a0];
        self.a = [-2.0 * cs / a0, (1.0 - alpha) / a0];
    }
    pub fn process(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0]
            - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// A burst of white noise through an automated filter and gain (the TS noise buffer
/// sources), written additively into `out`.
pub(crate) struct Noise<'a> {
    pub filter: FilterKind,
    pub freq: &'a Param,
    pub q: f64,
    pub gain: &'a Param,
    pub start: f64,
    pub stop: f64,
}

impl Noise<'_> {
    pub fn add_into(&self, out: &mut [f64], rng: &mut Rng) {
        let mut rng = rng.fork();
        let a = samples(self.start).min(out.len());
        let b = samples(self.stop).min(out.len());
        let mut bq = Biquad::new(self.filter, self.freq.at(self.start), self.q);
        for (i, o) in out.iter_mut().enumerate().take(b).skip(a) {
            let t = i as f64 / SR;
            bq.set(self.freq.at(t), self.q);
            *o += self.gain.at(t) * bq.process(rng.noise());
        }
    }
}

/// `setTargetAtTime` smoothing: one sample's step towards `target` with time constant `tau`.
pub(crate) fn approach(v: f64, target: f64, tau: f64) -> f64 {
    v + (target - v) * (1.0 - libm::exp(-1.0 / (tau * SR)))
}

/// Where the safety limiter starts bending: everything quieter passes untouched.
pub(crate) const LIMIT_KNEE: f64 = 0.9;

/// To f32 through a soft knee: identity up to ±0.9, then a tanh curve that never reaches ±1.
/// Web Audio floats had no ceiling before the sfx bus (0.8); a rendered buffer does. Only the
/// hardest marble clacks reach it, on some seeds (raw peaks up to ~1.07 over 400 seeds).
pub(crate) fn to_f32(buf: &[f64]) -> Vec<f32> {
    buf.iter()
        .map(|&x| {
            let a = x.abs();
            let y = if a <= LIMIT_KNEE {
                a
            } else {
                LIMIT_KNEE + (1.0 - LIMIT_KNEE) * libm::tanh((a - LIMIT_KNEE) / (1.0 - LIMIT_KNEE))
            };
            (y.copysign(x)) as f32
        })
        .collect()
}
