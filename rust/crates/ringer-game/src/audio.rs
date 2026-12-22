//! Sound in the game, from ringer-audio, as session.ts and audio.ts drive it:
//!
//! | match event                | sound                                                        |
//! |----------------------------|--------------------------------------------------------------|
//! | `Shot`                     | the flick: `Sfx::Launch` (the surface's tap recording)       |
//! | `Impact`                   | a clack through `ClackGate` (12 ms, volume gate): marble glass, kerb by surface, bumper punch; plus `hit_juice` (boing off a bumper > 120, pop on a marble hit > 700, pop at most every 220 ms) |
//! | `Break`                    | `clack(900, kerb)`                                           |
//! | `Capture`                  | `Chime::Capture`                                             |
//! | `TurnStart`                | `Chime::Turn`                                                |
//! | `GameOver`                 | `Chime::Win` (you won, or a draw) / `Chime::Lose`            |
//! | rolling marbles            | `RollingSynth` at the summed marble speed, the field's tone  |
//! | charging a shot            | `ChargeSynth` at the pull's power                            |
//! | always                     | `PadSynth` in the field's mood (the game's only music)       |
//! | any UI widget used         | `Chime::Tap`                                                 |
//!
//! [`cues_for`] is that table as a pure function (tested; also what `--audio-out` records).
//! Playback: a recording (`sample_for`) is the bundled Kenney ogg via bevy_audio at its gain
//! and rate; anything else is `ringer_audio::render` into a [`Pcm`] asset (chimes and UI sounds
//! are pre-rendered at start-up). The three endless synths are [`SynthStream`] sources that pull
//! from the ringer-audio generators. Volumes come from the settings (`sfx`, `music`).
//!
//! Automated runs (offscreen, autoplay, the screenshot tour) never add Bevy's AudioPlugin, so
//! nothing reaches an output device; `--audio-out FILE.wav` (native) mixes the same cues into a
//! file instead, for checking by ear or by numbers.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use bevy::{
    audio::{AddAudioSource, AudioPlayer, ChannelCount, Decodable, PlaybackSettings, SampleRate, Source, Volume},
    prelude::*,
};
use ringer_audio::{
    ChargeSynth, Chime, ClackGate, ContactKind, Mood, PadSynth, RollingSynth, SAMPLE_RATE, SamplePlay, Sfx, Surface, UiSound, Volumes, hit_juice, render_seeded, sample_for,
};
use ringer_core::{ImpactKind, MatchEvent, Phase, arenas::SurfaceKind, maps::ArenaId};

use crate::input::Gesture;
use crate::session::{HUMAN, Session, SessionSet};

/// One sound to make now.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub sfx: Sfx,
    /// The recording to play instead of the synth, if any.
    pub sample: Option<SamplePlay>,
}

/// State the table needs between frames: the clack gate, the pop throttle, a seed.
#[derive(Default, Clone, Debug)]
pub struct CueState {
    pub gate: ClackGate,
    pub last_pop: Option<f64>,
    pub seed: u32,
}

pub fn surface_of(k: SurfaceKind) -> Surface {
    match k {
        SurfaceKind::Wood => Surface::Wood,
        SurfaceKind::Concrete => Surface::Concrete,
        SurfaceKind::Grass => Surface::Grass,
        SurfaceKind::Sand => Surface::Sand,
        SurfaceKind::Ice => Surface::Ice,
        SurfaceKind::Gravel => Surface::Gravel,
        SurfaceKind::Turf => Surface::Turf,
    }
}

/// session.ts startPad moods.
pub fn mood_of(a: ArenaId) -> Mood {
    match a {
        ArenaId::Desk | ArenaId::Sand => Mood::Calm,
        ArenaId::Ice => Mood::Cold,
        _ => Mood::Bright,
    }
}

fn contact(k: ImpactKind) -> ContactKind {
    match k {
        ImpactKind::Marble => ContactKind::Marble,
        ImpactKind::Kerb => ContactKind::Kerb,
        ImpactKind::Bumper => ContactKind::Bumper,
    }
}

