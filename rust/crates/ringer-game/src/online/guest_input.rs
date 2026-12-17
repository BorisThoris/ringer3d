//! Pointer play for a guest. The match's pointer input (input.rs) plays seat 0, which online is
//! always the host; a guest sits elsewhere. While a guest is in an online match this reads the
//! pointer for the guest's own seat (same gestures: slide the shooter on the lag line, pull back
//! and release) and then swallows the press/release messages, so input.rs never aims for the
//! host's seat on this device. UI taps still work: the screens' pointer reader runs first.

use bevy::{
    input::{
        ButtonState, InputSystems,
        mouse::{MouseButton, MouseButtonInput},
        touch::{TouchInput, TouchPhase},
    },
    prelude::*,
    window::CursorMoved,
};
use ringer_core::world;

use super::{OnlinePhase, OnlineState};
use crate::collection::kit::UiPointerSet;
use crate::input::{Gesture, MIN_POWER, ground_point, pull_to_shot};
use crate::session::{Session, ShotIntent, shooter_spot};
use crate::view::MainCam;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
enum Mode {
    #[default]
    None,
    Place,
    Aim {
        press_px: Vec2,
        press_ground: Vec2,
    },
}

#[derive(Resource, Default)]
struct GuestGesture {
    mode: Mode,
    cursor: Vec2,
    touch: Option<u64>,
}

pub struct GuestInputPlugin;

impl Plugin for GuestInputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GuestGesture>().add_systems(
            PreUpdate,
            guest_pointer
                .after(InputSystems)
                .after(UiPointerSet)
                .run_if(resource_exists::<Messages<CursorMoved>>).run_if(resource_exists::<Messages<MouseButtonInput>>).run_if(resource_exists::<Messages<TouchInput>>)
                // Apps without a ring match (Marble Mountain) have no shots to send.
                .run_if(resource_exists::<Messages<ShotIntent>>),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn guest_pointer(
    st: Res<OnlineState>,
    mut g: ResMut<GuestGesture>,
    mut cursor: MessageReader<CursorMoved>,
    mut buttons: ResMut<Messages<MouseButtonInput>>,
    mut touches: ResMut<Messages<TouchInput>>,
    s: Option<ResMut<Session>>,
    gesture: Option<ResMut<Gesture>>,
    cams: Query<(&Camera, &GlobalTransform), With<MainCam>>,
    mut shots: MessageWriter<ShotIntent>,
) {
    let guest = !st.is_host && matches!(st.phase, OnlinePhase::Playing | OnlinePhase::Over);
    let moves: Vec<Vec2> = cursor.read().map(|c| c.position).collect();
    if !guest {
        return;
    }
    let (Some(mut s), Some(mut gesture)) = (s, gesture) else {
        buttons.drain().for_each(drop);
        touches.drain().for_each(drop);
        return;
    };
    let Some(me) = st.my_seat.map(|x| x as usize) else { return };
    enum Ev {
        Down(Vec2),
        Move(Vec2),
        Up(Vec2),
    }
    let mut evs: Vec<Ev> = Vec::new();
    for p in moves {
        g.cursor = p;
        evs.push(Ev::Move(p));
    }
    let cur = g.cursor;
    for b in buttons.drain() {
        if b.button == MouseButton::Left {
            evs.push(if b.state == ButtonState::Pressed { Ev::Down(cur) } else { Ev::Up(cur) });
        }
    }
    for t in touches.drain() {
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
    let Ok((cam, gt)) = cams.single() else { return };
    let Some(view) = cam.logical_viewport_size() else { return };
    let short = view.x.min(view.y);
    let my_turn = s.m.phase == ringer_core::Phase::Aim && s.m.current == me;
    for ev in evs {
        match ev {
            Ev::Down(p) if my_turn => {
                let (sx, sz) = shooter_spot(&s.m, s.place_angle);
                let spot = Vec3::new(sx as f32, world::SHOOTER_RADIUS as f32, sz as f32);
                let on_shooter = cam.world_to_viewport(gt, spot).is_ok_and(|q| q.distance(p) < 0.06 * short);
                if s.m.first_shot_of_turn && on_shooter {
                    g.mode = Mode::Place;
                } else if let Some(press_ground) = ground_point(cam, gt, p) {
                    g.mode = Mode::Aim { press_px: p, press_ground };
                }
            }
            Ev::Down(_) => {}
            Ev::Move(p) => match g.mode {
                Mode::Place => {
                    if let Some(q) = ground_point(cam, gt, p) {
                        s.place_angle = (q.y as f64).atan2(q.x as f64);
                    }
                }
                Mode::Aim { press_px, press_ground } => {
                    gesture.preview = ground_point(cam, gt, p).and_then(|q| pull_to_shot(press_ground, q, press_px.distance(p), short));
                }
                Mode::None => {}
            },
            Ev::Up(p) => {
                if let Mode::Aim { press_px, press_ground } = g.mode {
                    if let Some((aim, power)) = ground_point(cam, gt, p).and_then(|q| pull_to_shot(press_ground, q, press_px.distance(p), short)) {
                        if power >= MIN_POWER && my_turn {
                            shots.write(ShotIntent { seat: me, shot: ringer_core::Shot { place_angle: s.place_angle, aim_angle: aim, power, spin: 0.0 } });
                        }
                    }
                }
                g.mode = Mode::None;
                gesture.preview = None;
            }
        }
    }
}
