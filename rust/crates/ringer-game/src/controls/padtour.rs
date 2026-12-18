//! `RINGER_PAD_TOUR=xbox|ps|deck` with `--tour --out DIR`: the shell walked with the virtual pad
//! only (sim.rs), no clicks. Nothing touches the desktop.
//!
//! 1. Home: the d-pad walks the focus ring (closed loop on [`FocusState`]) to Tower (the top
//!    card), Settings (the bottom one) and Marble Mountain; at each the card and its ring must be
//!    fully on screen (the list scrolls).
//! 2. Confirm opens the race; ringer-core's bot decides each frame and its steer/throttle/jump go
//!    out as stick, triggers and South (the pad's road through the action layer's Race set).
//!    Shots at the start, mid-race (the HUD's pad glyphs) and on the results, whose focus ring
//!    must be on Race again.
//! 3. Back (East) leaves; Home must come back with Marble Mountain focused.
//! 4. Confirm races again; mid-race Start opens the pause card (focus on Resume), d-pad right to
//!    Leave race, Confirm: Home again, Marble Mountain focused.
//!
//! Any check that fails ends the run with an error exit (outcome.rs).

use bevy::{
    input::gamepad::{GamepadAxis, GamepadButton, GamepadConnectionEvent},
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
    ui::{ComputedNode, UiGlobalTransform},
};

use super::focus::FocusRing;
use super::sim::{self, VirtualPad};
use super::{ActiveActionSet, FocusState};
use crate::race_mode::controls::RaceButton;
use crate::race_mode::pause::RacePause;
use crate::race_mode::{RacePhase, RaceRun};
use crate::screens::Screen;
use crate::ui::Widget;

