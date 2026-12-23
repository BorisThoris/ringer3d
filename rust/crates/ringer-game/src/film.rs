//! Filming for trailers: scripted cameras, clean frames (the 3D image without the UI) and a log of
//! where every hit lands on screen. Only active with the tour's RINGER_TOUR_RECORD=1.
//!
//! | variable                 | what                                                               |
//! |--------------------------|--------------------------------------------------------------------|
//! | `RINGER_FILM_CAM`        | `chase` (behind the shooter), `low` (by the rack, looking back at it), `top` (overhead), `orbit`; unset: the game's own camera |
//! | `RINGER_FILM_CLEAN=1`    | save the 3D image, no HUD                                          |
//! | `RINGER_FILM_FPS`        | game clock steps per second (default 30; the sim ticks at 60)      |
//! | `RINGER_FILM_POWER`      | the person's shot power (0..1) instead of the autopilot's          |
//! | `RINGER_FILM_PLACE`      | radians along the ring line from the seat; the shot then aims at the rack's middle (0.6: into a corner of the cross, which scatters it) |
//! | `RINGER_FILM_AIM`        | radians added to the aim                                           |
//! | `RINGER_FILM_MARBLES`    | `--scene closeup`: three marble ids, comma separated               |
//! | `RINGER_FILM_SPIN=N`     | `--scene closeup`: record N frames of them turning, then exit      |
//!
//! Log lines (scripts/store-shots/pixel-trailer reads them), positions in frame pixels:
//! `ringer: film KIND f=FRAME x=X y=Y s=STRENGTH` (`shot`: x is how many marbles are in the ring, s the seat).

use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
    transform::TransformSystems,
};
use ringer_core::{MatchEvent, Phase, Shot};

use crate::marble::MarbleBody;
use crate::pixel_view::PixelView;
use crate::session::{Session, SessionSet, shooter_spot};
use crate::view::{MainCam, MatchView};

pub fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

pub fn fps() -> f64 {
    var("RINGER_FILM_FPS").and_then(|v| v.parse().ok()).filter(|v: &f64| *v >= 1.0).unwrap_or(30.0)
}

pub fn power() -> Option<f64> {
    var("RINGER_FILM_POWER").and_then(|v| v.parse::<f64>().ok()).map(|p| p.clamp(0.0, 1.0))
}

fn number(name: &str) -> Option<f64> {
    var(name).and_then(|v| v.parse().ok())
}

/// The autopilot's shot, changed as the take asks.
pub fn direct(s: &Session, mut shot: Shot) -> Shot {
    if let Some(p) = power() {
        shot.power = p;
    }
    if number("RINGER_FILM_PLACE").is_some() {
        shot.place_angle = s.place_angle;
        let (x, z) = shooter_spot(&s.m, s.place_angle);
        shot.aim_angle = (-z).atan2(-x);
    }
    shot.aim_angle += number("RINGER_FILM_AIM").unwrap_or(0.0);
    shot
}

/// The person knuckles down where the take wants them.
fn place(mut s: ResMut<Session>) {
    let Some(off) = number("RINGER_FILM_PLACE") else { return };
    if s.human_to_aim() {
        let want = s.m.seat_angle(s.m.current) + off;
        if s.place_angle != want {
            s.place_angle = want;
        }
    }
}

/// The three marbles of the close-up scene.
pub fn marbles() -> Vec<String> {
    var("RINGER_FILM_MARBLES").unwrap_or_else(|| "ember,nova,lavalamp".into()).split(',').map(|s| s.trim().to_string()).take(3).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cam {
    Chase,
    Low,
    Top,
    Orbit,
}

fn cam_named(name: &str) -> Option<Cam> {
    Some(match name {
        "chase" => Cam::Chase,
        "low" => Cam::Low,
        "top" => Cam::Top,
        "orbit" => Cam::Orbit,
        _ => return None,
    })
}

/// What the tour records right now.
#[derive(Resource, Default)]
pub struct Film {
    pub on: bool,
    /// The next frame's number.
    pub frame: u32,
    cam: Option<Cam>,
    clean: bool,
    /// Eased state: where the camera looks, and the shooter's heading.
    look: Option<Vec3>,
    heading: Vec3,
    angle: f32,
}

impl Film {
    /// The image to save: the composited target, or the 3D alone.
    pub fn image(&self, target: &Handle<Image>, pixel: Option<&PixelView>) -> Handle<Image> {
        match pixel {
            Some(p) if self.clean => p.low.clone(),
            _ => target.clone(),
        }
    }
}

pub struct FilmPlugin;

impl Plugin for FilmPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Film { cam: var("RINGER_FILM_CAM").and_then(|v| cam_named(&v)), clean: var("RINGER_FILM_CLEAN").is_some_and(|v| v == "1"), ..default() })
            .add_systems(Update, place.before(SessionSet))
            .add_systems(PostUpdate, (camera.before(TransformSystems::Propagate), log_hits.after(TransformSystems::Propagate)));
    }
}

