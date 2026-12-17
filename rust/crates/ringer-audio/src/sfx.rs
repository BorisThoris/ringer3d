//! Every one-shot sound of the TS game, synthesised from the same recipes.
//!
//! Ported from `src/render/audio.ts` (`clack` synth path, `chime`) and `src/render/uiSounds.ts`
//! (`uiSound`, `revealSting`, `shakeTick`): same notes, steps, waves, envelopes, filters and
//! stop times. `Math.random()` became a seed. The one new sound is [`Sfx::Launch`]: the TS
//! flick only played a Kenney recording and had no synthesised version.

use crate::dsp::{self, FilterKind, Noise, Osc, Param, Rng, Wave, envelope};

/// What a contact hit (session.ts `clack(strength, kind)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContactKind {
    /// Marble on marble: glass.
    Marble,
    /// Marble on the ring's boundary.
    Kerb,
    /// A mini-golf bumper.
    Bumper,
}

/// `audio.ts chime(kind)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Chime {
    Capture,
    Turn,
    Win,
    Lose,
    /// The UI button tap (components.tsx).
    Tap,
}

/// `uiSounds.ts UiSound`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiSound {
    Coin,
    Buy,
    Equip,
    Whoosh,
    Pop,
    Boing,
    CoinFly,
    LevelUp,
    Fanfare,
    Tick,
}

/// `uiSounds.ts RevealTier`: the Marble Bag sting grows with rarity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RevealTier {
    Common,
    Rare,
    Epic,
    Legendary,
}

/// The arena ground (`SurfaceKind` in src/game/arenas.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    Wood,
    Concrete,
    Grass,
    Sand,
    Ice,
    Gravel,
    Turf,
}

/// `ROLL_TONE` in audio.ts: how each surface colours the rolling rumble.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RollTone {
    pub filter: FilterKind,
    pub freq: f64,
    pub q: f64,
    pub gain: f64,
}

impl Surface {
    pub const ALL: [Surface; 7] = [
        Surface::Wood,
        Surface::Concrete,
        Surface::Grass,
        Surface::Sand,
        Surface::Ice,
        Surface::Gravel,
        Surface::Turf,
    ];

    pub fn roll_tone(self) -> RollTone {
        use FilterKind::*;
        let (filter, freq, q, gain) = match self {
            Surface::Wood => (Lowpass, 380.0, 4.0, 1.1),
            Surface::Concrete => (Bandpass, 950.0, 0.7, 0.9),
            Surface::Grass => (Highpass, 2600.0, 0.6, 0.45),
            Surface::Sand => (Bandpass, 3600.0, 0.5, 0.55),
            Surface::Ice => (Bandpass, 1900.0, 3.5, 0.75),
            Surface::Gravel => (Bandpass, 1400.0, 0.6, 1.1),
            Surface::Turf => (Lowpass, 900.0, 0.8, 0.7),
        };
        RollTone {
            filter,
            freq,
            q,
            gain,
        }
    }

    /// `SURFACE_SOUNDS[kind].tapVol` in audio.ts: the flick's loudness on this ground.
    pub fn tap_vol(self) -> f64 {
        match self {
            Surface::Wood => 0.5,
            Surface::Concrete => 0.35,
            Surface::Grass => 0.4,
            Surface::Sand => 0.35,
            Surface::Ice => 0.3,
            Surface::Gravel => 0.45,
            Surface::Turf => 0.45,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Surface::Wood => "wood",
            Surface::Concrete => "concrete",
            Surface::Grass => "grass",
            Surface::Sand => "sand",
            Surface::Ice => "ice",
            Surface::Gravel => "gravel",
            Surface::Turf => "turf",
        }
    }
}

/// Which volume slider a sound answers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Sfx,
    Ui,
    Music,
}