/// The sounds a frame's match events make (the table above). `now` in seconds.
pub fn cues_for(events: &[MatchEvent], surface: Surface, now: f64, st: &mut CueState) -> Vec<Cue> {
    let mut out = Vec::new();
    let push = |sfx: Sfx, st: &mut CueState, out: &mut Vec<Cue>| {
        st.seed = st.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        out.push(Cue { sample: sample_for(&sfx, surface, st.seed), sfx });
    };
    for e in events {
        match e {
            MatchEvent::Shot { shot, .. } => push(Sfx::Launch { power: shot.power, surface }, st, &mut out),
            MatchEvent::Impact { strength, kind, .. } => {
                let k = contact(*kind);
                if st.gate.allow(now, *strength) {
                    push(Sfx::Clack { strength: *strength, kind: k }, st, &mut out);
                }
                if let Some(j) = hit_juice(*strength, k) {
                    let is_pop = j == Sfx::Ui(UiSound::Pop);
                    if !is_pop || st.last_pop.is_none_or(|t| now - t > 0.22) {
                        if is_pop {
                            st.last_pop = Some(now);
                        }
                        push(j, st, &mut out);
                    }
                }
            }
            MatchEvent::Break { .. } => {
                if st.gate.allow(now, 900.0) {
                    push(Sfx::Clack { strength: 900.0, kind: ContactKind::Kerb }, st, &mut out);
                }
            }
            MatchEvent::Capture { .. } => push(Sfx::Chime(Chime::Capture), st, &mut out),
            MatchEvent::TurnStart { .. } => push(Sfx::Chime(Chime::Turn), st, &mut out),
            MatchEvent::GameOver { winners } => {
                let win = winners.contains(&HUMAN) || winners.len() != 1;
                push(Sfx::Chime(if win { Chime::Win } else { Chime::Lose }), st, &mut out);
            }
            _ => {}
        }
    }
    out
}

// ---- bevy_audio sources ------------------------------------------------------------------

/// Rendered mono PCM at ringer-audio's rate.
#[derive(Asset, TypePath, Clone, Debug)]
pub struct Pcm(pub Arc<[f32]>);

pub struct PcmIter {
    s: Arc<[f32]>,
    i: usize,
}

impl Iterator for PcmIter {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let v = self.s.get(self.i).copied();
        self.i += 1;
        v
    }
}

impl Source for PcmIter {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.s.len().saturating_sub(self.i))
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(1).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(SAMPLE_RATE as u32).unwrap()
    }
    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f64(self.s.len() as f64 / SAMPLE_RATE as f64))
    }
}

impl Decodable for Pcm {
    type Decoder = PcmIter;
    fn decoder(&self) -> PcmIter {
        PcmIter { s: self.0.clone(), i: 0 }
    }
}

/// One of the endless generators, shared with the audio thread.
pub enum Gen {
    Rolling(RollingSynth),
    Pad(PadSynth),
    Charge(ChargeSynth),
}

pub struct GenState {
    pub generator: Gen,
    pub volume: f32,
}

impl GenState {
    fn fill(&mut self, out: &mut [f32]) {
        match &mut self.generator {
            Gen::Rolling(g) => g.fill(out, self.volume),
            Gen::Pad(g) => g.fill(out, self.volume),
            Gen::Charge(g) => g.fill(out, self.volume),
        }
    }
}

#[derive(Asset, TypePath, Clone)]
pub struct SynthStream(pub Arc<Mutex<GenState>>);

pub struct StreamIter {
    st: Arc<Mutex<GenState>>,
    buf: Vec<f32>,
    pos: usize,
}

impl Iterator for StreamIter {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.pos >= self.buf.len() {
            self.buf.resize(256, 0.0);
            if let Ok(mut g) = self.st.lock() {
                g.fill(&mut self.buf);
            }
            self.pos = 0;
        }
        let v = self.buf[self.pos];
        self.pos += 1;
        Some(v)
    }
}

