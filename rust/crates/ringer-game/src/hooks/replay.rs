//! The replay check and the instant replay (Roblox `Replay.luau` + the Stats overlay's
//! fingerprint line).
//!
//! - Every shot the match takes is captured the frame it starts (`shot_check::ShotRecord`) and
//!   played again on a separate `ShotSim`, a slice per frame; when the match has resolved its own
//!   copy, the two resting tables' fingerprints are compared ([`ReplayCheck`]). Always on (the
//!   autoplay and headless runs too); it never touches `Session.m`.
//! - V on the keyboard or X (west) on a pad, while it's your turn to aim or the match is over,
//!   plays the last shot again with stand-in marbles (the real ones are hidden meanwhile), then
//!   shows whether this replay landed bit-for-bit where the match did. A Steam Timeline marker
//!   flags it.

use bevy::{
    input::gamepad::{Gamepad, GamepadButton},
    prelude::*,
};
use ringer_core::Phase;
use ringer_core::forge::mib_looks;
use ringer_core::layout_hash;
use ringer_core::shot_check::{Check, ShotRecord, Verifier, short_hash};
use ringer_core::{SHOOTER_ID, ShotSim};
use ringer_steam::Marker;

use crate::marble::{Decal, Look, MarbleBody, MarbleKit, MarbleMaterial, spawn_marble};
use crate::platform::PlatformRes;
use crate::session::{HUMAN, Session, SessionSet};
use crate::view::{SceneAssets, ViewOptions};

/// Physics steps the background check runs per frame (a whole shot is a few hundred).
pub const CHECK_STEPS_PER_FRAME: u32 = 64;

/// The replay check's state and tally (the stats overlay shows it).
#[derive(Resource, Default)]
pub struct ReplayCheck {
    generation: Option<u32>,
    /// shot_log length already captured.
    captured: usize,
    running: Option<Verifier>,
    /// A replay that has come to rest, waiting for the match to resolve its copy.
    waiting: Vec<(ShotRecord, String, u32)>,
    pub last: Option<Check>,
    pub checks: u32,
    pub matches: u32,
    /// The last shot, for the instant replay.
    pub record: Option<ShotRecord>,
}

impl ReplayCheck {
    /// "Replay matches: bit-for-bit (3/3)" or the drift line.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        match &self.last {
            Some(c) => {
                out.push(format!("Last shot #{}: {} steps, fingerprint {}", c.n + 1, c.steps, short_hash(&c.hash)));
                out.push(if c.ok { "Replay matches the match: bit-for-bit".into() } else { format!("Replay DRIFTED: {} vs {}", short_hash(&c.hash), short_hash(&c.expected)) });
            }
            None => out.push("Replay check: play a shot".into()),
        }
        out.push(format!("Shots verified this session: {}/{}", self.matches, self.checks));
        out
    }
}

/// An instant replay on screen.
#[derive(Resource)]
pub struct InstantReplay {
    pub sim: ShotSim,
    record: ShotRecord,
    ghosts: Vec<(u32, Entity)>,
    hidden: Vec<(Entity, Visibility)>,
    acc: f32,
    phase_at_start: (Phase, u32),
    pub done_at: Option<f32>,
    pub ok: Option<bool>,
}

#[derive(Component)]
struct Ghost;

#[derive(Component)]
struct ReplayLabel;

/// Ask for the instant replay (a key, a pad button, or a screen's button).
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct WatchReplay;

pub struct ReplayPlugin {
    pub shell: bool,
}

impl Plugin for ReplayPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ReplayCheck>().add_message::<WatchReplay>().add_systems(Update, verify.after(SessionSet));
        if self.shell {
            app.add_systems(Update, (replay_keys, start_replay, step_replay, label).chain().after(SessionSet).run_if(in_state(crate::screens::Screen::Match)))
                .add_systems(PostUpdate, hide_real.before(bevy::transform::TransformSystems::Propagate))
                .add_systems(OnExit(crate::screens::Screen::Match), stop_replay);
        }
    }
}