/// One sound event. `render(&event)` turns it into 48 kHz mono samples.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sfx {
    /// A contact: `strength` is the contact impulse the physics reports (session.ts).
    Clack {
        strength: f64,
        kind: ContactKind,
    },
    Chime(Chime),
    Ui(UiSound),
    /// The Marble Bag opening sting.
    Reveal(RevealTier),
    /// A tick of the bag shaking, `i` of `n`, rising in pitch.
    ShakeTick {
        i: u32,
        n: u32,
    },
    /// NEW (not in the TS synth): the thumb flick scuffing the ground, `power` 0..1.
    Launch {
        power: f64,
        surface: Surface,
    },
}

/// `vol = min(1, log10(1 + strength) / 3.2)` from audio.ts `clack`.
pub fn clack_volume(strength: f64) -> f64 {
    (libm::log10(1.0 + strength.max(0.0)) / 3.2).min(1.0)
}

/// Below this clack volume audio.ts plays nothing.
pub const CLACK_GATE: f64 = 0.04;

/// The extra "juice" sounds session.ts `hitJuice` adds to a hit: a boing off a bumper hit
/// harder than 120, a pop on a marble hit harder than 700. (The game also throttles the pop to
/// one per 220 ms, shared with the POW! callout; that throttle stays with the game.)
pub fn hit_juice(strength: f64, kind: ContactKind) -> Option<Sfx> {
    match kind {
        ContactKind::Bumper if strength > 120.0 => Some(Sfx::Ui(UiSound::Boing)),
        ContactKind::Marble if strength > 700.0 => Some(Sfx::Ui(UiSound::Pop)),
        _ => None,
    }
}

impl Sfx {
    pub fn category(&self) -> Category {
        match self {
            Sfx::Clack { .. } | Sfx::Launch { .. } => Category::Sfx,
            Sfx::Chime(Chime::Tap) => Category::Ui,
            Sfx::Chime(_) => Category::Sfx,
            Sfx::Ui(_) | Sfx::Reveal(_) | Sfx::ShakeTick { .. } => Category::Ui,
        }
    }

    /// Length in seconds: the latest `stop()` time of any node the TS recipe starts (sparkles
    /// at their latest possible start), so it does not depend on the seed.
    pub fn duration(&self) -> f64 {
        match *self {
            Sfx::Clack { strength, kind } => {
                if clack_volume(strength) < CLACK_GATE {
                    0.0
                } else if kind == ContactKind::Marble {
                    0.09 + 0.02
                } else {
                    0.16
                }
            }
            Sfx::Chime(c) => {
                let (notes, step) = chime_notes(c);
                (notes.len() - 1) as f64 * step + 0.6
            }
            Sfx::Ui(u) => match u {
                UiSound::Coin => seq_len(2, 0.07, 0.25),
                UiSound::Buy => seq_len(4, 0.06, 0.4).max(SPARKLE_TAIL + 0.8),
                UiSound::Equip => (0.9 + 0.05f64).max(SPARKLE_TAIL + 0.9),
                UiSound::Whoosh => 0.45 + 0.02,
                UiSound::Pop => 0.15 + 0.05,
                UiSound::Boing => 0.45 + 0.05,
                UiSound::CoinFly => seq_len(5, 0.045, 0.18).max(SPARKLE_TAIL + 0.5),
                UiSound::LevelUp => seq_len(4, 0.09, 0.35)
                    .max(0.36 + 0.01 + 1.0 + 0.05)
                    .max(SPARKLE_TAIL + 1.5),
                UiSound::Fanfare => {
                    let mut t = 0.0f64;
                    let mut end = 0.0f64;
                    for (_, d) in FANFARE {
                        end = end.max(t + d * 1.2 + 0.05);
                        t += d;
                    }
                    end.max(SPARKLE_TAIL + 2.0)
                }
                UiSound::Tick => 0.005 + 0.03 + 0.05,
            },
            Sfx::Reveal(tier) => {
                let (t0, notes, step, decay, long) = reveal_plan(tier);
                let mut end = t0 + seq_len(notes.len(), step, decay);
                if tier == RevealTier::Legendary {
                    end = end.max(0.5 + 0.02);
                }
                if long {
                    end = end.max(t0 + SPARKLE_TAIL + 1.6).max(t0 + 0.05 + 1.6 + 0.05);
                }
                end
            }
            Sfx::ShakeTick { .. } => 0.005 + 0.03 + 0.05,
            Sfx::Launch { .. } => LAUNCH_LEN,
        }
    }

