//! The match from a gamepad or the keyboard (the pointer road stays in input.rs):
//!  - the aim starts at the nearest target from the shooter; the `Aim` stick's x turns it
//!    (`AIM_RATE` rad/s at full tilt, times the settings' aim sensitivity 0.4..2), `FineAim`
//!    held turns it at `FINE` of that;
//!  - the `Power` trigger sets the power (the deepest pull since it was last released; a fresh
//!    pull starts over) and the power stays latched when it is let go; `Shoot` fires;
//!  - with nothing latched, hold `Shoot` to charge (`CHARGE_RATE`) and release to fire;
//!  - `Cancel` clears the power, a second `Cancel` resets the aim; `SpinLeft`/`SpinRight` step
//!    the spin by `SPIN_STEP`; on a turn's first shot `PlaceLeft`/`PlaceRight` slide the shooter
//!    along the lag line.
//!
//! Aim and power are kept in whole quanta of ringer-core's shot quantization (1e-4), so what the
//! meter shows is exactly what the shot sends, and a scripted pad can land on any shot.

use bevy::prelude::*;
use ringer_core::{Phase, Shot, quant};

use super::actions::{Action, ActionSetKind, ActionState, ActiveActionSet, InputDevice, LastDevice, dead_zone};
use super::deck::{MAX_FRAME_DT, PauseRequest, PauseWhy};
use super::rumble::Rumble;
use crate::input::{Gesture, MIN_POWER};
use crate::session::{HUMAN, Session, ShotIntent, shooter_spot};

/// Radians per second at full stick.
pub const AIM_RATE: f64 = 1.6;
/// Share of `AIM_RATE` while fine aim is held.
pub const FINE: f64 = 0.15;
/// Lag-line slide, radians per second.
pub const PLACE_RATE: f64 = 0.8;
/// Power per second while charging with `Shoot` held.
pub const CHARGE_RATE: f64 = 0.8;
pub const SPIN_STEP: f64 = 0.25;
/// Below this the trigger counts as released.
const TRIGGER_FLOOR: f32 = 0.02;
const TICKS_PER_TURN: i64 = 62_832;

/// The pad/keyboard shot being set up. Public for the HUD, prompts and tests.
#[derive(Resource, Debug, Default, Clone)]
pub struct PadShot {
    /// Aim in quanta of 1e-4 rad (None: not started this chance).
    pub aim_ticks: Option<i64>,
    /// Power in quanta of 1e-4.
    pub power_ticks: i64,
    pub spin: f64,
    /// The stick or keys have been used this chance (the HUD shows the pad's preview).
    pub engaged: bool,
    pub charging: bool,
    acc: f64,
    trigger_down: bool,
    turn: Option<(usize, u32, bool)>,
}

impl PadShot {
    pub fn aim(&self) -> Option<f64> {
        self.aim_ticks.map(|t| t as f64 * quant::ANGLE)
    }
    pub fn power(&self) -> f64 {
        self.power_ticks as f64 * quant::POWER
    }
    fn reset(&mut self) {
        let spin = self.spin;
        *self = PadShot { turn: self.turn, spin, ..default() };
    }
}

pub fn ticks(v: f64, q: f64) -> i64 {
    (v / q).round() as i64
}

/// Stick x (after the radial deadzone) to aim speed: squared, so small tilts are precise.
pub fn stick_curve(x: f32) -> f64 {
    let x = x as f64;
    x.signum() * x * x
}

fn wrap(t: i64) -> i64 {
    let half = TICKS_PER_TURN / 2;
    let mut t = t;
    while t > half {
        t -= TICKS_PER_TURN;
    }
    while t <= -half {
        t += TICKS_PER_TURN;
    }
    t
}

/// The aim a fresh chance starts at: toward the nearest target (the shooter's obvious shot).
pub fn start_aim(s: &Session) -> f64 {
    let (sx, sz) = shooter_spot(&s.m, s.place_angle);
    s.m.layout
        .targets
        .iter()
        .min_by(|a, b| (a.x - sx).hypot(a.z - sz).partial_cmp(&(b.x - sx).hypot(b.z - sz)).unwrap_or(std::cmp::Ordering::Equal))
        .map(|t| (t.z - sz).atan2(t.x - sx))
        .unwrap_or_else(|| (-sz).atan2(-sx))
}

/// The settings' aim sensitivity (1 without settings), kept in the slider's range.
pub fn aim_sensitivity(s: Option<&crate::persist::GameSettings>) -> f64 {
    s.map(|g| g.s.aim_sensitivity).filter(|v| v.is_finite()).unwrap_or(1.0).clamp(0.4, 2.0)
}

/// Who plays on this device (online: the platform's PlayContext; offline seat 0).
fn local_seat(ctx: Option<&crate::platform::PlayContext>) -> usize {
    ctx.map(|c| c.local_seat).unwrap_or(HUMAN)
}

