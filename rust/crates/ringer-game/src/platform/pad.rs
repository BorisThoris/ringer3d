//! Steam Input: the `ring` action set drives the shot the same way the pointer does (the HUD's
//! power meter reads `Gesture::preview`; the shot goes out as a `ShotIntent` for the local
//! seat), and the `menu` set's buttons become `MenuNav` messages on their press edge.
//!
//! Ring: the `aim` stick turns the aim (full tilt = `AIM_RATE` rad/s), the `power` trigger
//! sets the power, releasing `shoot` fires (below `MIN_POWER` it cancels), `cancel_shot`
//! drops the aim. On the first shot of a turn the stick's x moves the shooter along the lag
//! line while `power` is released.

use bevy::prelude::*;
use ringer_steam::catalog::{SET_MENU, SET_RING};

use super::{MenuNav, PlatformRes, PlayContext};
use crate::input::{Gesture, MIN_POWER};
use crate::session::{Session, ShotIntent};

/// Radians per second at full stick.
pub const AIM_RATE: f64 = 1.6;
/// Lag-line slide, radians per second at full stick.
pub const PLACE_RATE: f64 = 0.8;
const DEAD: f32 = 0.18;

#[derive(Resource, Default, Debug)]
pub struct PadState {
    /// Aim angle while the pad is aiming (None: not started this turn).
    pub aim: Option<f64>,
    pub power: f64,
    shoot_held: bool,
    menu_held: Vec<&'static str>,
    turn: Option<(usize, u32)>,
}

#[allow(clippy::too_many_arguments)]
pub fn pad_input(
    p: Res<PlatformRes>,
    ctx: Res<PlayContext>,
    time: Res<Time>,
    mut st: ResMut<PadState>,
    s: Option<ResMut<Session>>,
    gesture: Option<ResMut<Gesture>>,
    mut shots: MessageWriter<ShotIntent>,
    mut nav: MessageWriter<MenuNav>,
) {
    let p = p.get();
    if let Some(menu) = p.input_frame(&SET_MENU) {
        let map = [
            ("menu_up", MenuNav::Up),
            ("menu_down", MenuNav::Down),
            ("menu_left", MenuNav::Left),
            ("menu_right", MenuNav::Right),
            ("menu_select", MenuNav::Select),
            ("menu_back", MenuNav::Back),
            ("menu_prev_tab", MenuNav::PrevTab),
            ("menu_next_tab", MenuNav::NextTab),
        ];
        let mut now_held = Vec::new();
        for (name, n) in map {
            if menu.held(name) {
                now_held.push(name);
                if !st.menu_held.contains(&name) {
                    nav.write(n);
                }
            }
        }
        st.menu_held = now_held;
    }
    let (Some(mut s), Some(mut g)) = (s, gesture) else { return };
    let Some(frame) = p.input_frame(&SET_RING) else { return };
    let me = ctx.local_seat;
    let m = &s.m;
    let my_turn = m.phase == ringer_core::Phase::Aim && m.current == me;
    let key = (m.current, m.shots_taken);
    if st.turn != Some(key) {
        st.turn = Some(key);
        st.aim = None;
        st.power = 0.0;
    }
    if !my_turn {
        st.shoot_held = frame.held("shoot");
        return;
    }
    let dt = time.delta_secs_f64();
    let stick = frame.analog("aim");
    let power = frame.analog("power")[0] as f64;
    if s.can_place() && power <= 0.01 && stick[0].abs() > DEAD && st.aim.is_none() {
        s.place_angle += stick[0] as f64 * PLACE_RATE * dt;
    }
    if stick[0].abs() > DEAD || power > 0.01 {
        let (sx, sz) = crate::session::shooter_spot(&s.m, s.place_angle);
        // Start aiming at the ring's middle.
        let start = (-sz).atan2(-sx);
        let held = st.shoot_held;
        let aim = st.aim.get_or_insert(start);
        if power > 0.01 || held {
            *aim -= stick[0] as f64 * AIM_RATE * dt;
        }
    }
    if frame.held("cancel_shot") {
        st.aim = None;
        st.power = 0.0;
        g.preview = None;
    }
    if power > 0.01 {
        st.power = power.clamp(0.0, 1.0);
    }
    if let Some(aim) = st.aim {
        g.preview = Some((aim, st.power));
    }
    let held = frame.held("shoot");
    if st.shoot_held && !held {
        if let Some(aim) = st.aim.filter(|_| st.power >= MIN_POWER) {
            shots.write(ShotIntent { seat: me, shot: ringer_core::Shot { place_angle: s.place_angle, aim_angle: aim, power: st.power, spin: 0.0 } });
            st.aim = None;
            st.power = 0.0;
            g.preview = None;
        }
    }
    st.shoot_held = held;
}