    /// A short stable name (file names, logs).
    pub fn name(&self) -> String {
        match *self {
            Sfx::Clack { strength, kind } => format!(
                "clack-{}-{}",
                format!("{kind:?}").to_lowercase(),
                strength as i64
            ),
            Sfx::Chime(c) => format!("chime-{}", format!("{c:?}").to_lowercase()),
            Sfx::Ui(u) => format!("ui-{}", format!("{u:?}").to_lowercase()),
            Sfx::Reveal(t) => format!("reveal-{}", format!("{t:?}").to_lowercase()),
            Sfx::ShakeTick { i, n } => format!("shake-tick-{i}of{n}"),
            Sfx::Launch { power, surface } => {
                format!("launch-{}-p{}", surface.name(), (power * 100.0) as i64)
            }
        }
    }

    /// One example of every sound the game makes (clack and launch at a few strengths).
    pub fn catalog() -> Vec<Sfx> {
        let mut v = Vec::new();
        for kind in [ContactKind::Marble, ContactKind::Kerb, ContactKind::Bumper] {
            for strength in [20.0, 200.0, 900.0, 3000.0] {
                v.push(Sfx::Clack { strength, kind });
            }
        }
        for c in [
            Chime::Capture,
            Chime::Turn,
            Chime::Win,
            Chime::Lose,
            Chime::Tap,
        ] {
            v.push(Sfx::Chime(c));
        }
        for u in [
            UiSound::Coin,
            UiSound::Buy,
            UiSound::Equip,
            UiSound::Whoosh,
            UiSound::Pop,
            UiSound::Boing,
            UiSound::CoinFly,
            UiSound::LevelUp,
            UiSound::Fanfare,
            UiSound::Tick,
        ] {
            v.push(Sfx::Ui(u));
        }
        for t in [
            RevealTier::Common,
            RevealTier::Rare,
            RevealTier::Epic,
            RevealTier::Legendary,
        ] {
            v.push(Sfx::Reveal(t));
        }
        for i in [0, 3, 7] {
            v.push(Sfx::ShakeTick { i, n: 8 });
        }
        for s in Surface::ALL {
            v.push(Sfx::Launch {
                power: 0.8,
                surface: s,
            });
        }
        v.push(Sfx::Launch {
            power: 0.1,
            surface: Surface::Concrete,
        });
        v
    }

    /// A fixed seed per event, so `render` is a pure function of the event.
    pub fn default_seed(&self) -> u32 {
        // FNV-1a over the name.
        let mut h: u32 = 0x811c_9dc5;
        for b in self.name().bytes() {
            h ^= b as u32;
            h = h.wrapping_mul(0x0100_0193);
        }
        h
    }
}

/// 48 kHz mono samples for `event`, with the event's fixed seed.
pub fn render(event: &Sfx) -> Vec<f32> {
    render_seeded(event, event.default_seed())
}

/// As [`render`], with an explicit seed for the random parts the TS code drew from
/// `Math.random()` (clack pitch, noise, sparkles). Same seed, same samples, on every target.
/// Output passes a soft-knee safety limiter above ±0.9 (see `dsp::to_f32`); every recipe
/// except the hardest marble clacks stays below the knee and is untouched.
pub fn render_seeded(event: &Sfx, seed: u32) -> Vec<f32> {
    let mut buf = vec![0.0f64; dsp::samples(event.duration())];
    if buf.is_empty() {
        return Vec::new();
    }
    let mut rng = Rng::new(seed);
    let g = &mut Ctx {
        out: &mut buf,
        rng: &mut rng,
    };
    match *event {
        Sfx::Clack { strength, kind } => clack(g, strength, kind),
        Sfx::Chime(c) => chime(g, c),
        Sfx::Ui(u) => ui(g, u),
        Sfx::Reveal(t) => reveal(g, t),
        Sfx::ShakeTick { i, n } => tone(
            g,
            1800.0 + (i as f64 / n.max(1) as f64) * 1400.0,
            0.0,
            0.07,
            0.03,
            Kind::Sine,
            0.005,
        ),
        Sfx::Launch { power, surface } => launch(g, power, surface),
    }
    dsp::to_f32(&buf)
}