pub fn wanted() -> Option<&'static str> {
    match std::env::var("RINGER_PAD_TOUR").ok()?.as_str() {
        "ps" | "playstation" => Some("ps"),
        "deck" => Some("deck"),
        "" | "0" => None,
        _ => Some("xbox"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// Home up, its table drawn.
    HomeReady,
    /// D-pad to the card with this action; check it and its ring are on screen; shoot.
    Walk(&'static str, &'static str),
    /// Tap a pad button.
    Tap(GamepadButton),
    /// The race screen is up; shoot after a moment.
    RaceUp(&'static str),
    /// Drive with the bot's decisions until the finish (mid-race shot once).
    DriveToFinish,
    /// Drive until the race clock passes this many seconds.
    DriveUntil(f64),
    /// Results up, focus on Race again; shoot.
    Results,
    /// Pause card up, focus on Resume; shoot.
    Paused,
    /// Focus on the pause card's Leave.
    FocusLeave,
    /// Home is back with Marble Mountain focused; shoot.
    HomeFocused(&'static str),
    Done,
}

fn script() -> Vec<Step> {
    use GamepadButton as B;
    use Step::*;
    vec![
        HomeReady,
        Walk("home:tower", "pad-home-tower-focus"),
        Walk("home:settings", "pad-home-settings-focus"),
        Walk("home:race", "pad-home-race-focus"),
        Tap(B::South),
        RaceUp("pad-race-start"),
        DriveToFinish,
        Results,
        Tap(B::East),
        HomeFocused("pad-home-after-race"),
        Tap(B::South),
        RaceUp("pad-race2-start"),
        DriveUntil(6.0),
        Tap(B::Start),
        Paused,
        Tap(B::DPadRight),
        FocusLeave,
        Tap(B::South),
        HomeFocused("pad-home-after-leave"),
        Done,
    ]
}

#[derive(Resource)]
struct PadTour {
    style: &'static str,
    steps: Vec<Step>,
    at: usize,
    /// Seconds / frames into the current step.
    t: f32,
    frames: u32,
    /// A tap in progress: (button, frames in).
    tap: Option<(GamepadButton, u32)>,
    /// D-pad presses made while walking.
    presses: u32,
    jump_frames: u32,
    /// Frames the goal of the current step has held.
    settled: u32,
    mid_shot: bool,
    path: Vec<String>,
    /// Pipelines compiling and when that count last changed (a slow first compile, DX12).
    waiting: usize,
    waiting_since: f32,
    done: bool,
}

pub struct PadTourPlugin {
    pub style: &'static str,
}

impl Plugin for PadTourPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PadTour {
            style: self.style,
            steps: script(),
            at: 0,
            t: 0.0,
            frames: 0,
            tap: None,
            presses: 0,
            jump_frames: 0,
            settled: 0,
            mid_shot: false,
            path: Vec::new(),
            waiting: 0,
            waiting_since: 0.0,
            done: false,
        })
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

fn next(p: &mut PadTour) {
    p.at += 1;
    p.t = 0.0;
    p.frames = 0;
    p.settled = 0;
    p.presses = 0;
    p.path.clear();
}

/// `inner` lies inside `outer` (with a pixel of slack for rounding).
fn inside(inner: Rect, outer: Rect) -> bool {
    inner.min.x >= outer.min.x - 1.0 && inner.min.y >= outer.min.y - 1.0 && inner.max.x <= outer.max.x + 1.0 && inner.max.y <= outer.max.y + 1.0
}

type WidgetQ<'w, 's> = Query<'w, 's, (Entity, &'static Widget, &'static ComputedNode, &'static UiGlobalTransform, &'static InheritedVisibility)>;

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
    (run, paused, buttons): (Option<Res<RaceRun>>, Option<Res<RacePause>>, Query<&RaceButton>),
    widgets: WidgetQ,
    ring: Query<(&Node, &Visibility), With<FocusRing>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut pad) = pad else { return };
    if p.done {
        return;
    }
    p.t += time.delta_secs();
    p.frames += 1;
    let Some(step) = p.steps.get(p.at).copied() else { return };
    let mut fail = |p: &mut PadTour, why: &str| {
        error!("ringer: pad tour FAILED at step {} {:?}: {why} (path {:?})", p.at, step, p.path);
        exit.write(AppExit::error());
        p.done = true;
    };
    // A slow first compile (DX12) may hold Home for a long while: fine while the pipeline count
    // still moves within the table gate's own patience.
    let waiting = table.as_ref().map(|t| t.waiting).unwrap_or(0);
    if waiting != p.waiting {
        p.waiting = waiting;
        p.waiting_since = p.t;
    }
    let stalled = f64::from(p.t - p.waiting_since) > crate::scene_ready::MAX_WAIT_S + 10.0;
    // A tap: down for 6 frames, up for 8.
    if let Some((b, n)) = p.tap {
        pad.press(b, n < 6);
        p.tap = if n >= 14 { None } else { Some((b, n + 1)) };
        return;
    }
    let view = Rect::new(0.0, 0.0, cfg.width as f32, cfg.height as f32);
    let rect_of = |e: Entity| focus.live.iter().find(|l| l.entity == e).map(|l| l.rect);
    let ring_rect = || {
        ring.single().ok().filter(|(_, v)| **v != Visibility::Hidden).and_then(|(n, _)| match (n.left, n.top, n.width, n.height) {
            (Val::Px(l), Val::Px(t), Val::Px(w), Val::Px(h)) => Some(Rect::new(l, t, l + w, t + h)),
            _ => None,
        })
    };
    let focused_action = focus.focused.and_then(|e| widgets.get(e).ok().map(|(_, w, ..)| w.action.clone()));
    let focused_button = focus.focused.and_then(|e| buttons.get(e).ok().copied());
    match step {
        Step::HomeReady => {
            if *state.get() == Screen::Home && crate::scene_ready::SceneReady::is_ready(table.as_deref()) && p.t > 4.0 {
                next(&mut p);
            } else if p.t > 600.0 || (p.t > 90.0 && stalled) {
                fail(&mut p, "Home never ready");
            }
        }
        Step::Walk(target_action, shot) => {
            let target = widgets.iter().find(|(_, w, _, _, v)| v.get() && w.action == target_action).map(|(e, ..)| e);
            let Some(target) = target else { return fail(&mut p, "target card not on screen") };
            if let Some(a) = &focused_action {
                if p.path.last() != Some(a) {
                    p.path.push(a.clone());
                }
            }
            if focus.focused == Some(target) {
                // Let the list scroll and the ring settle, then check both are on screen.
                p.settled += 1;
                if p.settled < 20 {
                    return;
                }
                let (Some(card), Some(ring)) = (rect_of(target), ring_rect()) else { return fail(&mut p, "no focus ring on the card") };
                info!("ringer: pad tour focus on {target_action} after {} d-pad presses {:?}: card {card:?} ring {ring:?}", p.presses, p.path);
                if !inside(card, view) {
                    return fail(&mut p, &format!("card {target_action} not fully on screen: {card:?}"));
                }
                if !inside(ring, view) || !inside(card, ring) {
                    return fail(&mut p, &format!("ring {ring:?} cut off or not round the card {card:?}"));
                }
                snap(&mut commands, &cfg, &stats, shot);
                next(&mut p);
                return;
            }
            p.settled = 0;
            if p.presses >= 30 {
                return fail(&mut p, "focus never reached the card in 30 presses");
            }
            let pos = |e: Entity| widgets.get(e).ok().map(|(_, _, n, g, _)| g.translation * n.inverse_scale_factor());
            let dir = match (focus.focused.and_then(pos), pos(target)) {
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
            p.presses += 1;
            p.tap = Some((dir, 0));
        }
        Step::Tap(b) => {
            info!("ringer: pad tour taps {b:?} (screen {:?}, focus {:?} {:?})", state.get(), focused_action, focused_button);
            p.tap = Some((b, 0));
            next(&mut p);
        }
        Step::RaceUp(shot) => {
            if *state.get() != crate::screens::race::RACE || run.is_none() {
                if p.t > 10.0 {
                    fail(&mut p, "Confirm on the card did not open Marble Mountain");
                }
                return;
            }
            if p.t > 2.5 {
                snap(&mut commands, &cfg, &stats, shot);
                next(&mut p);
            }
        }
        Step::DriveToFinish | Step::DriveUntil(_) => {
            let Some(run) = run else { return fail(&mut p, "race gone mid-run") };
            let until = if let Step::DriveUntil(t) = step { Some(t) } else { None };
            if until.is_none() && run.phase == RacePhase::Finished {
                pad.neutral();
                info!("ringer: pad tour finished the race in {:.2} s (action set {:?})", run.race_time(), set.current());
                next(&mut p);
                return;
            }
            if let Some(t) = until {
                if run.phase == RacePhase::Racing && run.race_time() >= t {
                    pad.neutral();
                    info!("ringer: pad tour at {:.1} s into race 2 (action set {:?})", run.race_time(), set.current());
                    next(&mut p);
                    return;
                }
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
                if until.is_none() && !p.mid_shot && run.race_time() > 20.0 {
                    p.mid_shot = true;
                    info!("ringer: pad tour mid-race at {:.1} s, action set {:?}, section progress s={:.1}", run.race_time(), set.current(), run.st.s);
                    snap(&mut commands, &cfg, &stats, "pad-race-mid");
                }
            }
            if p.t > 240.0 {
                fail(&mut p, "the pad-driven race did not get there in 240 s");
            }
        }
        Step::Results => {
            if focused_button == Some(RaceButton::RaceAgain) && focus.ring && ring_rect().is_some() {
                p.settled += 1;
                if p.settled == 30 {
                    info!("ringer: pad tour results card focus on Race again, ring {:?}", ring_rect());
                    snap(&mut commands, &cfg, &stats, "pad-race-results");
                    next(&mut p);
                }
            } else if p.t > 8.0 {
                fail(&mut p, &format!("results card has no focus ring on Race again (focus {focused_button:?}, ring {})", focus.ring));
            }
        }
        Step::Paused => {
            let open = paused.as_ref().is_some_and(|x| x.open);
            if open && run.as_ref().is_some_and(|r| r.paused) && focused_button == Some(RaceButton::Resume) && ring_rect().is_some() {
                p.settled += 1;
                if p.settled == 30 {
                    let t0 = run.as_ref().map(|r| r.race_time()).unwrap_or(0.0);
                    info!("ringer: pad tour pause card up at {t0:.2} s, focus on Resume");
                    snap(&mut commands, &cfg, &stats, "pad-race-paused");
                    next(&mut p);
                }
            } else if p.t > 5.0 {
                fail(&mut p, &format!("Start did not open the pause card with focus on Resume (open {open}, focus {focused_button:?})"));
            }
        }
        Step::FocusLeave => {
            if focused_button == Some(RaceButton::Leave) {
                p.settled += 1;
                if p.settled == 10 {
                    next(&mut p);
                }
            } else if p.t > 3.0 {
                fail(&mut p, &format!("d-pad right did not move focus to Leave race (focus {focused_button:?})"));
            }
        }
        Step::HomeFocused(shot) => {
            if *state.get() == Screen::Home && run.is_none() {
                if focused_action.as_deref() == Some("home:race") && ring_rect().is_some() {
                    p.settled += 1;
                    if p.settled == 30 {
                        let ring = ring_rect().unwrap();
                        if !inside(ring, view) {
                            return fail(&mut p, &format!("ring cut off on Home: {ring:?}"));
                        }
                        info!("ringer: pad tour back Home with focus on home:race, ring {ring:?}");
                        snap(&mut commands, &cfg, &stats, shot);
                        next(&mut p);
                    }
                } else if p.t > 10.0 {
                    fail(&mut p, &format!("Home came back with focus on {focused_action:?}, not home:race"));
                }
            } else if p.t > 10.0 {
                fail(&mut p, "did not return Home");
            }
        }
        Step::Done => {
            if p.t > 1.0 {
                info!("ringer: pad tour done");
                exit.write(AppExit::Success);
                p.done = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_allows_a_pixel_of_rounding_only() {
        let view = Rect::new(0.0, 0.0, 1280.0, 720.0);
        assert!(inside(Rect::new(-0.5, 0.0, 100.0, 100.0), view));
        assert!(!inside(Rect::new(-5.0, 0.0, 100.0, 100.0), view));
        assert!(!inside(Rect::new(10.0, 650.0, 100.0, 730.0), view));
    }
}
