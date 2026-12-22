//! Race sounds, from ringer-audio through the game's own bevy_audio sources ([`crate::audio::Pcm`]
//! for one-shots, [`crate::audio::SynthStream`] for the endless rumble and pad):
//!
//! | race moment                  | sound                                                     |
//! |------------------------------|-----------------------------------------------------------|
//! | countdown 3, 2, 1            | `UiSound::Tick`                                           |
//! | GO                           | `Chime::Turn`                                             |
//! | wall hit ([`RaceImpact`])    | `Sfx::Clack` (kerb) at the impulse                        |
//! | jump / boost strip           | `UiSound::Whoosh`                                         |
//! | landing                      | a soft kerb clack                                         |
//! | star                         | `UiSound::Coin`                                           |
//! | checkpoint                   | `Chime::Tap`                                              |
//! | shortcut taken               | `UiSound::LevelUp`                                        |
//! | respawn                      | `UiSound::Pop`                                            |
//! | finish                       | `UiSound::Fanfare` (a medal) or `Chime::Win`              |
//! | rolling                      | `RollingSynth` at the marble's speed, the section's surface |
//! | always                       | `PadSynth` (Bright; Night in the glow tunnel)             |
//!
//! [`race_cues`] is the table as a pure function (tested). Nothing plays unless Bevy's
//! AudioPlugin is in the app: race_mode::run never adds it in automated runs (autoplay,
//! offscreen), so those stay silent, but `--audio-out` still records them. Volumes follow the settings (`sfx`, `music`) when the
//! persist layer is present.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use bevy::{
    audio::{AddAudioSource, AudioPlayer, PlaybackSettings, Volume},
    prelude::*,
};
use ringer_audio::{Category, Chime, ContactKind, Mood, PadSynth, RollingSynth, Sfx, Surface, UiSound, Volumes, render_seeded};
use ringer_core::race::{Course, Event, PathId};

use super::core::{RaceImpact, RacePhase, RaceRun, RaceSet};
use super::view::RaceEntity;
use crate::audio::{Gen, GenState, Pcm, SynthStream};

/// The sounds for one frame's race events (pure). `impacts`: this frame's hard wall hits.
pub fn race_cues(events: &[Event], impacts: &[RaceImpact], medal: bool) -> Vec<Sfx> {
    let mut out = Vec::new();
    for e in events {
        let s = match e {
            Event::Jump | Event::Boost => Some(Sfx::Ui(UiSound::Whoosh)),
            Event::Land => Some(Sfx::Clack { strength: 60.0, kind: ContactKind::Kerb }),
            Event::Star(_) => Some(Sfx::Ui(UiSound::Coin)),
            Event::Checkpoint => Some(Sfx::Chime(Chime::Tap)),
            Event::Path(p) if *p != PathId::Main => Some(Sfx::Ui(UiSound::LevelUp)),
            Event::Respawn => Some(Sfx::Ui(UiSound::Pop)),
            Event::Finish => Some(if medal { Sfx::Ui(UiSound::Fanfare) } else { Sfx::Chime(Chime::Win) }),
            // Wall bumps sound through their impacts (only the hard ones).
            Event::Bump | Event::Path(_) => None,
        };
        out.extend(s);
    }
    for i in impacts {
        // The clack's strength scale is the ring's contact impulse: ~20 per stud/s of impact.
        out.push(Sfx::Clack { strength: (i.impulse * 20.0) as f64, kind: ContactKind::Kerb });
    }
    out
}

/// The countdown beep for the countdown going from `before` to `now` seconds left (pure):
/// a tick as it passes 3, 2 and 1, the GO chime at 0.
pub fn countdown_cue(before: f64, now: f64) -> Option<Sfx> {
    if before > 0.0 && now <= 0.0 {
        return Some(Sfx::Chime(Chime::Turn));
    }
    let (b, n) = (before.ceil(), now.ceil());
    (n < b && (1.0..=3.0).contains(&n)).then_some(Sfx::Ui(UiSound::Tick))
}

/// The rolling tone for a section of the course.
pub fn surface_for(section: &str) -> Surface {
    let s = section.to_ascii_lowercase();
    if s.contains("snow") || s.contains("summit") || s.contains("ice") || s.contains("glacier") {
        Surface::Ice
    } else if s.contains("bridge") {
        Surface::Wood
    } else if s.contains("canyon") {
        Surface::Gravel
    } else if s.contains("valley") || s.contains("river") {
        Surface::Turf
    } else {
        Surface::Concrete
    }
}

#[derive(Resource)]
struct RaceAudio {
    play: bool,
    rolling: Arc<Mutex<GenState>>,
    pad: Arc<Mutex<GenState>>,
    pad_mood: Mood,
    cache: HashMap<String, Handle<Pcm>>,
    seed: u32,
    generation: u32,
    countdown: f64,
    /// Samples of the `--audio-out` recording these voices have filled.
    recorded: usize,
}

/// Race audio. Add after the game's `GameAudioPlugin` if both are in one app (that one
/// registers the audio sources; this one only does when it is alone).
pub struct RaceAudioPlugin;

