//! `RINGER_PAD_AUTOPLAY=xbox|ps|deck` with `--out DIR`: plays the person's side of an offscreen
//! match with the virtual pad (sim.rs) instead of mouse and touch, and screenshots the pad
//! prompts while aiming and the focus ring on the result card, then presses Confirm on
//! "Play again" and exits. It acts inside the input autoplay's idle windows (it shoots within
//! ~1.3 s of each chance to aim; the result is confirmed before autoplay's 4 s tap), so the
//! two never both drive a shot.

use bevy::{
    input::gamepad::{GamepadButton, GamepadConnectionEvent},
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};
use ringer_core::Phase;

use super::play::PadShot;
use super::sim::{self, VirtualPad};
use crate::session::{HUMAN, Session, autopilot_shot};

#[derive(Resource)]
struct PadPlay {
    style: &'static str,
    turn: Option<(usize, u32, bool)>,
    since: f64,
    step: u8,
    shots: u32,
    over_at: Option<f64>,
    result_shot: bool,
    confirmed: Option<(f64, u32)>,
}

pub fn wanted() -> Option<&'static str> {
    match std::env::var("RINGER_PAD_AUTOPLAY").ok()?.as_str() {
        "ps" | "playstation" => Some("ps"),
        "deck" => Some("deck"),
        "" | "0" => None,
        _ => Some("xbox"),
    }
}

pub struct PadPlayPlugin {
    pub style: &'static str,
}

impl Plugin for PadPlayPlugin {
    fn build(&self, app: &mut App) {
        // Offscreen match runs have no UiKit, but `audio::ui_sounds` reads `UiEvent` unguarded and
        // panics there. Registering the (empty) message keeps this test driver running; the real
        // fix belongs in audio.rs (run_if the message exists).
        if !app.world().contains_resource::<Messages<crate::ui::UiEvent>>() {
            app.add_message::<crate::ui::UiEvent>();
        }
        app.insert_resource(PadPlay { style: self.style, turn: None, since: 0.0, step: 0, shots: 0, over_at: None, result_shot: false, confirmed: None })
            .add_systems(Startup, connect)
            .add_systems(PreUpdate, sim::flush.before(bevy::input::InputSystems))
            .add_systems(Update, drive.after(crate::session::SessionSet));
    }
}

fn connect(mut commands: Commands, mut out: MessageWriter<GamepadConnectionEvent>, p: Res<PadPlay>) {
    let ids = match p.style {
        "ps" => sim::DUALSENSE,
        "deck" => sim::DECK,
        _ => sim::XBOX,
    };
    if p.style == "deck" {
        commands.insert_resource(super::actions::OnDeck(true));
    }
    sim::connect_cmd(&mut commands, &mut out, ids);
    info!("ringer: pad autoplay with a virtual {} pad", ids.2);
}

fn shoot_png(commands: &mut Commands, cfg: &crate::Config, stats: &crate::Stats, name: String) {
    if let (Some(out), Some(target)) = (&cfg.out, &stats.target) {
        info!("ringer: moment {name}");
        commands.spawn(Screenshot::image(target.clone())).observe(save_to_disk(format!("{out}/{name}.png")));
    }
}

#[allow(clippy::too_many_arguments)]
fn drive(
    mut commands: Commands,
    mut p: ResMut<PadPlay>,
    pad: Option<ResMut<VirtualPad>>,
    shot: Res<PadShot>,
    s: Res<Session>,
    time: Res<Time>,
    cfg: Res<crate::Config>,
    stats: Res<crate::Stats>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut pad) = pad else { return };
    let t = time.elapsed_secs_f64();
    if let Some((at, generation)) = p.confirmed {
        if s.generation != generation {
            info!("ringer: pad play again ok (new match, generation {})", s.generation);
            p.confirmed = Some((f64::INFINITY, s.generation));
        } else if at.is_infinite() || t - at > 1.0 {
            pad.neutral();
        }
        if at.is_infinite() || t - at > 1.2 {
            exit.write(AppExit::Success);
        }
        return;
    }
    match s.m.phase {
        Phase::GameOver => {
            let over = *p.over_at.get_or_insert(t);
            // Wake the focus layer with a d-pad tap (a pad user always has focus).
            pad.press(GamepadButton::DPadDown, (1.0..1.1).contains(&(t - over)));
            if !p.result_shot && t - over > 3.0 {
                p.result_shot = true;
                let name = format!("pad-result-{}", p.style);
                shoot_png(&mut commands, &cfg, &stats, name);
            }
            if p.result_shot && t - over > 3.4 {
                pad.press(GamepadButton::South, true);
                p.confirmed = Some((t, s.generation));
            }
        }
        Phase::Aim if s.m.current == HUMAN => {
            let key = (s.m.current, s.m.shots_taken, s.m.first_shot_of_turn);
            if p.turn != Some(key) {
                p.turn = Some(key);
                p.since = t;
                p.step = 0;
                pad.neutral();
            }
            let el = t - p.since;
            let want = autopilot_shot(&s.m);
            match p.step {
                // Let the camera settle, then nudge the stick a touch (engages the pad prompts).
                0 if el > 0.3 => {
                    pad.axis(bevy::input::gamepad::GamepadAxis::LeftStickX, 0.3);
                    p.step = 1;
                }
                1 => {
                    pad.axis(bevy::input::gamepad::GamepadAxis::LeftStickX, 0.0);
                    pad.button(GamepadButton::RightTrigger2, sim::trigger_raw(want.power));
                    p.step = 2;
                }
                2 => {
                    pad.button(GamepadButton::RightTrigger2, 0.0);
                    p.step = 3;
                }
                3 if el > if p.shots == 0 { 1.0 } else { 0.6 } => {
                    if p.shots == 0 {
                        let name = format!("pad-aim-{}", p.style);
                        shoot_png(&mut commands, &cfg, &stats, name);
                    }
                    p.step = 4;
                }
                4 if el > if p.shots == 0 { 1.15 } else { 0.65 } => {
                    info!("ringer: pad shoots aim {:?} power {:.4}", shot.aim(), shot.power());
                    pad.press(GamepadButton::South, true);
                    p.step = 5;
                    p.shots += 1;
                }
                5 => {
                    pad.press(GamepadButton::South, false);
                    p.step = 6;
                }
                _ => {}
            }
        }
        _ => {
            p.turn = None;
            pad.neutral();
        }
    }
}
