//! `RINGER_PAD_TOUR=xbox|ps|deck` with `--tour --out DIR`: the shell walked with the virtual pad
//! only (sim.rs), no clicks. From Home it moves the focus ring with d-pad presses, reading
//! [`FocusState`] after each, until the Marble Mountain card ("home:race") has focus, presses
//! Confirm, then drives the race with the pad: ringer-core's bot decides each frame and its
//! steer/throttle/jump go out as stick, triggers and South (the pad's real road through the
//! action layer's Race set). Screenshots at the card's focus, the start, mid-race and the
//! results; then Back (East) leaves to Home, a last shot, exit. Nothing touches the desktop.

use bevy::{
    input::gamepad::{GamepadAxis, GamepadButton, GamepadConnectionEvent},
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
    ui::{ComputedNode, UiGlobalTransform},
};

use super::sim::{self, VirtualPad};
use super::{ActiveActionSet, FocusState};
use crate::race_mode::{RacePhase, RaceRun};
use crate::screens::Screen;
use crate::ui::Widget;

const TARGET: &str = "home:race";

pub fn wanted() -> Option<&'static str> {
    match std::env::var("RINGER_PAD_TOUR").ok()?.as_str() {
        "ps" | "playstation" => Some("ps"),
        "deck" => Some("deck"),
        "" | "0" => None,
        _ => Some("xbox"),
    }
}

#[derive(Resource, Default)]
struct PadTour {
    style: &'static str,
    step: u8,
    /// Seconds into the current step.
    t: f32,
    /// D-pad presses made while finding the card.
    presses: u32,
    /// Frames left on the current d-pad press / release.
    hold: u32,
    jump_frames: u32,
    /// Frames into the current step.
    frames: u32,
    finished_at: Option<f32>,
    mid_shot: bool,
    results_shot: bool,
    path: Vec<String>,
}

pub struct PadTourPlugin {
    pub style: &'static str,
}

impl Plugin for PadTourPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PadTour { style: self.style, ..default() })
            .add_systems(Startup, connect)
            .add_systems(PreUpdate, sim::flush.before(bevy::input::InputSystems))
            .add_systems(Update, drive.before(crate::ui::UiSet));
    }
}

fn connect(mut commands: Commands, mut out: MessageWriter<GamepadConnectionEvent>, p: Res<PadTour>) {
    let ids = match p.style {
        "ps" => sim::DUALSENSE,
        "deck" => sim::DECK,
        _ => sim::XBOX,
    };
    if p.style == "deck" {
        commands.insert_resource(super::actions::OnDeck(true));
    }
    sim::connect_cmd(&mut commands, &mut out, ids);
    info!("ringer: pad tour with a virtual {} pad", ids.2);
}

fn snap(commands: &mut Commands, cfg: &crate::Config, stats: &crate::Stats, name: &str) {
    if let (Some(out), Some(target)) = (&cfg.out, &stats.target) {
        info!("ringer: pad tour screenshot {name}");
        commands.spawn(Screenshot::image(target.clone())).observe(save_to_disk(format!("{out}/{name}.png")));
    }
}

fn fail(p: &mut PadTour, exit: &mut MessageWriter<AppExit>, why: &str) {
    error!("ringer: pad tour FAILED at step {}: {why} (path {:?})", p.step, p.path);
    exit.write(AppExit::error());
    p.step = 99;
}

fn next(p: &mut PadTour) {
    p.step += 1;
    p.t = 0.0;
    p.frames = 0;
}

