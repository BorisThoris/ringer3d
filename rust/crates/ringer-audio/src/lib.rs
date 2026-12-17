//! Ringer 3D sound, native: every sound the game makes, as the TS game made it
//! (src/render/audio.ts, src/render/uiSounds.ts), plus a small mixer model. Pure Rust, no
//! engine, no I/O; the Bevy playback glue lives in ringer-game.
//!
//! - [`sample_for`]: which Kenney recording (CC0, `assets/sfx/`) a contact or flick plays, at
//!   what gain and rate, chosen as audio.ts chooses; `None` means use the synth.
//! - [`render`] / [`render_seeded`]: one-shot [`Sfx`] events synthesised to 48 kHz mono
//!   `Vec<f32>` (chimes, UI, reveals, and the contact/flick fallbacks).
//! - [`RollingSynth`], [`PadSynth`], [`ChargeSynth`]: the endless rolling rumble, ambient pad
//!   and charge hum, as pull generators.
//! - [`Mixer`]: voices, voice limit, per-category [`Volumes`], clack throttle, distance gain,
//!   pan (synth only; recordings are played by the game).
//! - [`encode_wav_i16`]: bytes any engine can load.
//!
//! Not here: the dropped ACE-Step music files. The pad is the game's only music.

mod continuous;
mod dsp;
mod mixer;
mod samples;
mod sfx;
mod wav;

pub use continuous::{ChargeSynth, Mood, PadSynth, RollingSynth};
pub use dsp::{FilterKind, Rng, SAMPLE_RATE};
pub use mixer::{DEFAULT_MAX_VOICES, Mixer, VoiceId, Volumes, distance_gain, pan_gains};
pub use samples::{
    ClackGate, SAMPLE_DIR, SAMPLE_SETS, SamplePlay, SurfaceSounds, TAKES, all_sample_files,
    sample_for, take_file,
};
pub use sfx::{
    CLACK_GATE, Category, Chime, ContactKind, RevealTier, RollTone, Sfx, Surface, UiSound,
    clack_volume, hit_juice, render, render_seeded,
};
pub use wav::{encode_wav_i16, peak, rms};

#[cfg(test)]
mod tests;
