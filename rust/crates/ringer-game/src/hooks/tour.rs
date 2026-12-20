//! `--mode hooks --out DIR [--size 1280x800]`: walks the hooks offscreen and screenshots them:
//! Home (XP strip, Chalky, the pet marble), the profile card, the leaderboards (global and
//! around me, on the null platform's mock board), a match with the first coach tip, the stats
//! overlay after a shot (with the replay check), the instant replay, and the level-up party.
//! Same in-app synthetic input as tour.rs; nothing touches the desktop. The clock is fixed.

use bevy::{
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
        mouse::MouseButtonInput,
    },
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
    ui::{ComputedNode, UiGlobalTransform},
    window::CursorMoved,
};
use ringer_core::Phase;

use super::news::Celebrate;
use super::replay::ReplayCheck;
use crate::platform::{PlatformRes, WallClock};
use crate::screens::Screen;
use crate::session::{HUMAN, Session, ShotIntent, autopilot_shot};
use crate::ui::{Widget, WidgetKind};
use crate::view::SceneAssets;

/// Saturday 19 December 2026, 15:00 UTC (the collection tour's clock).
pub const TOUR_CLOCK_MS: i64 = 1_797_692_400_000;

#[derive(Clone, Debug)]
enum Step {
    Wait(u32),
    Secs(f32),
    Field,
    On(Screen),
    Click(&'static str),
    Key(KeyCode),
    Shoot,
    /// Until it's the person's turn again (or the match is over) and the replay check has a result.
    Checked,
    /// Until the person is aiming (the bot may open).
    MyTurn,
    /// Arrow keys until this widget has focus (no mouse).
    NavTo(&'static str),
    /// Put scores on the offline mock boards (as if a few matches were played).
    Seed,
    Party,
    Snap(&'static str),
    Exit,
}

fn script() -> Vec<Step> {
    use Step::*;
    vec![
        On(Screen::Home),
        Field,
        Secs(4.0),
        Snap("hooks-home"),
        Click("hooks.mascot"),
        Wait(30),
        Snap("hooks-home-mascot-tip"),
        // Keyboard only from here to the boards: arrows to the card, Enter.
        NavTo("home:profile"),
        Key(KeyCode::Enter),
        On(Screen::Ext("profile")),
        Wait(30),
        Snap("hooks-profile"),
        Seed,
        NavTo("hooks.boards"),
        Key(KeyCode::Enter),
        On(Screen::Ext("boards")),
        Wait(20),
        Snap("hooks-boards-global"),
        Click("boards.scope#2"),
        Wait(20),
        Snap("hooks-boards-around-me"),
        Key(KeyCode::Escape),
        On(Screen::Ext("profile")),
        Key(KeyCode::Escape),
        On(Screen::Home),
        Wait(5),
        Click("home:quick"),
        On(Screen::Play),
        Wait(5),
        Click("play.go"),
        On(Screen::Match),
        Field,
        MyTurn,
        Wait(6),
        Snap("hooks-coach"),
        Shoot,
        Wait(2),
        Snap("hooks-juice"),
        Checked,
        Wait(20),
        Key(KeyCode::F3),
        Wait(40),
        Snap("hooks-stats"),
        Key(KeyCode::KeyV),
        Wait(3),
        Snap("hooks-replay"),
        Wait(200),
        Key(KeyCode::F3),
        Party,
        Wait(3),
        Snap("hooks-levelup"),
        Wait(10),
        Exit,
    ]
}

#[derive(Resource)]
struct Tour {
    steps: Vec<Step>,
    at: usize,
    wait: u32,
    since: u32,
    shot: bool,
    waited: f32,
    step_t: f32,
}

pub struct HooksTourPlugin;

impl Plugin for HooksTourPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(WallClock { fixed: Some(TOUR_CLOCK_MS) })
            .insert_resource(Tour { steps: script(), at: 0, wait: 0, since: 0, shot: false, waited: 0.0, step_t: 0.0 })
            .add_systems(Update, run.before(crate::ui::UiSet));
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut tour: ResMut<Tour>,
    cfg: Res<crate::Config>,
    stats: Res<crate::Stats>,
    time: Res<Time<Real>>,
    state: Res<State<Screen>>,
    s: Res<Session>,
    rc: Res<ReplayCheck>,
    (scene, table): (Option<Res<SceneAssets>>, Option<Res<crate::scene_ready::SceneReady>>),
    platform: Res<PlatformRes>,
    focus: Res<crate::ui::UiFocus>,
    (widgets, mut select): (Query<(&Widget, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>, MessageWriter<crate::ui::UiSelect>),
    (mut cursor, mut mouse, mut keys): (MessageWriter<CursorMoved>, MessageWriter<MouseButtonInput>, MessageWriter<KeyboardInput>),
    (mut shots, mut party): (MessageWriter<ShotIntent>, MessageWriter<Celebrate>),
    mut toasts: Option<ResMut<super::toast::Toasts>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(step) = tour.steps.get(tour.at).cloned() else { return };
    tour.since += 1;
    tour.step_t += time.delta_secs();
    // Waiting for the person's turn can take the bot several shots (slow on a software GPU).
    let limit = if matches!(step, Step::MyTurn) { 240.0 } else { 90.0 };
    if tour.step_t > limit || tour.since > 30_000 {
        error!("ringer: hooks tour stuck at step {} {:?} (screen {:?})", tour.at, step, state.get());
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
                    vis.get()
                        && w.action == action
                        && match (idx, &w.kind) {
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
                        info!("ringer: hooks tour clicks {spec} at {p:?}");
                        true
                    }
                    None => false,
                }
            }
        }
        Step::Key(k) => {
            for st in [ButtonState::Pressed, ButtonState::Released] {
                keys.write(KeyboardInput { key_code: k, logical_key: Key::Escape, state: st, text: None, repeat: false, window });
            }
            true
        }
        Step::Shoot => {
            if !tour.shot && s.human_to_aim() {
                shots.write(ShotIntent { seat: HUMAN, shot: autopilot_shot(&s.m) });
                tour.shot = true;
            }
            tour.shot && s.m.phase == Phase::Rolling || s.m.phase == Phase::GameOver
        }
        Step::Checked => rc.last.is_some() && (s.human_to_aim() || s.m.phase == Phase::GameOver),
        Step::MyTurn => s.human_to_aim(),
        Step::NavTo(action) => {
            let on = focus.focused.and_then(|e| widgets.get(e).ok()).is_some_and(|(w, ..)| w.action == action);
            if !on && tour.since % 3 == 0 {
                let n = tour.since / 3;
                let k = match n { 0..=7 => KeyCode::ArrowDown, 8 => KeyCode::ArrowRight, 9..=16 => KeyCode::ArrowDown, 17 => KeyCode::ArrowLeft, _ => KeyCode::ArrowUp };
                for st in [ButtonState::Pressed, ButtonState::Released] {
                    keys.write(KeyboardInput { key_code: k, logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified), state: st, text: None, repeat: false, window });
                }
            }
            if on {
                info!("ringer: hooks tour reached {action} by keyboard");
            }
            on
        }
        Step::Seed => {
            use super::boards::BOARD_TOWER;
            use ringer_steam::catalog::{BOARD_AURA, BOARD_WINS};
            let p = platform.get();
            p.submit_score(BOARD_WINS.api, BOARD_WINS.spec, 7, true, &[12, 7, 4]);
            p.submit_score(BOARD_AURA.api, BOARD_AURA.spec, 2500, false, &[3]);
            p.submit_score(BOARD_TOWER.api, BOARD_TOWER.spec, 4, true, &[4, 0]);
            true
        }
        Step::Party => {
            // The level-up party on demand (the tour's fresh save is level 1 for many matches).
            party.write(Celebrate::LevelUp(5));
            if let Some(t) = toasts.as_mut() {
                t.push("New title: Flicker", 0xffd23f);
            }
            platform.get().timeline_state("hooks tour");
            true
        }
        Step::Snap(name) => {
            if let (Some(out), Some(target)) = (&cfg.out, &stats.target) {
                let path = format!("{out}/{name}.png");
                info!("ringer: hooks tour screenshot {path} (replay checks {}/{})", rc.matches, rc.checks);
                commands.spawn(Screenshot::image(target.clone())).observe(save_to_disk(path));
            }
            true
        }
        Step::Exit => {
            info!("ringer: hooks tour done; replay checks {}/{}", rc.matches, rc.checks);
            exit.write(AppExit::Success);
            true
        }
    };
    if done {
        tour.at += 1;
        tour.wait = 0;
        tour.since = 0;
        tour.shot = false;
        tour.waited = 0.0;
        tour.step_t = 0.0;
    }
}