struct Ctx<'a> {
    out: &'a mut [f64],
    rng: &'a mut Rng,
}

// ---- audio.ts ----------------------------------------------------------------------------

fn clack(g: &mut Ctx, strength: f64, kind: ContactKind) {
    let vol = clack_volume(strength);
    if vol < CLACK_GATE {
        return;
    }
    if kind != ContactKind::Marble {
        // The synthesised boundary thump (the TS fallback when no recording is loaded).
        let freq = Param::constant(180.0).set(0.0, 180.0).exp(0.12, 70.0);
        let gain = Param::constant(0.6 * vol)
            .set(0.0, 0.6 * vol)
            .exp(0.15, 0.001 * vol);
        Osc {
            wave: Wave::Triangle,
            freq: &freq,
            detune_cents: 0.0,
            gain: &gain,
            start: 0.0,
            stop: 0.16,
        }
        .add_into(g.out);
        return;
    }
    // Two inharmonic sine partials + a click of filtered noise = convincing glass.
    let base = 2600.0 + g.rng.next() * 900.0;
    for (mult, amp, dec) in [(1.0, 0.5, 0.09), (2.76, 0.25, 0.05), (5.4, 0.1, 0.025)] {
        let freq = Param::constant(base * mult);
        let gain = Param::constant(amp * vol)
            .set(0.0, amp * vol)
            .exp(dec, 0.0001 * vol);
        Osc {
            wave: Wave::Sine,
            freq: &freq,
            detune_cents: 0.0,
            gain: &gain,
            start: 0.0,
            stop: dec + 0.02,
        }
        .add_into(g.out);
    }
    let gain = Param::constant(0.5 * vol)
        .set(0.0, 0.5 * vol)
        .exp(0.02, 0.0001 * vol);
    Noise {
        filter: FilterKind::Bandpass,
        freq: &Param::constant(5000.0),
        q: 1.2,
        gain: &gain,
        start: 0.0,
        stop: 0.03,
    }
    .add_into(g.out, g.rng);
}

fn chime_notes(kind: Chime) -> (&'static [f64], f64) {
    match kind {
        Chime::Capture => (&[880.0, 1108.7, 1318.5], 0.07),
        Chime::Win => (&[523.3, 659.3, 784.0, 1046.5, 1318.5], 0.11),
        Chime::Lose => (&[392.0, 349.2, 293.7], 0.07),
        Chime::Turn => (&[660.0, 990.0], 0.07),
        Chime::Tap => (&[1200.0], 0.0),
    }
}

fn chime(g: &mut Ctx, kind: Chime) {
    let (notes, step) = chime_notes(kind);
    let wave = if kind == Chime::Lose {
        Wave::Triangle
    } else {
        Wave::Sine
    };
    let vol = if kind == Chime::Tap { 0.08 } else { 0.22 };
    let fall = if kind == Chime::Tap { 0.05 } else { 0.5 };
    for (i, &f) in notes.iter().enumerate() {
        let t = i as f64 * step;
        let gain = Param::constant(0.0)
            .set(t, 0.0)
            .linear(t + 0.01, vol)
            .exp(t + fall, 0.0001);
        Osc {
            wave,
            freq: &Param::constant(f),
            detune_cents: 0.0,
            gain: &gain,
            start: t,
            stop: t + 0.6,
        }
        .add_into(g.out);
    }
}

