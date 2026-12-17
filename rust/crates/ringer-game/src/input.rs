//! Pointer input, mouse and touch alike, read from the engine's input messages (so injected
//! messages and real ones take the same road):
//!  - press on your shooter on a turn's first shot, drag: slide it along the lag line;
//!  - press anywhere else and pull back: aim (the shot goes from where you are now toward where
//!    you pressed) and power (from the drag's length on screen); release to shoot;
//!  - tap "Play again" on the result screen.

use bevy::{
    input::{
        ButtonState,
        mouse::{MouseButton, MouseButtonInput},
        touch::{TouchInput, TouchPhase},
    },
    prelude::*,
    ui::{ComputedNode, UiGlobalTransform},
    window::CursorMoved,
};
use ringer_core::world;

use crate::hud::PlayAgainButton;
use crate::session::{HUMAN, Restart, Session, SessionSet, ShotIntent, shooter_spot};
use crate::view::MainCam;

/// A drag this long (as a share of the view's short side) is full power.
pub const FULL_PULL: f32 = 0.38;
/// Shorter than this power, a release cancels instead of shooting.
pub const MIN_POWER: f64 = 0.04;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    None,
    Place,
    Aim { press_px: Vec2, press_ground: Vec2 },
    Button,
}

#[derive(Resource)]
pub struct Gesture {
    mode: Mode,
    cursor: Vec2,
    touch: Option<u64>,
    /// (aim angle, power) while pulling back.
    pub preview: Option<(f64, f64)>,
}

impl Default for Gesture {
    fn default() -> Self {
        Gesture { mode: Mode::None, cursor: Vec2::ZERO, touch: None, preview: None }
    }
}

impl Gesture {
    /// Any pointer is held: the camera stays put so the drag maps steadily onto the table.
    pub fn active(&self) -> bool {
        self.mode != Mode::None
    }
}

pub struct GameInputPlugin;

impl Plugin for GameInputPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Gesture::default()).add_systems(Update, pointer.before(SessionSet).after(crate::ui::UiSet));
    }
}

#[derive(Clone, Copy, Debug)]
enum Ev {
    Down(Vec2),
    Move(Vec2),
    Up(Vec2),
}

/// Aim and power from a pull-back: the marble goes from the pointer's ground point toward the
/// pressed one; power from the drag's length in pixels. Pure, so tests can check the mapping.
pub fn pull_to_shot(press_ground: Vec2, now_ground: Vec2, drag_px: f32, view_short_side: f32) -> Option<(f64, f64)> {
    let pull = press_ground - now_ground;
    if pull.length() < 1e-4 {
        return None;
    }
    let aim = (pull.y as f64).atan2(pull.x as f64);
    let power = (drag_px / (FULL_PULL * view_short_side)).clamp(0.0, 1.0) as f64;
    Some((aim, power))
}

pub fn ground_point(cam: &Camera, gt: &GlobalTransform, px: Vec2) -> Option<Vec2> {
    let ray = cam.viewport_to_world(gt, px).ok()?;
    let d = ray.direction.as_vec3();
    if d.y.abs() < 1e-5 {
        return None;
    }
    let t = -ray.origin.y / d.y;
    if t <= 0.0 {
        return None;
    }
    let p = ray.origin + d * t;
    Some(Vec2::new(p.x, p.z))
}

#[allow(clippy::too_many_arguments)]
fn pointer(
    mut cursor: MessageReader<CursorMoved>,
    mut buttons: MessageReader<MouseButtonInput>,
    mut touches: MessageReader<TouchInput>,
    mut g: ResMut<Gesture>,
    mut s: ResMut<Session>,
    cams: Query<(&Camera, &GlobalTransform), With<MainCam>>,
    play: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<PlayAgainButton>>,
    mut shots: MessageWriter<ShotIntent>,
    mut restart: MessageWriter<Restart>,
    ui: Option<Res<crate::ui::UiFocus>>,
) {
    let mut evs = Vec::new();
    for c in cursor.read() {
        g.cursor = c.position;
        evs.push(Ev::Move(c.position));
    }
    for b in buttons.read() {
        if b.button != MouseButton::Left {
            continue;
        }
        evs.push(match b.state {
            ButtonState::Pressed => Ev::Down(g.cursor),
            ButtonState::Released => Ev::Up(g.cursor),
        });
    }
    for t in touches.read() {
        match t.phase {
            TouchPhase::Started if g.touch.is_none() => {
                g.touch = Some(t.id);
                evs.push(Ev::Down(t.position));
            }
            TouchPhase::Moved if g.touch == Some(t.id) => evs.push(Ev::Move(t.position)),
            TouchPhase::Ended | TouchPhase::Canceled if g.touch == Some(t.id) => {
                g.touch = None;
                evs.push(Ev::Up(t.position));
            }
            _ => {}
        }
    }
    if evs.is_empty() {
        return;
    }
    // The UI has the pointer (a press on a widget, a menu or card over the table).
    if ui.is_some_and(|u| u.block_game) {
        g.mode = Mode::None;
        g.preview = None;
        return;
    }
    let Ok((cam, gt)) = cams.single() else { return };
    let Some(view) = cam.logical_viewport_size() else { return };
    let short = view.x.min(view.y);
    let over_button = |p: Vec2| {
        play.iter().any(|(node, t, v)| v.get() && node.contains_point(*t, p / node.inverse_scale_factor()))
    };

    for ev in evs {
        match ev {
            Ev::Down(p) => {
                if over_button(p) {
                    g.mode = Mode::Button;
                } else if s.human_to_aim() {
                    let (sx, sz) = shooter_spot(&s.m, s.place_angle);
                    let spot = Vec3::new(sx as f32, world::SHOOTER_RADIUS as f32, sz as f32);
                    let on_shooter = cam.world_to_viewport(gt, spot).is_ok_and(|q| q.distance(p) < 0.06 * short);
                    if s.can_place() && on_shooter {
                        g.mode = Mode::Place;
                    } else if let Some(press_ground) = ground_point(cam, gt, p) {
                        g.mode = Mode::Aim { press_px: p, press_ground };
                    }
                }
            }
            Ev::Move(p) => match g.mode {
                Mode::Place => {
                    if let Some(q) = ground_point(cam, gt, p) {
                        s.place_angle = (q.y as f64).atan2(q.x as f64);
                    }
                }
                Mode::Aim { press_px, press_ground } => {
                    g.preview = ground_point(cam, gt, p).and_then(|q| pull_to_shot(press_ground, q, press_px.distance(p), short));
                }
                _ => {}
            },
            Ev::Up(p) => {
                match g.mode {
                    Mode::Aim { press_px, press_ground } => {
                        let shot = ground_point(cam, gt, p).and_then(|q| pull_to_shot(press_ground, q, press_px.distance(p), short));
                        if let Some((aim, power)) = shot {
                            if power >= MIN_POWER && s.human_to_aim() {
                                shots.write(ShotIntent { seat: HUMAN, shot: s.human_shot(aim, power) });
                            }
                        }
                    }
                    Mode::Button => {
                        if over_button(p) {
                            restart.write(Restart);
                        }
                    }
                    _ => {}
                }
                g.mode = Mode::None;
                g.preview = None;
            }
        }
    }
}
