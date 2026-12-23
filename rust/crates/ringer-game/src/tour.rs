//! `--tour --out DIR`: walks the game shell offscreen the way a person would and screenshots
//! each screen into DIR: Home, Play setup, a match on each of the seven fields, Settings, the
//! Tower (select, ladder, versus, a floor), the pause menu. Input is synthetic and in-app only:
//! cursor moves and mouse clicks at a widget's on-screen centre (so the UI kit's own hit
//! testing and focus run), Escape through keyboard messages, and the human's shots as
//! `ShotIntent`s (the autopilot's). Nothing touches the desktop; the run is silent.

use bevy::{
    input::{ButtonState, keyboard::{Key, KeyboardInput}, mouse::MouseButtonInput},
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
    ui::UiGlobalTransform,
    window::CursorMoved,
};
use ringer_core::Phase;

use crate::screens::Screen;
use crate::session::{Session, ShotIntent, autopilot_shot};
use crate::ui::{Widget, WidgetKind};
use crate::view::SceneAssets;

#[derive(Clone, Debug)]
enum Step {
    /// Frames to wait.
    Wait(u32),
    /// Seconds to wait (the first screen: pipelines compile in the background on a fast GPU).
    Secs(f32),
    /// Until the field for the session's arena is built (and some frames to settle).
    Field,
    /// Until this screen is showing.
    On(Screen),
    /// Click the widget with this action (`action#i` = the i-th chip of a row).
    Click(&'static str),
    Key(KeyCode),
    /// Hold a key down for this many frames.
    Hold(KeyCode, u32),
    /// Start / stop saving every frame to `OUT/frames/NNNNNN.png` (RINGER_TOUR_RECORD).
    Rec(bool),
    /// The person shoots (the autopilot's shot), then frames pass.
    Shoot,
    /// Until a person on this device is to aim (pass and play: either seat).
    Aim,
    Snap(&'static str),
    /// Hand the shell's race to ringer-core's bot (during the countdown: the run is the bot's).
    RaceBot,
    /// Until the race clock passes this many seconds.
    RaceAt(f64),
    /// Until the race is finished.
    RaceDone,
    /// Click the race's Leave button (the results card's, else the HUD's).
    ClickRaceLeave,
    Exit,
}

fn script() -> Vec<Step> {
    use Step::*;
    // RINGER_TOUR_TAIL=race: only Marble Mountain, straight from Home (the last part of a tour
    // taken in parts).
    if std::env::var("RINGER_TOUR_TAIL").is_ok_and(|v| v.trim() == "race") {
        let mut s = vec![On(Screen::Home), Field, Secs(4.0)];
        s.extend(race_steps());
        return s;
    }
    // RINGER_TOUR_RECORD=1: a trailer take, every frame saved on a fixed 30 fps game clock
    // (capture.sh record-* jobs; scripts/store-shots/trailer.sh joins and encodes them).
    if record() {
        // One take per process (RINGER_TOUR_RECORD_TAKE=home, a field number 1-7, or race):
        // Dozen in WSL runs out of descriptor memory after a few screens in one run.
        let take = std::env::var("RINGER_TOUR_RECORD_TAKE").unwrap_or_else(|_| "home".into());
        let mut s = vec![On(Screen::Home), Field, Secs(4.0)];
        // Waits are in frames of a 30 fps take.
        let k = (crate::film::fps() / 30.0).round().max(1.0) as u32;
        let secs = |name: &str, or: f64| crate::film::var(name).and_then(|v| v.parse().ok()).unwrap_or(or);
        match take.trim() {
            "home" => s.extend([Rec(true), Wait(75 * k), Rec(false)]),
            "race" => s.extend([Click("home:race"), On(crate::screens::race::RACE), RaceBot, RaceAt(secs("RINGER_FILM_FROM", 4.0)), Rec(true), RaceAt(secs("RINGER_FILM_TO", 14.0)), Rec(false)]),
            n => {
                let f = n.parse::<usize>().unwrap_or(1).clamp(1, 7) - 1;
                let pick: &'static str = Box::leak(format!("play.arena#{f}").into_boxed_str());
                s.extend([Click("home:quick"), On(Screen::Play), Wait(5), Click(pick), Field, Wait(10), Click("play.go"), On(Screen::Match), Field, Wait(20), Aim, Rec(true), Wait(40 * k), Shoot, Wait(130 * k), Rec(false)]);
            }
        }
        s.extend([Wait(10), Exit]);
        return s;
    }
    // RINGER_TOUR_PHOTO=1: a quick match, the pause menu, photo mode (the camera turned, tilted
    // and zoomed by held keys), a saved photo and back to the pause menu.
    if std::env::var("RINGER_TOUR_PHOTO").is_ok_and(|v| v.trim() == "1") {
        return vec![
            On(Screen::Home), Field, Secs(4.0), Click("home:quick"), On(Screen::Play), Wait(10), Click("play.arena#6"), Field, Wait(10), Click("play.go"), On(Screen::Match), Field, Wait(30),
            Snap("photo-0-match"), Key(KeyCode::Escape), Wait(15), Snap("photo-1-pause"), Click("pause.photo"), Wait(15), Snap("photo-2-enter"),
            Hold(KeyCode::ArrowLeft, 45), Hold(KeyCode::ArrowDown, 20), Hold(KeyCode::KeyR, 40), Wait(10), Snap("photo-3-moved"),
            Key(KeyCode::Space), Wait(30), Snap("photo-4-saved"), Key(KeyCode::Escape), Wait(15), Snap("photo-5-back"), Wait(10), Exit,
        ];
    }
    // RINGER_TOUR_HOTSEAT=1: a pass-and-play match on the Back Lawn, both seats shooting in
    // turn, the aim screen of each turn and the result screenshotted.
    if std::env::var("RINGER_TOUR_HOTSEAT").is_ok_and(|v| v.trim() == "1") {
        let mut s = vec![On(Screen::Home), Field, Secs(4.0), Click("home:quick"), On(Screen::Play), Wait(10), Click("play.mode#1"), Wait(10), Click("play.arena#2"), Field, Wait(20), Snap("hotseat-setup"), Click("play.go"), On(Screen::Match), Field, Wait(30)];
        for name in ["hotseat-turn-1", "hotseat-turn-2", "hotseat-turn-3", "hotseat-turn-4"] {
            s.extend([Aim, Wait(20), Snap(name), Shoot]);
        }
        s.extend([Wait(20), Exit]);
        return s;
    }
    let mut s = vec![On(Screen::Home), Field, Secs(4.0), Snap("home"), Click("home:quick"), On(Screen::Play), Wait(20), Snap("play-setup"), Key(KeyCode::ArrowDown), Wait(6), Key(KeyCode::ArrowRight), Wait(10), Snap("play-focus")];
    // A match on every field: pick it in the setup (the field behind follows), play, shoot.
    let names = ["desk", "culdesac", "grass", "sand", "ice", "gravel", "minigolf"];
    // RINGER_TOUR_ARENAS=5,6,7 plays only those fields (1-based), RINGER_TOUR_TAIL=0 skips the
    // pause/settings/tower/race part: a driver that cannot hold the whole tour in one process
    // (Dozen in WSL runs out of memory after about seven screens) takes it in parts.
    let pick_only: Option<Vec<usize>> = std::env::var("RINGER_TOUR_ARENAS").ok().map(|v| v.split(',').filter_map(|x| x.trim().parse::<usize>().ok()).collect());
    let tail = std::env::var("RINGER_TOUR_TAIL").map(|v| v.trim() != "0").unwrap_or(true);
    let mut first = true;
    for (i, n) in names.iter().enumerate() {
        if pick_only.as_ref().is_some_and(|p| !p.contains(&(i + 1))) {
            continue;
        }
        if !std::mem::take(&mut first) {
            s.extend([Key(KeyCode::Escape), Wait(10), Click("pause.quit"), On(Screen::Home), Wait(5), Click("home:quick"), On(Screen::Play), Wait(5)]);
        }
        let pick: &'static str = Box::leak(format!("play.arena#{i}").into_boxed_str());
        let snap: &'static str = Box::leak(format!("arena-{}-{n}", i + 1).into_boxed_str());
        // The setup screen shows the picked field round its edge (its scenery), before a match
        // that may stall the tour on a slow driver.
        let setup: &'static str = Box::leak(format!("setup-{}-{n}", i + 1).into_boxed_str());
        s.extend([Click(pick), Field, Wait(20), Snap(setup), Click("play.go"), On(Screen::Match), Field, Wait(30), Shoot, Snap(snap)]);
    }
    if !tail {
        s.extend([Wait(20), Exit]);
        return s;
    }
    s.extend([
        Key(KeyCode::Escape),
        Wait(15),
        Snap("pause"),
        // Pad/keyboard focus in the pause menu (FocusPause adopted by the shell).
        Key(KeyCode::ArrowDown),
        Wait(8),
        Snap("pause-focus"),
        Click("pause.quit"),
        On(Screen::Home),
        Wait(5),
        Click("home:settings"),
        On(Screen::Settings),
        Wait(15),
        Snap("settings"),
        // The focus ring from the keyboard (the pad's road): down the left panel.
        Key(KeyCode::ArrowDown),
        Wait(6),
        Key(KeyCode::ArrowDown),
        Wait(10),
        Snap("settings-focus"),
        Key(KeyCode::Escape),
        On(Screen::Home),
        Wait(5),
        Click("home:tower"),
        On(Screen::TowerSelect),
        Wait(15),
        Snap("tower-select"),
        Click("tower.climb"),
        On(Screen::Tower),
        Field,
        Wait(15),
        Snap("tower-ladder"),
        Click("tower.fight"),
        On(Screen::Versus),
        Wait(15),
        Snap("tower-versus"),
        Click("tower.begin"),
        On(Screen::Match),
        Field,
        Wait(30),
        Snap("tower-floor"),
        Key(KeyCode::Escape),
        Wait(10),
        Click("pause.quit"),
        On(Screen::Home),
        Wait(5),
    ]);
    s.extend(race_steps());
    s
}

/// Marble Mountain from Home, and back, then the end of the tour.
/// RINGER_TOUR_RECORD=1: the trailer's takes on a fixed clock.
fn record() -> bool {
    std::env::var("RINGER_TOUR_RECORD").is_ok_and(|v| v.trim() == "1")
}

fn race_steps() -> Vec<Step> {
    use Step::*;
    vec![
        Click("home:race"),
        On(crate::screens::race::RACE),
        RaceBot,
        Secs(6.0),
        Snap("race"),
        RaceAt(20.0),
        Snap("race-mid"),
        RaceDone,
        Secs(3.0),
        Snap("race-results"),
        ClickRaceLeave,
        On(Screen::Home),
        Wait(15),
        Snap("home-after-race"),
        Wait(20),
        Exit,
    ]
}

#[derive(Resource)]
struct Tour {
    steps: Vec<Step>,
    at: usize,
    wait: u32,
    since: u32,
    shot_frames: u32,
    waited: f32,
    step_t: f32,
    /// Pipelines compiling and when that count last changed (Field steps wait while it moves).
    pipes: usize,
    pipes_t: f32,
    /// Recording (every frame saved) and the next frame's number.
    rec: bool,
    frame: u32,
}

pub struct TourPlugin;

impl Plugin for TourPlugin {
    fn build(&self, app: &mut App) {
        if record() {
            // The game clock steps 1/30 s (RINGER_FILM_FPS) a frame however slow the capture: smooth video.
            app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f64(1.0 / crate::film::fps())));
        }
        app.add_plugins(crate::film::FilmPlugin);
        app.insert_resource(Tour { steps: script(), at: 0, wait: 0, since: 0, shot_frames: 0, waited: 0.0, step_t: 0.0, pipes: 0, pipes_t: 0.0, rec: false, frame: 0 }).add_systems(Update, run_tour.before(crate::ui::UiSet));
    }
}