impl Plugin for RaceAudioPlugin {
    fn build(&self, app: &mut App) {
        let play = app.is_plugin_added::<bevy::audio::AudioPlugin>();
        if !app.is_plugin_added::<crate::audio::GameAudioPlugin>() {
            if play {
                app.add_audio_source::<Pcm>().add_audio_source::<SynthStream>();
            } else {
                // No output device: the asset types still exist (nothing is spawned).
                app.init_asset::<Pcm>().init_asset::<SynthStream>();
            }
        }
        let g = |g: Gen| Arc::new(Mutex::new(GenState { generator: g, volume: 0.0 }));
        app.insert_resource(RaceAudio {
            play,
            rolling: g(Gen::Rolling(RollingSynth::new(21))),
            pad: g(Gen::Pad(PadSynth::new(Mood::Bright, 22))),
            pad_mood: Mood::Bright,
            cache: HashMap::new(),
            seed: 31,
            generation: 0,
            countdown: 0.0,
            recorded: 0,
        })
        .add_systems(Update, race_sounds.in_set(RaceSet::View));
    }
}

fn volumes(gs: &Option<Res<crate::persist::GameSettings>>) -> Volumes {
    gs.as_ref().map(|g| Volumes::from_settings(g.s.sfx, g.s.music)).unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn race_sounds(
    mut commands: Commands,
    run: Option<Res<RaceRun>>,
    mut impacts: MessageReader<RaceImpact>,
    mut audio: ResMut<RaceAudio>,
    mut pcm: ResMut<Assets<Pcm>>,
    mut streams: ResMut<Assets<SynthStream>>,
    gs: Option<Res<crate::persist::GameSettings>>,
    time: Res<Time>,
    mut rec: Option<ResMut<crate::audio::Recorder>>,
) {
    let hits: Vec<RaceImpact> = impacts.read().copied().collect();
    let Some(run) = run else { return };
    if !audio.play && rec.is_none() {
        return;
    }
    let now = time.elapsed_secs_f64();
    let vol = volumes(&gs);
    // A new run: the endless voices start with it (and go with its RaceEntity tag).
    if audio.generation != run.generation {
        audio.generation = run.generation;
        // Just above the start, so the first frame of the countdown beeps "3".
        audio.countdown = run.countdown_left + 1e-6;
        if let Some(r) = rec.as_deref_mut() {
            audio.recorded = r.at(now);
        }
        for g in [audio.rolling.clone(), audio.pad.clone()].into_iter().filter(|_| audio.play) {
            commands.spawn((AudioPlayer(streams.add(SynthStream(g))), PlaybackSettings::LOOP, RaceEntity));
        }
    }
    let mut cues = Vec::new();
    if run.phase != RacePhase::Finished {
        cues.extend(countdown_cue(audio.countdown, if run.phase == RacePhase::Countdown { run.countdown_left } else { 0.0 }));
    }
    audio.countdown = if run.phase == RacePhase::Countdown { run.countdown_left } else { 0.0 };
    let medal = run.result.as_ref().is_some_and(|r| r.medal.is_some());
    cues.extend(race_cues(&run.events, &hits, medal));
    for sfx in cues {
        let gain = vol.gain(sfx.category());
        if gain <= 0.0 {
            continue;
        }
        if let Some(r) = rec.as_deref_mut() {
            r.race_cue(&render_seeded(&sfx, sfx.default_seed()), gain, now);
        }
        if !audio.play {
            continue;
        }
        // Chimes and UI sounds are the same every time: render once. Clacks vary.
        let h = match &sfx {
            Sfx::Chime(_) | Sfx::Ui(_) => {
                let k = format!("{sfx:?}");
                match audio.cache.get(&k) {
                    Some(h) => h.clone(),
                    None => {
                        let h = pcm.add(Pcm(render_seeded(&sfx, sfx.default_seed()).into()));
                        audio.cache.insert(k, h.clone());
                        h
                    }
                }
            }
            _ => {
                audio.seed = audio.seed.wrapping_add(0x9e37_79b9);
                pcm.add(Pcm(render_seeded(&sfx, audio.seed).into()))
            }
        };
        commands.spawn((AudioPlayer(h), PlaybackSettings::DESPAWN.with_volume(Volume::Linear(gain))));
    }
    // The rumble follows the marble on the ground; the pad darkens in the tunnel.
    let course = Course::get();
    let f = course.path(run.st.path).frame(run.st.s);
    let rolling = run.phase == RacePhase::Racing && !run.st.air && !run.paused;
    if let Ok(mut r) = audio.rolling.lock() {
        r.volume = vol.gain(Category::Sfx);
        if let Gen::Rolling(rs) = &mut r.generator {
            let s = surface_for(f.section);
            if rs.surface() != s {
                rs.set_surface(s);
            }
            rs.set_speed(if rolling { run.st.speed() } else { 0.0 });
        }
    }
    let mood = if f.roof { Mood::Night } else { Mood::Bright };
    if audio.pad_mood != mood {
        audio.pad_mood = mood;
        if let Ok(mut p) = audio.pad.lock() {
            p.generator = Gen::Pad(PadSynth::new(mood, 22));
        }
    }
    if let Ok(mut p) = audio.pad.lock() {
        p.volume = vol.gain(Category::Music);
    }
    if let Some(r) = rec.as_deref_mut() {
        let a = &mut *audio;
        r.race_voices(&[&a.rolling, &a.pad], &mut a.recorded, now);
    }
}
