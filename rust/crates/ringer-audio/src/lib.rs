//! Ringer 3D sound, native: every sound the game makes, synthesised as 48 kHz PCM from the
//! TS game's Web Audio recipes (src/render/audio.ts, src/render/uiSounds.ts), plus a small
//! mixer model. Pure Rust, no engine, no I/O; the Bevy playback glue lives in ringer-game.
//!
//! - [`render`] / [`render_seeded`]: one-shot [`Sfx`] events to mono `Vec<f32>`.
//! - [`RollingSynth`], [`PadSynth`]: the endless rolling rumble and ambient pad, as pull
//!   generators.
//! - [`Mixer`]: voices, voice limit, per-category [`Volumes`], clack throttle, distance gain, pan.
//! - [`encode_wav_i16`]: bytes any engine can load.
//!
//! Not here: the Kenney Impact Sounds recordings (CC0) the TS game played first for contacts
//! and the flick, and the dropped ACE-Step music files. The synthesised fallbacks the TS game
//! kept for contacts are what [`Sfx::Clack`] renders.

mod continuous;
mod dsp;
mod mixer;
mod sfx;
mod wav;

pub use continuous::{Mood, PadSynth, RollingSynth};
pub use dsp::{FilterKind, Rng, SAMPLE_RATE};
pub use mixer::{DEFAULT_MAX_VOICES, Mixer, VoiceId, Volumes, distance_gain, pan_gains};
pub use sfx::{
    CLACK_GATE, Category, Chime, ContactKind, RevealTier, RollTone, Sfx, Surface, UiSound,
    clack_volume, hit_juice, render, render_seeded,
};
pub use wav::{encode_wav_i16, peak, rms};

#[cfg(test)]
mod tests;
