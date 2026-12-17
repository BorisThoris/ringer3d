//! Rumble: a capture, an impact or a smashed prop during the local player's shot, and the
//! release of a charged shot.
//! Through Steam Input's TriggerVibration when Steam has the controller (the Deck's haptics,
//! remapped pads), else Bevy's gilrs force feedback on the pad used last. Off with
//! `ControlSettings::rumble`. On the web there is no rumble (gilrs has no force feedback there).

use std::time::Duration;

use bevy::{
    input::gamepad::{GamepadRumbleIntensity, GamepadRumbleRequest},
    prelude::*,
};
use ringer_core::MatchEvent;

use super::ControlSettings;
use super::actions::{InputDevice, LastDevice};
use crate::platform::PlatformRes;
use crate::session::{HUMAN, Session};

#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum Rumble {
    Capture,
    /// Impact strength 0..1.
    Impact(f32),
    /// A charged shot let go, at this power.
    ChargeRelease(f32),
    Custom { strong: f32, weak: f32, secs: f32 },
}

impl Rumble {
    /// (strong motor, weak motor, seconds).
    pub fn shape(self) -> (f32, f32, f32) {
        match self {
            Rumble::Capture => (0.75, 0.45, 0.22),
            Rumble::Impact(k) => (0.25 * k, 0.6 * k, 0.07),
            Rumble::ChargeRelease(p) => (0.15 + 0.35 * p, 0.55, 0.1),
            Rumble::Custom { strong, weak, secs } => (strong, weak, secs),
        }
    }
}

/// Every rumble actually sent, with where it went (tests read it).
#[derive(Resource, Default, Debug)]
pub struct RumbleLog {
    pub sent: Vec<(Rumble, RumbleOut)>,
    steam_until: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RumbleOut {
    Steam,
    Gamepad(Entity),
}

/// Impacts closer together than this become one buzz.
const IMPACT_GAP: f64 = 0.08;

/// Rumble from the match's events: captures by the local seat, and impacts while its shot rolls.
pub fn from_session(s: Res<Session>, ctx: Option<Res<crate::platform::PlayContext>>, time: Res<Time<Real>>, mut out: MessageWriter<Rumble>, mut mine: Local<bool>, mut last_impact: Local<f64>) {
    let me = ctx.map(|c| c.local_seat).unwrap_or(HUMAN);
    let now = time.elapsed_secs_f64();
    for e in &s.events {
        match e {
            MatchEvent::Shot { player, .. } => *mine = *player == me,
            MatchEvent::Capture { player, .. } if *player == me => {
                out.write(Rumble::Capture);
            }
            MatchEvent::Impact { strength, .. } if *mine && now - *last_impact > IMPACT_GAP => {
                let k = (*strength / 3.0).clamp(0.0, 1.0) as f32;
                if k > 0.15 {
                    *last_impact = now;
                    out.write(Rumble::Impact(k));
                }
            }
            // A breakable prop smashed by our shot.
            MatchEvent::Break { .. } if *mine => {
                out.write(Rumble::Custom { strong: 0.6, weak: 0.8, secs: 0.15 });
            }
            MatchEvent::TurnStart { .. } | MatchEvent::GameOver { .. } => *mine = false,
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn play_rumble(
    mut msgs: MessageReader<Rumble>,
    settings: Res<ControlSettings>,
    last: Res<LastDevice>,
    platform: Option<Res<PlatformRes>>,
    over: Option<Res<super::PadsOverride>>,
    time: Res<Time<Real>>,
    mut log: ResMut<RumbleLog>,
    mut pads: MessageWriter<GamepadRumbleRequest>,
) {
    let now = time.elapsed_secs_f64();
    let services = over.as_ref().map(|o| &*o.0).or_else(|| platform.as_ref().and_then(|p| p.get().pads()));
    // Steam keeps a vibration running until told otherwise.
    if log.steam_until.is_some_and(|t| now >= t) {
        log.steam_until = None;
        if let Some(s) = services {
            s.vibrate(0.0, 0.0);
        }
    }
    for r in msgs.read() {
        if !settings.rumble || last.device != InputDevice::Gamepad {
            continue;
        }
        let (strong, weak, secs) = r.shape();
        let k = settings.rumble_strength.clamp(0.0, 1.0);
        let (strong, weak) = (strong * k, weak * k);
        if last.steam {
            if let Some(s) = services {
                if s.vibrate(strong, weak) {
                    log.steam_until = Some(now + secs as f64);
                    log.sent.push((*r, RumbleOut::Steam));
                }
            }
        } else if let Some(pad) = last.pad {
            pads.write(GamepadRumbleRequest::Add { gamepad: pad, duration: Duration::from_secs_f32(secs), intensity: GamepadRumbleIntensity { strong_motor: strong, weak_motor: weak } });
            log.sent.push((*r, RumbleOut::Gamepad(pad)));
        }
    }
    let keep = log.sent.len().saturating_sub(64);
    log.sent.drain(..keep);
}