impl Source for StreamIter {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(1).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(SAMPLE_RATE as u32).unwrap()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Decodable for SynthStream {
    type Decoder = StreamIter;
    fn decoder(&self) -> StreamIter {
        StreamIter { st: self.0.clone(), buf: Vec::new(), pos: 0 }
    }
}

// ---- the plugin -----------------------------------------------------------------------------

/// `play`: an output device is in use (AudioPlugin added). `record`: mix into this WAV file.
pub struct GameAudioPlugin {
    pub play: bool,
    pub record: Option<String>,
}

#[derive(Resource)]
struct Bank {
    play: bool,
    oggs: HashMap<String, Handle<bevy::audio::AudioSource>>,
    synth: HashMap<String, Handle<Pcm>>,
    rolling: Arc<Mutex<GenState>>,
    pad: Arc<Mutex<GenState>>,
    charge: Arc<Mutex<GenState>>,
    pad_mood: Option<Mood>,
    cues: CueState,
}

/// A file recording of the cues (native, `--audio-out`).
#[derive(Resource)]
pub(crate) struct Recorder {
    path: String,
    mix: Vec<f32>,
    /// Samples the endless voices have filled (cues ring on past it).
    filled: usize,
    t0: Option<f64>,
    sample_dir: String,
    roll: RollingSynth,
    pad: Option<PadSynth>,
    count: usize,
}

impl Plugin for GameAudioPlugin {
    fn build(&self, app: &mut App) {
        let gen_ = |g: Gen| Arc::new(Mutex::new(GenState { generator: g, volume: 0.0 }));
        if self.play {
            app.add_audio_source::<Pcm>().add_audio_source::<SynthStream>();
        } else {
            // No output device: the sounds are still made (and recorded with --audio-out).
            app.init_asset::<Pcm>().init_asset::<SynthStream>();
        }
        app.insert_resource(Bank {
            play: self.play,
            oggs: HashMap::new(),
            synth: HashMap::new(),
            rolling: gen_(Gen::Rolling(RollingSynth::new(11))),
            pad: gen_(Gen::Pad(PadSynth::new(Mood::Calm, 12))),
            charge: gen_(Gen::Charge(ChargeSynth::new())),
            pad_mood: None,
            cues: CueState { seed: 7, ..default() },
        })
        .add_systems(Startup, prerender)
        .add_systems(Update, (match_sounds, continuous, ui_sounds.run_if(resource_exists::<Messages<crate::ui::UiEvent>>)).after(SessionSet));
        if let Some(path) = &self.record {
            let dir = app.world().get_resource::<crate::Config>().map(|c| format!("{}/sfx", c.asset_root)).unwrap_or_else(|| "assets/sfx".into());
            app.insert_resource(Recorder { path: path.clone(), mix: Vec::new(), filled: 0, t0: None, sample_dir: dir, roll: RollingSynth::new(11), pad: None, count: 0 }).add_systems(Last, write_recording);
        }
    }
}

fn synth_key(s: &Sfx) -> Option<String> {
    match s {
        Sfx::Chime(_) | Sfx::Ui(_) => Some(format!("{s:?}")),
        _ => None,
    }
}

/// Load the recordings and pre-render the chimes and UI sounds (the long ones) once.
fn prerender(mut bank: ResMut<Bank>, assets: Res<AssetServer>, mut pcm: ResMut<Assets<Pcm>>, mut streams: ResMut<Assets<SynthStream>>, mut commands: Commands) {
    let t = crate::now_ms();
    let mut n = 0;
    for c in [Chime::Capture, Chime::Turn, Chime::Win, Chime::Lose, Chime::Tap] {
        let s = Sfx::Chime(c);
        bank.synth.insert(synth_key(&s).unwrap(), pcm.add(Pcm(render_seeded(&s, s.default_seed()).into())));
        n += 1;
    }
    for u in [UiSound::Coin, UiSound::Buy, UiSound::Equip, UiSound::Whoosh, UiSound::Pop, UiSound::Boing, UiSound::CoinFly, UiSound::LevelUp, UiSound::Fanfare, UiSound::Tick] {
        let s = Sfx::Ui(u);
        bank.synth.insert(synth_key(&s).unwrap(), pcm.add(Pcm(render_seeded(&s, s.default_seed()).into())));
        n += 1;
    }
    info!("ringer: audio pre-rendered {n} sounds in {:.0} ms (output {})", crate::now_ms() - t, if bank.play { "on" } else { "off" });
    if !bank.play {
        return;
    }
    for f in ringer_audio::all_sample_files() {
        let h = assets.load(format!("sfx/{f}"));
        bank.oggs.insert(f, h);
    }
    for g in [bank.rolling.clone(), bank.pad.clone(), bank.charge.clone()] {
        commands.spawn((AudioPlayer(streams.add(SynthStream(g))), PlaybackSettings::LOOP));
    }
}

fn volumes(gs: &Option<Res<crate::persist::GameSettings>>) -> Volumes {
    gs.as_ref().map(|g| Volumes::from_settings(g.s.sfx, g.s.music)).unwrap_or_default()
}

/// Play one cue (or mix it into the recording).
fn play(commands: &mut Commands, bank: &mut Bank, pcm: &mut Assets<Pcm>, cue: &Cue, vol: &Volumes, rec: Option<&mut Recorder>, now: f64) {
    let cat_gain = vol.gain(cue.sfx.category());
    if let Some(r) = rec {
        record(r, cue, cat_gain, now);
    }
    if !bank.play || cat_gain <= 0.0 {
        return;
    }
    if let Some(sp) = &cue.sample {
        if let Some(h) = bank.oggs.get(&sp.file) {
            commands.spawn((AudioPlayer(h.clone()), PlaybackSettings::DESPAWN.with_volume(Volume::Linear(sp.gain as f32 * cat_gain)).with_speed(sp.rate as f32)));
            return;
        }
    }
    let h = match synth_key(&cue.sfx).and_then(|k| bank.synth.get(&k).cloned()) {
        Some(h) => h,
        None => {
            bank.cues.seed = bank.cues.seed.wrapping_add(0x9e37_79b9);
            pcm.add(Pcm(render_seeded(&cue.sfx, bank.cues.seed).into()))
        }
    };
    commands.spawn((AudioPlayer(h), PlaybackSettings::DESPAWN.with_volume(Volume::Linear(cat_gain))));
}

#[allow(clippy::too_many_arguments)]
fn match_sounds(
    mut commands: Commands,
    s: Res<Session>,
    time: Res<Time>,
    mut bank: ResMut<Bank>,
    mut pcm: ResMut<Assets<Pcm>>,
    gs: Option<Res<crate::persist::GameSettings>>,
    mut rec: Option<ResMut<Recorder>>,
) {
    if s.events.is_empty() {
        return;
    }
    let surface = surface_of(ringer_core::arenas::arena(s.setup.arena).surface_kind);
    let now = time.elapsed_secs_f64();
    let mut st = std::mem::take(&mut bank.cues);
    let cues = cues_for(&s.events, surface, now, &mut st);
    bank.cues = st;
    let vol = volumes(&gs);
    for c in &cues {
        play(&mut commands, &mut bank, &mut pcm, c, &vol, rec.as_deref_mut(), now);
    }
}

fn ui_sounds(
    mut commands: Commands,
    mut ev: MessageReader<crate::ui::UiEvent>,
    time: Res<Time>,
    mut bank: ResMut<Bank>,
    mut pcm: ResMut<Assets<Pcm>>,
    gs: Option<Res<crate::persist::GameSettings>>,
    mut rec: Option<ResMut<Recorder>>,
) {
    let n = ev.read().count();
    if n == 0 {
        return;
    }
    let vol = volumes(&gs);
    let cue = Cue { sfx: Sfx::Chime(Chime::Tap), sample: None };
    play(&mut commands, &mut bank, &mut pcm, &cue, &vol, rec.as_deref_mut(), time.elapsed_secs_f64());
}

/// Rolling rumble, charge hum and the pad follow the table.
#[allow(clippy::too_many_arguments)]
fn continuous(
    s: Res<Session>,
    g: Option<Res<Gesture>>,
    time: Res<Time>,
    mut bank: ResMut<Bank>,
    gs: Option<Res<crate::persist::GameSettings>>,
    mut last: Local<HashMap<u32, Vec3>>,
    mut rec: Option<ResMut<Recorder>>,
    race: Option<Res<crate::race_mode::RaceRun>>,
) {
    let vol = volumes(&gs);
    // A race has its own pad in its own key: the table's rests, or two chords sound at once.
    let pad_gain = if race.is_some() { 0.0 } else { vol.gain(ringer_audio::Category::Music) };
    let surface = surface_of(ringer_core::arenas::arena(s.setup.arena).surface_kind);
    let dt = time.delta_secs().max(1e-3);
    // Summed horizontal marble speed (session.ts updateRollSound), from the sim's poses.
    let mut speed = 0.0f64;
    if let (Some(sim), Phase::Rolling, false) = (&s.m.sim, s.m.phase, s.paused) {
        for b in &sim.bodies {
            let (t, _) = sim.pose_of(b.body);
            let p = Vec3::new(t.x, 0.0, t.z);
            if let Some(q) = last.insert(b.id, p) {
                speed += (p.distance(q) / dt) as f64;
            }
        }
    } else {
        last.clear();
    }
    let mood = mood_of(s.setup.arena);
    if let Ok(mut r) = bank.rolling.lock() {
        r.volume = vol.gain(ringer_audio::Category::Sfx);
        if let Gen::Rolling(rs) = &mut r.generator {
            if rs.surface() != surface {
                rs.set_surface(surface);
            }
            rs.set_speed(speed);
        }
    }
    let power = g.as_ref().and_then(|g| g.preview.map(|p| p.1)).filter(|_| !s.paused);
    if let Ok(mut c) = bank.charge.lock() {
        c.volume = vol.gain(ringer_audio::Category::Sfx);
        if let Gen::Charge(cs) = &mut c.generator {
            cs.set_power(power);
        }
    }
    if bank.pad_mood != Some(mood) {
        bank.pad_mood = Some(mood);
        if let Ok(mut p) = bank.pad.lock() {
            p.generator = Gen::Pad(PadSynth::new(mood, 12));
        }
    }
    if let Ok(mut p) = bank.pad.lock() {
        p.volume = pad_gain;
    }
    if let Some(r) = rec.as_deref_mut() {
        // The recording gets the rumble and the pad too, frame by frame.
        let now = time.elapsed_secs_f64();
        let t0 = rec_t0(r, now);
        let end = ((now - t0) * SAMPLE_RATE as f64) as usize;
        // From where these voices stopped, not the mix's end: a cue's tail already reaches past it.
        let start = r.filled.min(end);
        let n = end - start;
        r.filled = end.max(r.filled);
        if n > 0 {
            if r.roll.surface() != surface {
                r.roll.set_surface(surface);
            }
            r.roll.set_speed(speed);
            let mut buf = vec![0.0f32; n];
            r.roll.fill(&mut buf, vol.gain(ringer_audio::Category::Sfx));
            if r.pad.as_ref().is_none_or(|p| p.mood() != mood) {
                r.pad = Some(PadSynth::new(mood, 12));
            }
            let mut pb = vec![0.0f32; n];
            if let Some(p) = r.pad.as_mut() {
                p.fill(&mut pb, pad_gain);
            }
            r.add(start, &buf);
            r.add(start, &pb);
        }
    }
}

impl Recorder {
    /// Mix samples in at `at`, growing the recording as needed (never shrinking it).
    fn add(&mut self, at: usize, samples: &[f32]) {
        if self.mix.len() < at + samples.len() {
            self.mix.resize(at + samples.len(), 0.0);
        }
        for (m, v) in self.mix[at..].iter_mut().zip(samples) {
            *m += v;
        }
    }