#[allow(clippy::too_many_arguments)]
fn run_tour(
    mut commands: Commands,
    mut tour: ResMut<Tour>,
    cfg: Res<crate::Config>,
    stats: Res<crate::Stats>,
    time: Res<Time<Real>>,
    state: Res<State<Screen>>,
    s: Res<Session>,
    (scene, table): (Option<Res<SceneAssets>>, Option<Res<crate::scene_ready::SceneReady>>),
    (widgets, mut select): (Query<(&Widget, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>, MessageWriter<crate::ui::UiSelect>),
    mut cursor: MessageWriter<CursorMoved>,
    mut mouse: MessageWriter<MouseButtonInput>,
    mut keys: MessageWriter<KeyboardInput>,
    mut shots: MessageWriter<ShotIntent>,
    mut exit: MessageWriter<AppExit>,
    (mut film, pixel): (ResMut<crate::film::Film>, Option<Res<crate::pixel_view::PixelView>>),
    (mut race, race_buttons): (Option<ResMut<crate::race_mode::RaceRun>>, Query<(&crate::race_mode::controls::RaceButton, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>),
) {
    // Recording: this frame, whatever the step.
    film.on = tour.rec;
    if tour.rec {
        if let (Some(out), Some(target)) = (&cfg.out, &stats.target) {
            let path = format!("{out}/frames/{:06}.png", tour.frame);
            if tour.frame == 0 {
                let _ = std::fs::create_dir_all(format!("{out}/frames"));
            }
            commands.spawn(Screenshot::image(film.image(target, pixel.as_deref()))).observe(save_to_disk(path));
            tour.frame += 1;
            film.frame = tour.frame;
        }
    }
    let Some(step) = tour.steps.get(tour.at).cloned() else { return };
    tour.since += 1;
    tour.step_t += time.delta_secs();
    // A step that never completes (a minute of real time, or 20k frames) is a failure worth
    // seeing, not a hang.
    // (Waiting for the person's turn can take the bot several capturing shots: longer.)
    // A field compiling its pipelines (a slow first compile, DX12) is the table gate's to judge:
    // it opens by itself after MAX_WAIT_S without progress, so the tour waits for it, up to ten
    // minutes. (Counting pipelines here as well gave up first on a DX12 run with FXC.)
    let pipes = table.as_ref().map(|t| t.waiting).unwrap_or(0);
    if pipes != tour.pipes {
        tour.pipes = pipes;
        tour.pipes_t = tour.step_t;
    }
    let gate_shut = table.as_ref().is_some_and(|t| !t.ready);
    // (The frame the gate opens the step completes below: not stuck.)
    let field_up = scene.as_ref().is_some_and(|a| a.arena == s.setup.arena) && crate::scene_ready::SceneReady::is_ready(table.as_deref());
    let compiling = matches!(step, Step::Field) && (gate_shut || field_up) && tour.step_t < 600.0;
    if matches!(step, Step::Field) && tour.since % 600 == 0 && gate_shut {
        info!("ringer: tour waiting for the table, {:.0} s, {} pipelines compiling (count last changed at {:.0} s)", tour.step_t, pipes, tour.pipes_t);
    }
    let limit = if matches!(step, Step::Shoot | Step::Aim | Step::RaceDone) { 240.0 } else { 60.0 };
    if (tour.step_t > limit && !compiling) || (tour.since > 20_000 && !compiling) {
        error!("ringer: tour stuck at step {} {:?} (screen {:?})", tour.at, step, state.get());
        exit.write(AppExit::error());
        tour.at = usize::MAX;
        return;
    }
    let window = Entity::PLACEHOLDER;
    let done = match step {
        Step::Wait(n) => {
            tour.wait += 1;
            tour.wait >= n
        }
        Step::Secs(t) => {
            tour.wait += 1;
            tour.waited += time.delta_secs();
            tour.waited >= t
        }
        // The field built and drawn (the loading cover gone).
        Step::Field => scene.as_ref().is_some_and(|a| a.arena == s.setup.arena) && crate::scene_ready::SceneReady::is_ready(table.as_deref()) && tour.since > 10,
        Step::On(sc) => *state.get() == sc,
        Step::Click(spec) => {
            let (action, idx) = match spec.split_once('#') {
                Some((a, i)) => (a, i.parse::<usize>().ok()),
                None => (spec, None),
            };
            // An indexed pick on a stepper (no chip to click): select it as a hand would.
            let stepper = widgets.iter().any(|(w, _, _, vis)| vis.get() && w.action == action && matches!(w.kind, WidgetKind::Stepper { .. }));
            if let (Some(i), true) = (idx, stepper) {
                select.write(crate::ui::UiSelect { action: action.to_string(), idx: i });
                info!("ringer: tour picks {spec}");
                true
            } else {
                let hit = widgets.iter().find(|(w, _, _, vis)| {
                    vis.get() && w.action == action && match (idx, &w.kind) {
                        (Some(i), WidgetKind::Chip { idx, .. }) => *idx == i,
                        (None, _) => true,
                        _ => false,
                    }
                });
                match hit {
                    Some((_, node, gt, _)) => {
                        let p = gt.translation * node.inverse_scale_factor();
                        cursor.write(CursorMoved { window, position: p, delta: None });
                        mouse.write(MouseButtonInput { button: MouseButton::Left, state: ButtonState::Pressed, window });
                        mouse.write(MouseButtonInput { button: MouseButton::Left, state: ButtonState::Released, window });
                        info!("ringer: tour clicks {spec} at {p:?}");
                        true
                    }
                    None => false,
                }
            }
        }
        Step::Rec(on) => {
            tour.rec = on;
            // The game time too (the fixed clock: Real and Virtual agree), for the audio cut.
            info!("ringer: tour recording {on} at frame {} game time {:.4}", tour.frame, time.elapsed_secs_f64());
            true
        }
        Step::Hold(k, n) => {
            let first = tour.wait == 0;
            tour.wait += 1;
            let last = tour.wait >= n;
            if first || last {
                let st = if first { ButtonState::Pressed } else { ButtonState::Released };
                keys.write(KeyboardInput { key_code: k, logical_key: Key::Escape, state: st, text: None, repeat: false, window });
            }
            last
        }
        Step::Key(k) => {
            for st in [ButtonState::Pressed, ButtonState::Released] {
                keys.write(KeyboardInput { key_code: k, logical_key: Key::Escape, state: st, text: None, repeat: false, window });
            }
            true
        }
        Step::Shoot => {
            if tour.shot_frames == 0 {
                if s.human_to_aim() {
                    // Whoever is up (in pass and play that is either seat).
                    let shot = crate::film::direct(&s, autopilot_shot(&s.m));
                    shots.write(ShotIntent { seat: s.m.current, shot });
                    tour.shot_frames = 1;
                }
                // The bot opens on some fields: wait for the person's turn.
                s.m.phase == Phase::GameOver
            } else {
                // Mid-roll, about half a second in.
                tour.shot_frames += 1;
                tour.shot_frames > 30
            }
        }
        Step::Aim => s.human_to_aim() || s.m.phase == Phase::GameOver,
        Step::Snap(name) => {
            if let (Some(out), Some(target)) = (&cfg.out, &stats.target) {
                let path = format!("{out}/{name}.png");
                info!("ringer: tour screenshot {path}");
                commands.spawn(Screenshot::image(target.clone())).observe(save_to_disk(path));
            }
            true
        }
        Step::RaceBot => match race.as_mut() {
            Some(r) => {
                r.setup.driver = crate::race_mode::autoplay::first_driver();
                info!("ringer: tour hands the race to the bot (phase {:?})", r.phase);
                true
            }
            None => false,
        },
        Step::RaceAt(t) => race.as_ref().is_some_and(|r| r.phase == crate::race_mode::RacePhase::Racing && r.race_time() >= t),
        Step::RaceDone => match race.as_ref() {
            Some(r) if r.phase == crate::race_mode::RacePhase::Finished => {
                info!("ringer: tour race finished in {:.2} s", r.race_time());
                true
            }
            _ => false,
        },
        Step::ClickRaceLeave => {
            let leave = race_buttons.iter().filter(|(b, _, _, v)| **b == crate::race_mode::controls::RaceButton::Leave && v.get()).max_by(|a, b| a.2.translation.y.total_cmp(&b.2.translation.y).reverse());
            match leave {
                Some((_, node, gt, _)) => {
                    let p = gt.translation * node.inverse_scale_factor();
                    cursor.write(CursorMoved { window, position: p, delta: None });
                    mouse.write(MouseButtonInput { button: MouseButton::Left, state: ButtonState::Pressed, window });
                    mouse.write(MouseButtonInput { button: MouseButton::Left, state: ButtonState::Released, window });
                    info!("ringer: tour clicks race Leave at {p:?}");
                    true
                }
                None => false,
            }
        }
        Step::Exit => {
            info!("ringer: tour done");
            exit.write(AppExit::Success);
            true
        }
    };
    if done {
        tour.at += 1;
        tour.wait = 0;
        tour.since = 0;
        tour.shot_frames = 0;
        tour.waited = 0.0;
        tour.step_t = 0.0;
    }
}