#[allow(clippy::too_many_arguments)]
pub fn match_controls(
    time: Res<Time>,
    actions: Res<ActionState>,
    set: Res<ActiveActionSet>,
    last: Res<LastDevice>,
    ctx: Option<Res<crate::platform::PlayContext>>,
    ui: Option<Res<crate::ui::UiFocus>>,
    settings: Option<Res<crate::persist::GameSettings>>,
    mut pad: ResMut<PadShot>,
    mut s: ResMut<Session>,
    mut gesture: Option<ResMut<Gesture>>,
    mut shots: MessageWriter<ShotIntent>,
    mut rumble: MessageWriter<Rumble>,
    mut pause: MessageWriter<PauseRequest>,
) {
    let me = local_seat(ctx.as_deref());
    let key = (s.m.current, s.m.shots_taken, s.m.first_shot_of_turn);
    if pad.turn != Some(key) {
        pad.turn = Some(key);
        pad.reset();
    }
    let playing = set.current() == ActionSetKind::Match && !ui.as_ref().is_some_and(|u| u.block_game);
    if !playing {
        return;
    }
    if actions.just_pressed(Action::Pause) && s.m.phase != Phase::GameOver {
        pause.write(PauseRequest { why: PauseWhy::Player });
    }
    if s.m.phase != Phase::Aim || s.m.current != me || s.paused {
        return;
    }
    // A long frame (resume from suspend) never turns the aim by more than one short frame's worth.
    let dt = (time.delta_secs_f64()).min(MAX_FRAME_DT);
    let a = &*actions;
    let any_used = [Action::Aim, Action::Power, Action::Shoot, Action::PlaceLeft, Action::PlaceRight, Action::SpinLeft, Action::SpinRight]
        .iter()
        .any(|x| a.pressed(*x));
    if any_used && last.device != InputDevice::Touch {
        pad.engaged = true;
    }
    if !pad.engaged {
        return;
    }

    // Knuckle down: slide along the lag line.
    let place = a.pressed(Action::PlaceRight) as i32 - a.pressed(Action::PlaceLeft) as i32;
    if s.can_place() && place != 0 {
        s.place_angle += place as f64 * PLACE_RATE * dt;
        pad.aim_ticks = None;
    }
    if pad.aim_ticks.is_none() {
        pad.aim_ticks = Some(ticks(start_aim(&s), quant::ANGLE));
        pad.acc = 0.0;
    }

    // Aim.
    let x = dead_zone(a.axis(Action::Aim), 0.0).x;
    let eff = stick_curve(x);
    if eff == 0.0 {
        pad.acc = 0.0;
    } else {
        let rate = AIM_RATE * aim_sensitivity(settings.as_deref()) * if a.value(Action::FineAim) > 0.5 { FINE } else { 1.0 };
        pad.acc -= eff * rate * dt / quant::ANGLE;
        let step = pad.acc.trunc();
        pad.acc -= step;
        pad.aim_ticks = pad.aim_ticks.map(|t| wrap(t + step as i64));
    }

    // Power: the trigger's deepest pull since it went down.
    let trig = a.value(Action::Power);
    if trig > TRIGGER_FLOOR {
        if !pad.trigger_down {
            pad.trigger_down = true;
            pad.power_ticks = 0;
            pad.charging = false;
        }
        pad.power_ticks = pad.power_ticks.max(ticks(trig.clamp(0.0, 1.0) as f64, quant::POWER));
    } else {
        pad.trigger_down = false;
    }

    // Spin.
    if a.just_pressed(Action::SpinLeft) {
        pad.spin = (pad.spin - SPIN_STEP).max(-1.0);
    }
    if a.just_pressed(Action::SpinRight) {
        pad.spin = (pad.spin + SPIN_STEP).min(1.0);
    }

    // Cancel: power first, then the aim.
    if a.just_pressed(Action::Cancel) {
        if pad.power_ticks > 0 || pad.charging {
            pad.power_ticks = 0;
            pad.charging = false;
        } else {
            pad.aim_ticks = None;
            pad.engaged = false;
            if let Some(g) = gesture.as_mut() {
                g.preview = None;
            }
            return;
        }
    }

    // Shoot: at once with latched power, else hold to charge and release to fire.
    let mut fire = false;
    if a.just_pressed(Action::Shoot) {
        if pad.power() >= MIN_POWER && !pad.trigger_down {
            fire = true;
        } else if !pad.trigger_down {
            pad.charging = true;
            pad.power_ticks = 0;
        } else {
            fire = pad.power() >= MIN_POWER;
        }
    } else if pad.charging && a.pressed(Action::Shoot) {
        let p = (pad.power() + CHARGE_RATE * dt).min(1.0);
        pad.power_ticks = ticks(p, quant::POWER);
    } else if pad.charging && a.just_released(Action::Shoot) {
        pad.charging = false;
        fire = pad.power() >= MIN_POWER;
    }

    let aim = pad.aim().unwrap_or(0.0);
    let power = pad.power();
    if let Some(g) = gesture.as_mut() {
        if !g.active() {
            g.preview = Some((aim, power));
        }
    }
    if fire {
        let shot = Shot { place_angle: s.place_angle, aim_angle: aim, power, spin: pad.spin };
        shots.write(ShotIntent { seat: me, shot });
        rumble.write(Rumble::ChargeRelease(power as f32));
        pad.reset();
        pad.spin = 0.0;
        if let Some(g) = gesture.as_mut() {
            g.preview = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_wrap_and_round() {
        assert_eq!(wrap(31_417), 31_417 - TICKS_PER_TURN);
        assert_eq!(wrap(-31_416), -31_416 + TICKS_PER_TURN);
        assert_eq!(ticks(0.95, quant::POWER), 9500);
        assert_eq!(stick_curve(-0.5), -0.25);
    }
}