fn verify(s: Option<Res<Session>>, mut rc: ResMut<ReplayCheck>) {
    let Some(s) = s else { return };
    if rc.generation != Some(s.generation) {
        let (checks, matches, last) = (rc.checks, rc.matches, rc.last.clone());
        *rc = ReplayCheck { generation: Some(s.generation), checks, matches, last, ..default() };
    }
    if s.m.shot_log.len() > rc.captured {
        rc.captured = s.m.shot_log.len();
        if let Some(rec) = ShotRecord::capture(&s.m) {
            rc.record = Some(rec.clone());
            // A shot still being checked when the next starts is checked to the end first.
            if let Some(mut v) = rc.running.take() {
                while v.advance(500).is_none() {}
                let h = v.advance(0).unwrap_or_default();
                let steps = v.sim.steps;
                rc.waiting.push((v.record, h, steps));
            }
            rc.running = Some(Verifier::new(rec));
        }
    }
    if let Some(v) = rc.running.as_mut() {
        if let Some(h) = v.advance(CHECK_STEPS_PER_FRAME) {
            let steps = v.sim.steps;
            let v = rc.running.take().unwrap();
            rc.waiting.push((v.record, h, steps));
        }
    }
    let mut still = Vec::new();
    for (rec, h, steps) in std::mem::take(&mut rc.waiting) {
        match rec.recorded_after(&s.m) {
            Some(expected) => {
                let c = Check { n: rec.n, steps, ok: h == expected, hash: h, expected };
                if !c.ok {
                    warn!("ringer: replay check DRIFTED on shot {}: {} vs {}", c.n + 1, c.hash, c.expected);
                }
                rc.checks += 1;
                rc.matches += c.ok as u32;
                rc.last = Some(c);
            }
            None if s.m.shot_log.get(rec.n).is_some_and(|l| l.after.is_none()) => still.push((rec, h, steps)),
            None => {} // the match was replaced or restored: nothing to compare with
        }
    }
    rc.waiting = still;
}

fn replay_keys(keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, mut out: MessageWriter<WatchReplay>, focus: Res<crate::ui::UiFocus>) {
    if focus.editing {
        return;
    }
    let pad = pads.iter().any(|p| p.just_pressed(GamepadButton::West));
    if keys.just_pressed(KeyCode::KeyV) || pad {
        out.write(WatchReplay);
    }
}

/// When the instant replay may run: your turn to aim, or the match over (never mid-shot, never
/// while the bot is about to shoot).
pub fn can_replay(s: &Session, rc: &ReplayCheck) -> bool {
    rc.record.is_some() && (s.m.phase == Phase::GameOver || (s.human_to_aim() && s.m.current == HUMAN))
}

#[allow(clippy::too_many_arguments)]
fn start_replay(
    mut commands: Commands,
    mut ask: MessageReader<WatchReplay>,
    s: Res<Session>,
    rc: Res<ReplayCheck>,
    on: Option<Res<InstantReplay>>,
    assets: Option<Res<SceneAssets>>,
    kit: Option<Res<MarbleKit>>,
    opts: Option<Res<ViewOptions>>,
    mut marble_mats: ResMut<Assets<MarbleMaterial>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    platform: Res<PlatformRes>,
) {
    if ask.read().count() == 0 || on.is_some() || !can_replay(&s, &rc) {
        return;
    }
    let (Some(rec), Some(assets), Some(kit)) = (rc.record.clone(), assets, kit) else { return };
    let ink = opts.map(|o| o.ink).unwrap_or(true);
    let sim = rec.sim();
    let mibs = mib_looks();
    let shooter_look = Look::for_id(s.m.config.players.get(rec.player).map(|p| p.marble.as_str()).unwrap_or("ember"));
    let mut ghosts = Vec::new();
    for b in &sim.bodies {
        let (look, seed) = if b.id == SHOOTER_ID { (shooter_look.clone(), 0.5 + rec.player as f64) } else { (Look::of(&mibs[(b.id as usize * 5) % mibs.len()]), 1.0 + b.id as f64) };
        let (t, _) = sim.pose_of(b.body);
        let e = spawn_marble(&mut commands, &kit, &mut marble_mats, &mut std_mats, &look, Vec2::new(t.x, t.z), b.radius as f32, seed, &assets.lit, assets.sky.clone(), assets.ground.clone(), ink);
        commands.entity(e).insert(Ghost);
        ghosts.push((b.id, e));
    }
    platform.get().timeline_marker(&Marker { icon: super::news::icons::REPLAY, title: "Instant replay".into(), description: format!("Shot {}", rec.n + 1), priority: 300, featured: false });
    info!("ringer: instant replay of shot {}", rec.n + 1);
    commands.insert_resource(InstantReplay { sim, record: rec, ghosts, hidden: Vec::new(), acc: 0.0, phase_at_start: (s.m.phase, s.m.shots_taken), done_at: None, ok: None });
}

