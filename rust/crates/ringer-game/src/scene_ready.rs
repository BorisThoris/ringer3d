//! The match waits for its table. Render pipelines compile in the background: after a field is
//! built, a GPU (or the software rasteriser) can take from a fraction of a second to several
//! seconds before its meshes draw, and until then a frame shows the HUD over an empty clear
//! colour. [`SceneReady`] says when the field for the session's arena is built and no pipeline
//! has been compiling for a few frames; until then
//!
//! - a loading cover hides the empty frames: from boot until the first table is drawn, and again
//!   whenever a later field keeps compiling for more than [`COVER_DELAY_S`] (a new arena's
//!   pipelines; a quick one never flashes it),
//! - the session is held paused (the shell folds this into its own pause), so no turn runs and
//!   no shot is taken against a table nobody can see, and the autoplays wait too.
//!
//! Holding only delays: the match is a pure function of its shots, it never reads the clock.
//! A slow first compile is waited out as long as pipelines keep finishing (DX12 with FXC: about
//! two minutes for the first batch, compiled in parallel, so over a minute can pass with none
//! finishing; with DXC next to the exe, ~10 s); a pipeline that never finishes (a driver that
//! rejects one) can't hold the game forever: the gate opens after [`MAX_WAIT_S`] with no
//! progress and says so in the log.

use bevy::{
    prelude::*,
    render::{ExtractSchedule, MainWorld, RenderApp, render_resource::PipelineCache},
};
use ringer_core::Phase;

use crate::session::Session;
use crate::view::SceneAssets;

/// Frames with nothing compiling before the table counts as drawn.
pub const CALM_FRAMES: u32 = 3;
/// The gate opens after this long (real seconds) without a pipeline finishing, whatever the
/// pipelines say.
pub const MAX_WAIT_S: f64 = 150.0;
/// A later field shows the loading cover once it has been compiling this long.
pub const COVER_DELAY_S: f64 = 0.4;

#[derive(Resource, Debug, Default)]
pub struct SceneReady {
    /// Pipelines still compiling (the render world's count, a frame behind).
    pub waiting: usize,
    /// The table can be seen: the session's field is built and the pipelines are idle.
    pub ready: bool,
    /// Ready at least once (the loading cover is gone for good).
    pub ever: bool,
    /// Which field build (`SceneAssets::ver`) the gate is about, and when it was first seen.
    ver: Option<u32>,
    since: f64,
    /// When `waiting` last went down (or the field was first seen): the stall clock.
    progress_at: f64,
    last_waiting: usize,
    calm: u32,
    /// Pipelines that were waiting at the build (for the log).
    peak: usize,
    /// We paused the session (released when ready).
    held: bool,
}

impl SceneReady {
    /// Shorthand for systems that take it as an `Option<Res<_>>` (absent = always ready).
    pub fn is_ready(r: Option<&SceneReady>) -> bool {
        r.is_none_or(|r| r.ready)
    }

    /// The loading cover is up: until the first table is drawn, and while a later field has been
    /// compiling for more than [`COVER_DELAY_S`].
    pub fn covered(&self, now: f64) -> bool {
        !self.ever || (!self.ready && self.ver.is_some() && now - self.since > COVER_DELAY_S)
    }
}

#[derive(Component)]
struct LoadingCover;

#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SceneReadySet;

pub struct SceneReadyPlugin {
    /// Hold the session here (false when the shell's own pause folds the gate in).
    pub hold_session: bool,
}

impl Plugin for SceneReadyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SceneReady>()
            .add_systems(Startup, spawn_cover)
            .add_systems(Update, (track, cover).chain().in_set(SceneReadySet).after(crate::arena_look::FieldSet));
        if self.hold_session {
            app.add_systems(Update, hold.in_set(SceneReadySet).after(track));
        }
        if let Some(r) = app.get_sub_app_mut(RenderApp) {
            r.add_systems(ExtractSchedule, count_waiting);
        }
    }
}