// ---- uiSounds.ts -------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Sine,
    Triangle,
    Bell,
}

/// The latest stop of a sparkle tone, relative to the end of its scatter window.
const SPARKLE_TAIL: f64 = 0.005 + 0.06 + 0.05;

fn seq_len(n: usize, step: f64, decay: f64) -> f64 {
    (n - 1) as f64 * step + 0.005 + decay + 0.05
}

/// `tone()`: a sine, a triangle, or a glassy bell (inharmonic partials that fade fast).
fn tone(g: &mut Ctx, f: f64, t: f64, vol: f64, decay: f64, kind: Kind, attack: f64) {
    let bell = [
        (1.0, 1.0, decay),
        (2.76, 0.45, decay.min(0.11)),
        (5.4, 0.2, decay.min(0.055)),
    ];
    let parts: &[(f64, f64, f64)] = if kind == Kind::Bell {
        &bell
    } else {
        &bell[..1]
    };
    let wave = if kind == Kind::Triangle {
        Wave::Triangle
    } else {
        Wave::Sine
    };
    for &(m, a, d) in parts {
        let gain = envelope(t, vol * a, attack, d);
        Osc {
            wave,
            freq: &Param::constant(f * m),
            detune_cents: 0.0,
            gain: &gain,
            start: t,
            stop: t + attack + d + 0.05,
        }
        .add_into(g.out);
    }
}

fn seq(g: &mut Ctx, notes: &[f64], step: f64, vol: f64, decay: f64, kind: Kind, t0: f64) {
    for (i, &f) in notes.iter().enumerate() {
        tone(g, f, t0 + i as f64 * step, vol, decay, kind, 0.005);
    }
}

/// Random high pings scattered over `sec`.
fn sparkle(g: &mut Ctx, sec: f64, count: usize, lo: f64, hi: f64, vol: f64, t0: f64) {
    for _ in 0..count {
        let f = lo + g.rng.next() * (hi - lo);
        let t = t0 + g.rng.next() * sec;
        let v = vol * (0.3 + g.rng.next() * 0.7);
        tone(g, f, t, v, 0.06, Kind::Sine, 0.005);
    }
}

/// Filtered noise sweeping `lo` -> `hi` Hz over `sec`, swelling in then out.
fn noise_sweep(
    g: &mut Ctx,
    sec: f64,
    lo: f64,
    hi: f64,
    vol: f64,
    t0: f64,
    q: f64,
    filter: FilterKind,
) {
    let freq = Param::constant(lo).set(t0, lo).exp(t0 + sec, hi.max(20.0));
    let gain = Param::constant(0.0)
        .set(t0, 0.0)
        .linear(t0 + sec * 0.5, vol)
        .linear(t0 + sec, 0.0);
    Noise {
        filter,
        freq: &freq,
        q,
        gain: &gain,
        start: t0,
        stop: t0 + sec + 0.02,
    }
    .add_into(g.out, g.rng);
}

/// A sine whose frequency follows linear ramps through `points`; `harmonic` adds the octave.
fn sweep(g: &mut Ctx, points: &[(f64, f64)], vol: f64, decay: f64, t0: f64, harmonic: f64) {
    let hs: &[f64] = if harmonic != 0.0 { &[1.0, 2.0] } else { &[1.0] };
    for &h in hs {
        let mut freq = Param::constant(points[0].1 * h).set(t0, points[0].1 * h);
        for &(t, f) in &points[1..] {
            freq = freq.linear(t0 + t, f * h);
        }
        let gain = envelope(
            t0,
            if h == 1.0 { vol } else { vol * harmonic },
            0.003,
            decay,
        );
        Osc {
            wave: Wave::Sine,
            freq: &freq,
            detune_cents: 0.0,
            gain: &gain,
            start: t0,
            stop: t0 + decay + 0.05,
        }
        .add_into(g.out);
    }
}