fn camera(mut film: ResMut<Film>, time: Res<Time>, s: Res<Session>, view: Res<MatchView>, race: Option<Res<crate::race_mode::RaceRun>>, marbles: Query<&Transform, (With<MarbleBody>, Without<MainCam>)>, mut cams: Query<&mut Transform, With<MainCam>>) {
    let (Some(shot), None) = (film.cam, race) else { return };
    let Ok(mut cam) = cams.single_mut() else { return };
    let dt = time.delta_secs();
    let ball = view.shooters[s.m.current.min(1)].and_then(|e| marbles.get(e).ok()).map(|t| t.translation).unwrap_or(Vec3::ZERO);
    if !film.on {
        // Up to the take: face the rack from where the shooter knuckles down.
        film.heading = (-ball.with_y(0.0)).normalize_or(Vec3::X);
        film.look = None;
    }
    let h = film.heading;
    let side = Vec3::new(-h.z, 0.0, h.x);
    let ease = |k: f32| 1.0 - (-k * dt).exp();
    match shot {
        Cam::Chase => {
            // Low behind the shooter; once everything rests it holds where it is.
            let held = film.look.unwrap_or(ball);
            let to = if s.m.phase == Phase::Rolling || film.look.is_none() { ball } else { held };
            let at = held.lerp(to, ease(9.0));
            film.look = Some(at);
            *cam = Transform::from_translation(at - h * 1.55 + side * 0.18 + Vec3::Y * 0.95).looking_at(at + h * 0.95, Vec3::Y);
        }
        Cam::Low => {
            // Beyond the rack at marble height, creeping in: the shot comes at the lens.
            film.angle += dt * 0.05;
            let q = Quat::from_rotation_y(0.32 + film.angle);
            *cam = Transform::from_translation(q * h * 2.9 + Vec3::Y * 1.15).looking_at(-h * 0.35, Vec3::Y);
        }
        Cam::Top => {
            film.angle += dt * 0.12;
            let up = Quat::from_rotation_y(film.angle) * h;
            *cam = Transform::from_translation(Vec3::Y * 9.5).looking_at(Vec3::ZERO, up);
        }
        Cam::Orbit => {
            film.angle += dt * 0.45;
            let p = Quat::from_rotation_y(2.4 + film.angle) * h * 4.2 + Vec3::Y * 2.7;
            *cam = Transform::from_translation(p).looking_at(Vec3::Y * 0.1, Vec3::Y);
        }
    }
}

fn log_hits(film: Res<Film>, s: Res<Session>, race: Option<Res<crate::race_mode::RaceRun>>, cams: Query<(&Camera, &GlobalTransform), With<MainCam>>) {
    if !film.on {
        return;
    }
    // The frame this update will be drawn into.
    let f = film.frame.saturating_sub(1);
    if let Some(r) = race {
        for e in &r.events {
            info!("ringer: film race-{} f={f} x=960 y=540 s=1", format!("{e:?}").to_lowercase());
        }
        return;
    }
    let Ok((cam, gt)) = cams.single() else { return };
    let line = |kind: &str, p: &ringer_core::types::Vec3, strength: f64| {
        if let Ok(v) = cam.world_to_viewport(gt, Vec3::new(p.x as f32, p.y as f32, p.z as f32)) {
            info!("ringer: film {kind} f={f} x={:.0} y={:.0} s={strength:.0}", v.x, v.y);
        }
    };
    for e in &s.events {
        match e {
            MatchEvent::Impact { strength, pos, kind } => line(&format!("hit-{kind:?}").to_lowercase(), pos, *strength),
            MatchEvent::Capture { pos, .. } => line("capture", pos, 1.0),
            MatchEvent::Break { pos, .. } => line("break", pos, 1.0),
            MatchEvent::Shot { player, .. } => info!("ringer: film shot f={f} x={} y=0 s={player}", s.m.layout.targets.len()),
            _ => {}
        }
    }
}

/// `--scene closeup` with RINGER_FILM_SPIN: the marbles turn; every frame is saved.
pub struct SpinPlugin {
    pub frames: u32,
}

#[derive(Resource)]
struct Spin(u32, u32);

impl Plugin for SpinPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Spin(self.frames, 0)).insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f64(1.0 / fps()))).add_systems(Update, spin);
    }
}

/// Frames before the first saved one: pipelines and textures settle.
const SPIN_WARM: u32 = 240;

fn spin(mut commands: Commands, mut n: ResMut<Spin>, cfg: Res<crate::Config>, pixel: Res<PixelView>, mut balls: Query<&mut Transform, With<MarbleBody>>, mut exit: MessageWriter<AppExit>) {
    let i = n.1;
    n.1 += 1;
    for (k, mut t) in balls.iter_mut().enumerate() {
        let a = i as f32 / fps() as f32;
        t.rotation = Quat::from_rotation_y(a * 1.7 + k as f32) * Quat::from_rotation_x(a * 1.1);
    }
    let Some(out) = &cfg.out else { return };
    if i == SPIN_WARM {
        let _ = std::fs::create_dir_all(format!("{out}/frames"));
    }
    if (SPIN_WARM..SPIN_WARM + n.0).contains(&i) {
        commands.spawn(Screenshot::image(pixel.low.clone())).observe(save_to_disk(format!("{out}/frames/{:06}.png", i - SPIN_WARM)));
    } else if i > SPIN_WARM + n.0 + 60 {
        info!("ringer: tour done");
        exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cameras_have_names_and_unknown_ones_leave_the_games_own() {
        assert_eq!(cam_named("chase"), Some(Cam::Chase));
        assert_eq!(cam_named("top"), Some(Cam::Top));
        assert_eq!(cam_named("drone"), None);
    }
}