/// Render world -> main world: how many pipelines are still compiling.
fn count_waiting(mut main: ResMut<MainWorld>, cache: Option<Res<PipelineCache>>) {
    let Some(cache) = cache else { return };
    let n = cache.waiting_pipelines().count();
    if let Some(mut r) = main.get_resource_mut::<SceneReady>() {
        if r.waiting != n {
            r.waiting = n;
        }
    }
}

/// The gate itself: one step per frame. `field` = the build id of the field showing the
/// session's arena (None while it is still being built), `now` in seconds.
pub fn step(r: &mut SceneReady, field: Option<u32>, now: f64) -> bool {
    let Some(ver) = field else {
        r.ready = false;
        r.ver = None;
        r.calm = 0;
        return false;
    };
    if r.ver != Some(ver) {
        // A new field: wait for it (from scratch).
        r.ver = Some(ver);
        r.since = now;
        r.progress_at = now;
        r.last_waiting = r.waiting;
        r.calm = 0;
        r.peak = 0;
        r.ready = false;
    }
    if r.ready {
        // Latched for this field: a pipeline compiling mid-match (a first splinter) never pauses it.
        return false;
    }
    r.peak = r.peak.max(r.waiting);
    r.calm = if r.waiting == 0 { r.calm + 1 } else { 0 };
    // Progress: a pipeline finished. (More queued is not progress: a stuck one keeps the count.)
    if r.waiting < r.last_waiting {
        r.progress_at = now;
    }
    r.last_waiting = r.waiting;
    let timed_out = now - r.progress_at > MAX_WAIT_S;
    if r.calm >= CALM_FRAMES || timed_out {
        r.ready = true;
        r.ever = true;
        if timed_out && r.calm < CALM_FRAMES {
            warn!("ringer: table shown after {:.1} s with {} pipelines still compiling (none finished for {MAX_WAIT_S} s)", now - r.since, r.waiting);
        } else {
            info!("ringer: table ready {:.2} s after the field build ({} pipelines were compiling)", now - r.since, r.peak);
        }
        return true;
    }
    false
}

fn track(mut r: ResMut<SceneReady>, s: Option<Res<Session>>, scene: Option<Res<SceneAssets>>, time: Res<Time<Real>>) {
    let field = match (&s, &scene) {
        (Some(s), Some(a)) if a.arena == s.setup.arena => Some(a.ver),
        (None, Some(a)) => Some(a.ver),
        _ => None,
    };
    step(&mut r, field, time.elapsed_secs_f64());
}

/// Hold the session paused until the table can be seen (not at game over: nothing runs then).
fn hold(mut r: ResMut<SceneReady>, s: Option<ResMut<Session>>) {
    let Some(mut s) = s else { return };
    if !r.ready && s.m.phase != Phase::GameOver {
        if !s.paused {
            s.paused = true;
            r.held = true;
        }
    } else if r.held {
        r.held = false;
        s.paused = false;
    }
}

fn spawn_cover(mut commands: Commands, skin: Option<Res<crate::skin::Skin>>) {
    let mut font = TextFont { font_size: FontSize::Px(34.0), ..default() };
    if let Some(k) = &skin {
        font.font = FontSource::Handle(k.fonts.title.clone());
        font.weight = FontWeight(800);
    }
    commands
        .spawn((
            LoadingCover,
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
            BackgroundColor(Color::srgb_u8(0x14, 0x10, 0x22)),
            GlobalZIndex(1000),
        ))
        .with_child((Text::new("Setting up the table..."), font, TextColor(Color::srgb_u8(0xff, 0xf4, 0xdf))));
}