    /// Race mode's one-shot sound (always synthesised there).
    pub(crate) fn race_cue(&mut self, samples: &[f32], gain: f32, now: f64) {
        let t0 = rec_t0(self, now);
        let scaled: Vec<f32> = samples.iter().map(|v| v * gain).collect();
        self.add(((now - t0) * SAMPLE_RATE as f64) as usize, &scaled);
        self.count += 1;
    }

    /// Race mode's endless voices from sample `*pos` up to `now`; moves `*pos` on.
    pub(crate) fn race_voices(&mut self, voices: &[&Mutex<GenState>], pos: &mut usize, now: f64) {
        let t0 = rec_t0(self, now);
        let end = ((now - t0) * SAMPLE_RATE as f64) as usize;
        if end <= *pos {
            return;
        }
        let mut buf = vec![0.0f32; end - *pos];
        for v in voices {
            if let Ok(mut g) = v.lock() {
                g.fill(&mut buf);
            }
        }
        self.add(*pos, &buf);
        *pos = end;
    }

    /// The sample `now` falls on.
    pub(crate) fn at(&mut self, now: f64) -> usize {
        let t0 = rec_t0(self, now);
        ((now - t0) * SAMPLE_RATE as f64) as usize
    }
}

/// The recording's start on the game clock (logged once: the trailer script lines takes up by it).
fn rec_t0(r: &mut Recorder, now: f64) -> f64 {
    *r.t0.get_or_insert_with(|| {
        info!("ringer: audio recording starts at game time {now:.4}");
        now
    })
}

/// Mix a cue into the recording at `now` (recordings decoded with bevy_audio's decoder).
fn record(r: &mut Recorder, cue: &Cue, gain: f32, now: f64) {
    let t0 = rec_t0(r, now);
    let at = ((now - t0) * SAMPLE_RATE as f64) as usize;
    let (samples, g): (Vec<f32>, f32) = match &cue.sample {
        Some(sp) => match decode(&format!("{}/{}", r.sample_dir, sp.file), sp.rate) {
            Some(v) => (v, sp.gain as f32),
            None => (ringer_audio::render(&cue.sfx), 1.0),
        },
        None => (ringer_audio::render(&cue.sfx), 1.0),
    };
    let scaled: Vec<f32> = samples.iter().map(|v| v * g * gain).collect();
    r.add(at, &scaled);
    r.count += 1;
}

/// An ogg as 48 kHz mono at playback `rate` (linear resampling).
#[cfg(not(target_arch = "wasm32"))]
fn decode(path: &str, rate: f64) -> Option<Vec<f32>> {
    let bytes = std::fs::read(path).ok()?;
    let src = bevy::audio::AudioSource { bytes: bytes.into() };
    let dec = src.decoder();
    let ch = dec.channels().get() as usize;
    let sr = dec.sample_rate().get() as f64;
    let raw: Vec<f32> = dec.collect();
    let mono: Vec<f32> = raw.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect();
    let step = sr * rate / SAMPLE_RATE as f64;
    let n = (mono.len() as f64 / step) as usize;
    Some((0..n).map(|i| {
        let x = i as f64 * step;
        let k = x as usize;
        let f = (x - k as f64) as f32;
        let a = mono[k];
        let b = *mono.get(k + 1).unwrap_or(&a);
        a + (b - a) * f
    }).collect())
}

#[cfg(target_arch = "wasm32")]
fn decode(_: &str, _: f64) -> Option<Vec<f32>> {
    None
}

fn write_recording(mut r: ResMut<Recorder>, mut exit: MessageReader<AppExit>, mut written: Local<f64>, time: Res<Time<Real>>) {
    let exiting = exit.read().count() > 0;
    let now = time.elapsed_secs_f64();
    // On exit, and every 10 s so a killed run still leaves a file.
    if !exiting && now - *written < 10.0 {
        return;
    }
    *written = now;
    let peak = r.mix.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let bytes = ringer_audio::encode_wav_i16(&r.mix.iter().map(|v| v.clamp(-1.0, 1.0)).collect::<Vec<_>>(), 1, SAMPLE_RATE as u32);
    if let Err(e) = std::fs::write(&r.path, bytes) {
        warn!("ringer: audio recording {}: {e}", r.path);
    } else if exiting {
        info!("ringer: audio recording {} ({:.1} s, {} cues, peak {:.2})", r.path, r.mix.len() as f64 / SAMPLE_RATE as f64, r.count, peak);
    }
    let _ = &mut r;
}

#[cfg(test)]
mod tests {
    use super::*;
    use ringer_core::{Shot, types::Vec3 as V};

