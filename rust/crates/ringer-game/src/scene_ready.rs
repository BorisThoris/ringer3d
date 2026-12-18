//! The match waits for its table. Render pipelines compile in the background: after a field is
//! built, a GPU (or the software rasteriser) can take from a fraction of a second to several
//! seconds before its meshes draw, and until then a frame shows the HUD over an empty clear
//! colour. [`SceneReady`] says when the field for the session's arena is built and no pipeline
//! has been compiling for a few frames; until then
//!
//! - a loading cover hides the empty frames (at start only: later fields reuse the pipelines),
//! - the session is held paused (the shell folds this into its own pause), so no turn runs and
//!   no shot is taken against a table nobody can see, and the autoplays wait too.
//!
//! Holding only delays: the match is a pure function of its shots, it never reads the clock.
//! A pipeline that never finishes (a driver that rejects one) can't hold the game forever: the
//! gate opens anyway after [`MAX_WAIT_S`] and says so in the log.

use bevy::{
    prelude::*,
    render::{ExtractSchedule, MainWorld, RenderApp, render_resource::PipelineCache},
};
use ringer_core::Phase;

use crate::session::Session;
use crate::view::SceneAssets;

/// Frames with nothing compiling before the table counts as drawn.
pub const CALM_FRAMES: u32 = 3;
/// The gate opens after this long (real seconds) from the field build whatever the pipelines say.
pub const MAX_WAIT_S: f64 = 20.0;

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
    let timed_out = now - r.since > MAX_WAIT_S;
    if r.calm >= CALM_FRAMES || timed_out {
        r.ready = true;
        r.ever = true;
        if timed_out && r.calm < CALM_FRAMES {
            warn!("ringer: table shown after {:.1} s with {} pipelines still compiling", now - r.since, r.waiting);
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

fn cover(mut commands: Commands, r: Res<SceneReady>, q: Query<Entity, With<LoadingCover>>) {
    if r.ever {
        for e in &q {
            commands.entity(e).despawn();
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