const FANFARE: [(f64, f64); 6] = [
    (392.0, 0.14),
    (392.0, 0.14),
    (392.0, 0.14),
    (523.3, 0.5),
    (659.3, 0.2),
    (784.0, 0.9),
];

fn ui(g: &mut Ctx, kind: UiSound) {
    match kind {
        UiSound::Coin => seq(g, &[1567.98, 2093.0], 0.07, 0.18, 0.25, Kind::Bell, 0.0),
        UiSound::Buy => {
            seq(
                g,
                &[784.0, 988.0, 1175.0, 1568.0],
                0.06,
                0.16,
                0.4,
                Kind::Bell,
                0.0,
            );
            sparkle(g, 0.8, 24, 3000.0, 6000.0, 0.03, 0.0);
        }
        UiSound::Equip => {
            sweep(
                g,
                &[(0.0, 600.0), (0.45, 1200.0), (0.9, 2400.0)],
                0.1,
                0.9,
                0.0,
                0.0,
            );
            sparkle(g, 0.9, 36, 2500.0, 7000.0, 0.035, 0.0);
        }
        UiSound::Whoosh => {
            noise_sweep(g, 0.45, 400.0, 3000.0, 0.35, 0.0, 1.2, FilterKind::Bandpass)
        }
        UiSound::Pop => {
            sweep(
                g,
                &[(0.0, 1200.0), (0.04, 700.0), (0.15, 320.0)],
                0.25,
                0.15,
                0.0,
                0.0,
            );
            noise_sweep(
                g,
                0.03,
                4000.0,
                6000.0,
                0.12,
                0.0,
                0.7,
                FilterKind::Highpass,
            );
        }
        UiSound::Boing => {
            let pts: Vec<(f64, f64)> = (0..=25)
                .map(|i| {
                    let t = i as f64 / 25.0 * 0.5;
                    let f = 220.0
                        + 180.0
                            * libm::exp(-t * 5.0)
                            * libm::sin(2.0 * core::f64::consts::PI * 14.0 * t)
                        + 120.0 * libm::exp(-t * 3.0);
                    (t, f)
                })
                .collect();
            sweep(g, &pts, 0.22, 0.45, 0.0, 0.4);
        }
        UiSound::CoinFly => {
            seq(
                g,
                &[1046.5, 1318.5, 1568.0, 2093.0, 2637.0],
                0.045,
                0.12,
                0.18,
                Kind::Bell,
                0.0,
            );
            sparkle(g, 0.5, 15, 3000.0, 7000.0, 0.03, 0.0);
        }
        UiSound::LevelUp => {
            let chord = [523.3, 659.3, 784.0, 1046.5];
            seq(g, &chord, 0.09, 0.14, 0.35, Kind::Triangle, 0.0);
            for f in chord {
                tone(g, f, 0.36, 0.06, 1.0, Kind::Triangle, 0.01);
            }
            sparkle(g, 1.5, 60, 2500.0, 8000.0, 0.03, 0.0);
        }
        UiSound::Fanfare => {
            // Detuned saws through one lowpass (2400 Hz, default Q), a sparkle on top.
            let mut bus = vec![0.0f64; g.out.len()];
            let mut t = 0.0;
            for (f, d) in FANFARE {
                for det in [-7.0, 0.0, 7.0] {
                    let gain = envelope(t, 0.035, 0.02, d * 1.1);
                    Osc {
                        wave: Wave::Sawtooth,
                        freq: &Param::constant(f),
                        detune_cents: det,
                        gain: &gain,
                        start: t,
                        stop: t + d * 1.2 + 0.05,
                    }
                    .add_into(&mut bus);
                }
                t += d;
            }
            let mut lp = dsp::Biquad::new(FilterKind::Lowpass, 2400.0, 1.0);
            for (o, x) in g.out.iter_mut().zip(bus) {
                *o += lp.process(x);
            }
            sparkle(g, 2.0, 40, 3000.0, 8000.0, 0.02, 0.0);
        }
        UiSound::Tick => {
            tone(g, 2400.0, 0.0, 0.08, 0.03, Kind::Sine, 0.005);
            noise_sweep(
                g,
                0.03,
                4000.0,
                5000.0,
                0.05,
                0.0,
                0.7,
                FilterKind::Highpass,
            );
        }
    }
}