    fn recorder() -> Recorder {
        Recorder { path: String::new(), mix: Vec::new(), filled: 0, t0: Some(0.0), sample_dir: String::new(), roll: RollingSynth::new(1), pad: None, count: 0 }
    }

    #[test]
    fn a_recorded_cue_does_not_silence_the_race_voices_under_it() {
        let mut r = recorder();
        let pad = Mutex::new(GenState { generator: Gen::Pad(PadSynth::new(Mood::Bright, 22)), volume: 1.0 });
        let mut pos = 0;
        // A silent one-second cue at 1 s, then the pad up to 2 s: the pad sounds all the way.
        r.race_voices(&[&pad], &mut pos, 1.0);
        r.race_cue(&vec![0.0; SAMPLE_RATE as usize], 1.0, 1.0);
        r.race_voices(&[&pad], &mut pos, 2.0);
        assert_eq!(pos, 2 * SAMPLE_RATE as usize);
        assert_eq!(r.mix.len(), pos);
        assert!(r.mix[pos - 4800..].iter().any(|v| v.abs() > 1e-4), "the pad plays under the cue");
        assert_eq!(r.count, 1);
    }

    #[test]
    fn match_events_make_the_documented_sounds() {
        let mut st = CueState::default();
        let pos = V { x: 0.0, y: 0.0, z: 0.0 };
        let ev = vec![
            MatchEvent::Shot { player: 0, shot: Shot { place_angle: 0.0, aim_angle: 0.0, power: 0.8, spin: 0.0 } },
            MatchEvent::Impact { strength: 900.0, pos, kind: ImpactKind::Marble },
            // 2 ms later: the clack gate holds it (the pop is throttled too).
            MatchEvent::Capture { player: 0, marble_id: 3, pos },
            MatchEvent::TurnStart { player: 1 },
            MatchEvent::GameOver { winners: vec![1] },
        ];
        let c = cues_for(&ev, Surface::Wood, 1.0, &mut st);
        let kinds: Vec<String> = c.iter().map(|c| format!("{:?}", c.sfx).split([' ', '(', '{']).next().unwrap().to_string()).collect();
        assert_eq!(kinds, ["Launch", "Clack", "Ui", "Chime", "Chime", "Chime"]);
        assert_eq!(c[0].sample.as_ref().unwrap().set, "impactWood_light");
        assert!(c[1].sample.as_ref().unwrap().set.starts_with("impactGlass_heavy"));
        assert_eq!(c[2].sfx, Sfx::Ui(UiSound::Pop));
        assert_eq!(c[5].sfx, Sfx::Chime(Chime::Lose));
        let again = cues_for(&[MatchEvent::Impact { strength: 900.0, pos, kind: ImpactKind::Marble }], Surface::Wood, 1.002, &mut st);
        assert!(again.is_empty(), "inside 12 ms the gate holds the clack and 220 ms the pop");
        let kerb = cues_for(&[MatchEvent::Impact { strength: 300.0, pos, kind: ImpactKind::Kerb }], Surface::Ice, 1.5, &mut st);
        assert_eq!(kerb[0].sample.as_ref().unwrap().set, "impactPlate_light");
    }
}