#[allow(clippy::too_many_arguments)]
fn step_replay(
    mut commands: Commands,
    time: Res<Time>,
    s: Res<Session>,
    r: Option<ResMut<InstantReplay>>,
    mut tfs: Query<&mut Transform, With<Ghost>>,
    mut rc: ResMut<ReplayCheck>,
    mut focus: ResMut<crate::ui::UiFocus>,
    mut toasts: Option<ResMut<super::toast::Toasts>>,
) {
    let Some(mut r) = r else { return };
    // Someone shot (or the match changed) underneath: stop at once.
    if (s.m.phase, s.m.shots_taken) != r.phase_at_start {
        commands.run_system_cached(stop_replay);
        return;
    }
    focus.block_game = true;
    if r.done_at.is_none() {
        r.acc += time.delta_secs().min(0.1) * 120.0;
        let n = r.acc.floor() as u32;
        r.acc -= n as f32;
        for _ in 0..n.min(16) {
            if r.sim.done {
                break;
            }
            r.sim.step();
        }
        for (id, e) in r.ghosts.clone() {
            let Some(b) = r.sim.bodies.iter().find(|b| b.id == id) else { continue };
            let (t, q) = r.sim.pose_of(b.body);
            if let Ok(mut tf) = tfs.get_mut(e) {
                tf.translation = Vec3::new(t.x, t.y, t.z);
                tf.rotation = Quat::from_xyzw(q.x, q.y, q.z, q.w);
            }
        }
        if r.sim.done {
            let h = layout_hash(&r.sim.result_layout());
            let ok = r.record.recorded_after(&s.m).map(|e| e == h);
            r.ok = ok;
            r.done_at = Some(time.elapsed_secs());
            if let Some(ok) = ok {
                rc.checks += 1;
                rc.matches += ok as u32;
                rc.last = Some(Check { n: r.record.n, steps: r.sim.steps, ok, hash: h.clone(), expected: r.record.recorded_after(&s.m).unwrap_or_default() });
                if let Some(t) = toasts.as_mut() {
                    t.push(if ok { "Replay matches the shot: bit-for-bit" } else { "Replay drifted from the shot!" }, if ok { 0x3ddc84 } else { 0xe0453a });
                }
            }
        }
    } else if time.elapsed_secs() - r.done_at.unwrap_or(0.0) > 1.2 {
        commands.run_system_cached(stop_replay);
    }
}

/// Hide the real marbles while the stand-ins play (after the view has placed them this frame).
fn hide_real(r: Option<ResMut<InstantReplay>>, mut q: Query<(Entity, &mut Visibility), (With<MarbleBody>, Without<Ghost>)>) {
    let Some(mut r) = r else { return };
    for (e, mut v) in &mut q {
        if !r.hidden.iter().any(|(h, _)| *h == e) {
            r.hidden.push((e, *v));
        }
        if *v != Visibility::Hidden {
            *v = Visibility::Hidden;
        }
    }
}

fn stop_replay(mut commands: Commands, r: Option<Res<InstantReplay>>, mut vis: Query<&mut Visibility, Without<Ghost>>, decals: Query<(Entity, &Decal)>, labels: Query<Entity, With<ReplayLabel>>) {
    for e in &labels {
        commands.entity(e).despawn();
    }
    let Some(r) = r else { return };
    for (e, v) in &r.hidden {
        if let Ok(mut cur) = vis.get_mut(*e) {
            *cur = *v;
        }
    }
    for (_, g) in &r.ghosts {
        commands.entity(*g).despawn();
    }
    for (e, d) in &decals {
        if r.ghosts.iter().any(|(_, g)| *g == d.of) {
            commands.entity(e).despawn();
        }
    }
    commands.remove_resource::<InstantReplay>();
}

/// "REPLAY" in the corner while it runs; the hint while one is available.
fn label(mut commands: Commands, theme: Option<Res<crate::ui::UiTheme>>, r: Option<Res<InstantReplay>>, s: Res<Session>, rc: Res<ReplayCheck>, labels: Query<(Entity, &Children), With<ReplayLabel>>, mut texts: Query<&mut Text>) {
    let Some(theme) = theme else { return };
    let want = match &r {
        Some(r) => match r.ok {
            Some(true) => "REPLAY · matches bit-for-bit".to_string(),
            Some(false) => "REPLAY · drifted".to_string(),
            None => "REPLAY".to_string(),
        },
        None if can_replay(&s, &rc) => "V / X: watch that shot again".to_string(),
        None => String::new(),
    };
    match labels.iter().next() {
        Some((e, kids)) => {
            if want.is_empty() {
                commands.entity(e).despawn();
            } else {
                for k in kids.iter() {
                    if let Ok(mut t) = texts.get_mut(k) {
                        if t.0 != want {
                            t.0 = want.clone();
                        }
                    }
                }
            }
        }
        None if !want.is_empty() => {
            let root = commands.spawn((super::abs(None, None, Some(24.0), Some(92.0)), GlobalZIndex(12), ReplayLabel, DespawnOnExit(crate::screens::Screen::Match))).id();
            let t = commands.spawn(super::title_text(&theme, want, if r.is_some() { 34.0 } else { 20.0 })).id();
            commands.entity(root).add_child(t);
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_before_and_after_a_check() {
        let mut rc = ReplayCheck::default();
        assert_eq!(rc.lines()[0], "Replay check: play a shot");
        rc.last = Some(Check { n: 0, steps: 321, hash: "abcdef0123456".into(), expected: "abcdef0123456".into(), ok: true });
        rc.checks = 1;
        rc.matches = 1;
        let l = rc.lines();
        assert!(l[0].contains("321 steps") && l[0].contains("abcdef01") && l[1].contains("bit-for-bit") && l[2].ends_with("1/1"));
    }
}