fn cover(r: Res<SceneReady>, time: Res<Time<Real>>, mut q: Query<&mut Visibility, With<LoadingCover>>) {
    let want = if r.covered(time.elapsed_secs_f64()) { Visibility::Inherited } else { Visibility::Hidden };
    for mut v in &mut q {
        if *v != want {
            *v = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_waits_for_the_field_and_quiet_pipelines() {
        let mut r = SceneReady::default();
        // No field yet.
        assert!(!step(&mut r, None, 0.0));
        assert!(!r.ready);
        // Field 1 built, pipelines compiling for a while.
        r.waiting = 12;
        for i in 0..50 {
            step(&mut r, Some(1), 0.1 * i as f64);
            assert!(!r.ready, "ready while 12 pipelines compile");
        }
        // Quiet for CALM_FRAMES frames: ready, and the cover may go.
        r.waiting = 0;
        for i in 0..CALM_FRAMES {
            assert!(!r.ready);
            step(&mut r, Some(1), 5.0 + i as f64 * 0.1);
        }
        assert!(r.ready && r.ever);
        // A pipeline compiling mid-match doesn't close it again.
        r.waiting = 3;
        step(&mut r, Some(1), 7.0);
        assert!(r.ready);
        // A new field closes it until that one is drawn.
        step(&mut r, Some(2), 8.0);
        assert!(!r.ready && r.ever);
    }

    #[test]
    fn a_pipeline_that_never_finishes_cannot_hold_the_game_forever() {
        let mut r = SceneReady { waiting: 1, ..default() };
        step(&mut r, Some(1), 0.0);
        step(&mut r, Some(1), MAX_WAIT_S - 0.5);
        assert!(!r.ready);
        step(&mut r, Some(1), MAX_WAIT_S + 0.5);
        assert!(r.ready);
    }

    #[test]
    fn a_slow_compile_that_keeps_finishing_pipelines_is_waited_out() {
        // DX12 with FXC on first run: a parallel batch that takes minutes, with long gaps where
        // none finishes, each shorter than the gate's patience.
        let mut r = SceneReady { waiting: 4, ..default() };
        step(&mut r, Some(1), 0.0);
        let mut t = 0.0;
        while r.waiting > 0 {
            t += MAX_WAIT_S * 0.8;
            r.waiting -= 1;
            step(&mut r, Some(1), t);
            if r.waiting > 0 {
                assert!(!r.ready, "shown at {t:.1} s with {} still compiling", r.waiting);
            }
        }
        assert!(t > MAX_WAIT_S);
        for i in 0..CALM_FRAMES {
            step(&mut r, Some(1), t + 0.1 * (i + 1) as f64);
        }
        assert!(r.ready);
    }

    #[test]
    fn the_cover_shows_at_boot_and_for_a_slow_later_field_only() {
        let mut r = SceneReady::default();
        assert!(r.covered(0.0), "boot");
        r.waiting = 4;
        step(&mut r, Some(1), 0.0);
        r.waiting = 0;
        for i in 0..CALM_FRAMES {
            step(&mut r, Some(1), 1.0 + i as f64 * 0.1);
        }
        assert!(r.ready && !r.covered(2.0));
        // A later field: no cover for a quick compile, the cover once it drags on.
        r.waiting = 2;
        step(&mut r, Some(2), 3.0);
        assert!(!r.covered(3.0 + COVER_DELAY_S * 0.5));
        assert!(r.covered(3.0 + COVER_DELAY_S + 0.1));
        r.waiting = 0;
        for i in 0..CALM_FRAMES {
            step(&mut r, Some(2), 4.0 + i as f64 * 0.1);
        }
        assert!(!r.covered(5.0));
    }

    #[test]
    fn the_session_is_held_until_ready_and_released_after() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).init_resource::<SceneReady>().insert_resource(Session::new(Default::default())).add_systems(Update, hold);
        app.update();
        assert!(app.world().resource::<Session>().paused, "held while the table isn't drawn");
        app.world_mut().resource_mut::<SceneReady>().ready = true;
        app.update();
        assert!(!app.world().resource::<Session>().paused, "released when it is");
        // Someone else's pause (a menu) is not ours to release.
        app.world_mut().resource_mut::<Session>().paused = true;
        app.update();
        assert!(app.world().resource::<Session>().paused);
    }
}