/// (start of the bells, notes, step, bell decay, long tail?) for `revealSting`.
fn reveal_plan(tier: RevealTier) -> (f64, &'static [f64], f64, f64, bool) {
    let notes: &'static [f64] = match tier {
        RevealTier::Common => &[523.3, 659.3, 784.0],
        RevealTier::Rare => &[587.3, 740.0, 880.0, 1174.7],
        RevealTier::Epic => &[659.3, 830.6, 987.8, 1318.5, 1661.2],
        RevealTier::Legendary => &[523.3, 659.3, 784.0, 1046.5, 1318.5, 1568.0, 2093.0],
    };
    let long = matches!(tier, RevealTier::Epic | RevealTier::Legendary);
    let t0 = if tier == RevealTier::Legendary {
        0.5
    } else {
        0.0
    };
    let step = if tier == RevealTier::Legendary {
        0.07
    } else {
        0.06
    };
    (t0, notes, step, if long { 1.2 } else { 0.7 }, long)
}

fn reveal(g: &mut Ctx, tier: RevealTier) {
    let (t0, notes, step, decay, long) = reveal_plan(tier);
    if tier == RevealTier::Legendary {
        noise_sweep(g, 0.5, 200.0, 6000.0, 0.25, 0.0, 1.2, FilterKind::Bandpass);
    }
    seq(g, notes, step, 0.16, decay, Kind::Bell, t0);
    if long {
        sparkle(
            g,
            1.6,
            if tier == RevealTier::Epic { 90 } else { 180 },
            2500.0,
            8000.0,
            0.035,
            t0,
        );
        for &f in &notes[..3] {
            tone(g, f / 2.0, t0, 0.06, 1.6, Kind::Triangle, 0.05);
        }
    }
}

// ---- new ---------------------------------------------------------------------------------

const LAUNCH_LEN: f64 = 0.12;

/// RMS of a flick per unit of `tapVol * (0.4 + power * 0.6)`.
pub(crate) const LAUNCH_RMS: f64 = 0.1;

/// NEW: the flick. TS played a Kenney contact recording at `tapVol * (0.4 + power * 0.6)` and
/// had no synthesised fallback; this colours a short noise scuff with the surface's own
/// rolling filter, then normalises it so its RMS follows that loudness law (the filters pass
/// very different amounts of noise, so without this a lowpassed wood scuff would be ~16 dB
/// quieter than a highpassed grass one).
fn launch(g: &mut Ctx, power: f64, surface: Surface) {
    let tone = surface.roll_tone();
    let vol = surface.tap_vol() * (0.4 + power.clamp(0.0, 1.0) * 0.6);
    let mut scuff = vec![0.0f64; g.out.len()];
    let gain = Param::constant(0.0)
        .set(0.0, 0.0)
        .linear(0.003, 1.0)
        .exp(0.1, 0.0001);
    let freq = Param::constant(tone.freq)
        .set(0.0, tone.freq * 1.4)
        .exp(0.1, tone.freq * 0.8);
    Noise {
        filter: tone.filter,
        freq: &freq,
        q: tone.q.min(1.5),
        gain: &gain,
        start: 0.0,
        stop: LAUNCH_LEN,
    }
    .add_into(&mut scuff, g.rng);
    let energy: f64 = scuff.iter().map(|x| x * x).sum();
    let rms = libm::sqrt(energy / scuff.len().max(1) as f64);
    // A full-power wood flick lands near -26 dBFS RMS (peaks about -7), under a hard clack.
    let k = if rms > 0.0 {
        LAUNCH_RMS * vol / rms
    } else {
        0.0
    };
    for (o, s) in g.out.iter_mut().zip(scuff) {
        *o += s * k;
    }
}