#[allow(clippy::too_many_arguments)]
fn drive(
    mut commands: Commands,
    mut p: ResMut<PadTour>,
    pad: Option<ResMut<VirtualPad>>,
    time: Res<Time<Real>>,
    cfg: Res<crate::Config>,
    stats: Res<crate::Stats>,
    state: Res<State<Screen>>,
    focus: Res<FocusState>,
    set: Res<ActiveActionSet>,
    table: Option<Res<crate::scene_ready::SceneReady>>,
    run: Option<Res<RaceRun>>,
    widgets: Query<(Entity, &Widget, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut pad) = pad else { return };
    p.t += time.delta_secs();
    p.frames += 1;
    match p.step {
        // Home, the table drawn, pipelines warm.
        0 => {
            if *state.get() == Screen::Home && crate::scene_ready::SceneReady::is_ready(table.as_deref()) && p.t > 4.0 {
                next(&mut *p);
            } else if p.t > 90.0 {
                fail(&mut *p, &mut exit, "Home never ready");
            }
        }
        // Move focus to the Marble Mountain card with the d-pad, closed loop.
        1 => {
            if p.hold > 0 {
                p.hold -= 1;
                if p.hold == 6 {
                    pad.neutral();
                }
                return;
            }
            let pos = |e: Entity| widgets.get(e).ok().map(|(_, _, n, g, _)| g.translation * n.inverse_scale_factor());
            let target = widgets.iter().find(|(_, w, _, _, v)| v.get() && w.action == TARGET).map(|(e, ..)| e);
            let Some(target) = target else { return fail(&mut *p, &mut exit, "no visible home:race card") };
            let focused = focus.focused.and_then(|e| widgets.get(e).ok().map(|(e, w, ..)| (e, w.action.clone())));
            if let Some((e, a)) = &focused {
                if p.path.last() != Some(a) {
                    p.path.push(a.clone());
                }
                if *e == target {
                    info!("ringer: pad tour focus on {TARGET} after {} d-pad presses: {:?} (ring {})", p.presses, p.path, focus.ring);
                    snap(&mut commands, &cfg, &stats, "pad-home-race-focus");
                    next(&mut *p);
                    return;
                }
            }
            if p.presses >= 30 {
                return fail(&mut *p, &mut exit, "focus never reached home:race in 30 presses");
            }
            let dir = match (focused.as_ref().and_then(|(e, _)| pos(*e)), pos(target)) {
                (Some(from), Some(to)) => {
                    let d = to - from;
                    if d.y.abs() >= d.x.abs() {
                        if d.y > 0.0 { GamepadButton::DPadDown } else { GamepadButton::DPadUp }
                    } else if d.x > 0.0 {
                        GamepadButton::DPadRight
                    } else {
                        GamepadButton::DPadLeft
                    }
                }
                // No focus yet: any direction wakes the ring.
                _ => GamepadButton::DPadDown,
            };
            info!("ringer: pad tour presses {dir:?} (focus {:?})", focused.as_ref().map(|f| f.1.as_str()));
            pad.press(dir, true);
            p.presses += 1;
            p.hold = 14;
        }
        // Confirm on the card.
        // (Frame counts, not seconds: the first frames can take 150 ms each while pipelines compile.)
        2 => {
            if p.frames > 20 && p.frames <= 26 {
                pad.press(GamepadButton::South, true);
            } else if p.frames > 26 {
                info!("ringer: pad tour pressed Confirm (South) on {TARGET}");
                pad.neutral();
                next(&mut *p);
            }
        }
        // The race is up; shoot the countdown once the course's pipelines have compiled.
        3 => {
            if *state.get() != crate::screens::race::RACE || run.is_none() {
                if p.t > 10.0 {
                    fail(&mut *p, &mut exit, "Confirm on the card did not open Marble Mountain");
                }
                return;
            }
            if p.t > 2.5 {
                snap(&mut commands, &cfg, &stats, "pad-race-start");
                next(&mut *p);
            }
        }
        // Drive with the pad: the bot's decision this frame, as stick, triggers and South.
        4 => {
            let Some(run) = run else { return fail(&mut *p, &mut exit, "race gone mid-run") };
            if run.phase == RacePhase::Finished {
                pad.neutral();
                p.finished_at = Some(p.t);
                info!("ringer: pad tour finished the race in {:.2} s (action set {:?})", run.race_time(), set.current());
                next(&mut *p);
                return;
            }
            if run.phase == RacePhase::Racing {
                let i = ringer_core::race::bot(&run.st, 0.0, false, false);
                pad.axis(GamepadAxis::LeftStickX, (i.steer as f32).clamp(-1.0, 1.0));
                pad.button(GamepadButton::RightTrigger2, if i.throttle > 0.0 { 1.0 } else { 0.0 });
                pad.button(GamepadButton::LeftTrigger2, if i.throttle < 0.0 { 1.0 } else { 0.0 });
                if i.jump && p.jump_frames == 0 {
                    p.jump_frames = 3;
                }
                pad.press(GamepadButton::South, p.jump_frames > 0);
                p.jump_frames = p.jump_frames.saturating_sub(1);
                pad.press(GamepadButton::North, i.respawn);
                if !p.mid_shot && run.race_time() > 20.0 {
                    p.mid_shot = true;
                    info!("ringer: pad tour mid-race at {:.1} s, action set {:?}, section progress s={:.1}", run.race_time(), set.current(), run.st.s);
                    snap(&mut commands, &cfg, &stats, "pad-race-mid");
                }
            }
            if p.t > 240.0 {
                fail(&mut *p, &mut exit, "the pad-driven race did not finish in 240 s");
            }
        }
        // Results, then Back (East) to leave.
        5 => {
            if p.t > 3.0 && !p.results_shot {
                snap(&mut commands, &cfg, &stats, "pad-race-results");
                p.results_shot = true;
                p.hold = 0;
            } else if p.results_shot {
                p.hold += 1;
                if p.hold > 10 && p.hold <= 16 {
                    pad.press(GamepadButton::East, true);
                } else if p.hold > 16 {
                    info!("ringer: pad tour pressed Back (East) on the results");
                    pad.neutral();
                    next(&mut *p);
                }
            }
        }
        6 => {
            if *state.get() == Screen::Home && run.is_none() {
                if p.t > 1.5 {
                    snap(&mut commands, &cfg, &stats, "pad-home-after-race");
                    next(&mut *p);
                }
            } else if p.t > 10.0 {
                fail(&mut *p, &mut exit, "Back on the results did not return Home");
            }
        }
        7 => {
            if p.t > 1.0 {
                info!("ringer: pad tour done");
                exit.write(AppExit::Success);
                next(&mut *p);
            }
        }
        _ => {}
    }
}
