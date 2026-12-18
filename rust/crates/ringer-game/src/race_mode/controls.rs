//! Race controls, read once a frame into [`LiveControls`] (the tick takes one input a tick):
//! - keyboard: A/D or arrows steer, W/Up push, S/Down brake, Space jump, R respawn, Esc pause
//!   (pause.rs), Enter race again and Esc leave (results);
//! - gamepad: left stick steers (forward/back push/brake), right/left trigger push/brake, A jump,
//!   X or Y respawn, Start pause, A/Start race again and B leave (results) (needs Bevy's gilrs
//!   backend in the build);
//! - touch (multi-touch): a stick on the left half (drag to steer, held = push, pull down =
//!   brake), the jump button, the respawn button, the results buttons;
//! - mouse: the on-screen buttons;
//! - an action layer (src/controls: Steam Input / Steam Deck, rebinding): it writes
//!   [`RaceActions`] each frame before [`RaceSet::Input`]; with `owns_gamepad` set, the raw
//!   gamepad read here steps aside.
//!
//! Every source fills a [`RaceIntent`]; the merged intent goes through [`intent_to_controls`], the
//! one place inputs become steer and throttle.

use bevy::{
    input::{
        ButtonState,
        gamepad::{Gamepad, GamepadButton},
        mouse::{MouseButton, MouseButtonInput},
        touch::{TouchInput, TouchPhase},
    },
    prelude::*,
    ui::{ComputedNode, UiGlobalTransform},
    window::CursorMoved,
};

use super::core::{LeaveRace, LiveControls, RaceAgain, RacePhase, RaceRun, RaceSet};
use super::pause::{PauseRace, RacePause};
use super::view::RaceCam;

/// An on-screen button (hud.rs draws them; this hit-tests them).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaceButton {
    Jump,
    Respawn,
    /// The HUD's Pause: opens the pause card (pause.rs).
    Pause,
    /// The pause card's Resume.
    Resume,
    RaceAgain,
    Leave,
}

/// Touch state, for the HUD's stick and buttons.
#[derive(Resource, Default, Debug)]
pub struct TouchUi {
    /// A touch has been seen: show the touch controls.
    pub shown: bool,
    /// The steering stick: (touch id, where it went down, where it is).
    pub stick: Option<(u64, Vec2, Vec2)>,
    pub jump: Option<u64>,
    cursor: Vec2,
}

/// What a device (or the action layer) asks for this frame, before mapping.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RaceIntent {
    /// -1 (left) .. 1 (right), analog.
    pub steer: f32,
    /// 0 .. 1 (a trigger, a key, a held stick).
    pub push: f32,
    /// 0 .. 1.
    pub brake: f32,
    /// Jump held / went down this frame.
    pub jump: bool,
    pub jump_pressed: bool,
    pub respawn_pressed: bool,
    /// Results card: race again / leave (leave also from the pause card).
    pub again: bool,
    pub leave: bool,
    /// Open the pause card (during the countdown or the race) / close it.
    pub pause: bool,
    pub resume: bool,
}

impl RaceIntent {
    /// Several sources at once (keyboard and a pad, touch stick and jump button): steer adds,
    /// the rest takes the strongest.
    pub fn merge(&mut self, o: &RaceIntent) {
        self.steer += o.steer;
        self.push = self.push.max(o.push);
        self.brake = self.brake.max(o.brake);
        self.jump |= o.jump;
        self.jump_pressed |= o.jump_pressed;
        self.respawn_pressed |= o.respawn_pressed;
        self.again |= o.again;
        self.leave |= o.leave;
        self.pause |= o.pause;
        self.resume |= o.resume;
    }
}

/// Below this a trigger or stick axis counts as released.
pub const PEDAL_DEAD: f32 = 0.3;

/// The one mapping from intent to the sim's controls: (steer -1..1, throttle -1 brake / 0 coast /
/// 1 push). The log quantizes steer to 1/16 and throttle to its sign; brake wins over push.
pub fn intent_to_controls(i: &RaceIntent) -> (f32, f32) {
    let throttle = if i.brake > PEDAL_DEAD {
        -1.0
    } else if i.push > PEDAL_DEAD {
        1.0
    } else {
        0.0
    };
    (i.steer.clamp(-1.0, 1.0), throttle)
}

/// Filled by the action layer (src/controls) each frame before [`RaceSet::Input`]; read and
/// cleared here. `owns_gamepad`: the action layer reads pads (Steam Input), so the raw gamepad
/// mapping below is skipped.
#[derive(Resource, Default, Debug)]
pub struct RaceActions {
    pub intent: RaceIntent,
    pub owns_gamepad: bool,
}

/// Stick throw (share of the view's short side) for full steer.
pub const STICK_THROW: f32 = 0.11;

pub struct RaceControlsPlugin;

impl Plugin for RaceControlsPlugin {
    fn build(&self, app: &mut App) {
        // Pause requests go out from here (pause.rs answers them when its plugin is in the app).
        app.init_resource::<TouchUi>().init_resource::<RaceActions>().init_resource::<RacePause>().add_message::<PauseRace>().add_systems(Update, read_devices.in_set(RaceSet::Input));
    }
}

/// Steer and throttle from the stick's offset (pure, for tests): right = +steer; held = push;
/// pulled down past 45% of the throw = brake.
pub fn stick_to_controls(origin: Vec2, now: Vec2, short_side: f32) -> (f32, f32) {
    let throw = (STICK_THROW * short_side).max(1.0);
    let d = (now - origin) / throw;
    (d.x.clamp(-1.0, 1.0), if d.y > 0.45 { -1.0 } else { 1.0 })
}

#[allow(clippy::too_many_arguments)]
fn read_devices(
    run: Option<Res<RaceRun>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    pads: Query<&Gamepad>,
    mut touches: MessageReader<TouchInput>,
    mut cursor: MessageReader<CursorMoved>,
    mut mouse: MessageReader<MouseButtonInput>,
    buttons: Query<(&RaceButton, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>,
    cams: Query<&Camera, With<RaceCam>>,
    mut ui: ResMut<TouchUi>,
    mut actions: ResMut<RaceActions>,
    mut live: ResMut<LiveControls>,
    mut again: MessageWriter<RaceAgain>,
    mut leave: MessageWriter<LeaveRace>,
    (mut pause, paused): (MessageWriter<PauseRace>, Res<RacePause>),
) {
    let Some(run) = run else {
        touches.clear();
        cursor.clear();
        mouse.clear();
        return;
    };
    let finished = run.phase == RacePhase::Finished;
    let short = cams.iter().next().and_then(|c| c.logical_viewport_size()).map(|v| v.x.min(v.y)).unwrap_or(720.0);
    let width = cams.iter().next().and_then(|c| c.logical_viewport_size()).map(|v| v.x).unwrap_or(1280.0);
    let hit = |p: Vec2| -> Option<RaceButton> {
        buttons.iter().find(|(_, node, t, vis)| vis.get() && node.contains_point(**t, p / node.inverse_scale_factor())).map(|(b, ..)| *b)
    };
    // The action layer's intent first, then each raw device's.
    let mut all = std::mem::take(&mut actions.intent);
    let press = |b: RaceButton, i: &mut RaceIntent| match b {
        RaceButton::Jump => i.jump_pressed = true,
        RaceButton::Respawn => i.respawn_pressed = true,
        RaceButton::Pause => i.pause = true,
        RaceButton::Resume => i.resume = true,
        RaceButton::RaceAgain => i.again = true,
        RaceButton::Leave => i.leave = true,
    };

    // Keyboard.
    if let Some(k) = keys {
        let mut i = RaceIntent::default();
        if k.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
            i.steer -= 1.0;
        }
        if k.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
            i.steer += 1.0;
        }
        i.push = if k.any_pressed([KeyCode::KeyW, KeyCode::ArrowUp]) { 1.0 } else { 0.0 };
        i.brake = if k.any_pressed([KeyCode::KeyS, KeyCode::ArrowDown]) { 1.0 } else { 0.0 };
        i.jump = k.pressed(KeyCode::Space);
        i.jump_pressed = k.just_pressed(KeyCode::Space);
        i.respawn_pressed = k.just_pressed(KeyCode::KeyR);
        i.again = k.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]);
        // Esc pauses a race (the card's Leave leaves) and leaves the results; with the pause
        // card up the focus layer's Back resumes.
        i.leave = finished && k.just_pressed(KeyCode::Escape);
        i.pause = !finished && !paused.open && k.just_pressed(KeyCode::Escape);
        all.merge(&i);
    }

    // Gamepads.
    for g in pads.iter().filter(|_| !actions.owns_gamepad) {
        let s = g.left_stick();
        let axis = |b: GamepadButton| g.get(b).unwrap_or(if g.pressed(b) { 1.0 } else { 0.0 });
        let mut i = RaceIntent {
            steer: if s.x.abs() > 0.15 { s.x } else { 0.0 },
            push: axis(GamepadButton::RightTrigger2).max(axis(GamepadButton::RightTrigger)).max(if s.y > 0.5 { 1.0 } else { 0.0 }),
            brake: axis(GamepadButton::LeftTrigger2).max(axis(GamepadButton::LeftTrigger)).max(if s.y < -0.5 { 1.0 } else { 0.0 }),
            jump: g.pressed(GamepadButton::South),
            jump_pressed: g.just_pressed(GamepadButton::South),
            respawn_pressed: g.just_pressed(GamepadButton::West) || g.just_pressed(GamepadButton::North),
            ..default()
        };
        i.again = finished && (g.just_pressed(GamepadButton::South) || g.just_pressed(GamepadButton::Start));
        i.leave = finished && g.just_pressed(GamepadButton::East);
        i.pause = !finished && !paused.open && g.just_pressed(GamepadButton::Start);
        all.merge(&i);
    }

    // Touch (several fingers at once: steer and jump together).
    for t in touches.read() {
        ui.shown = true;
        match t.phase {
            TouchPhase::Started => {
                if let Some(b) = hit(t.position) {
                    if b == RaceButton::Jump {
                        ui.jump = Some(t.id);
                    }
                    press(b, &mut all);
                } else if t.position.x < width * 0.5 && ui.stick.is_none() && !finished {
                    ui.stick = Some((t.id, t.position, t.position));
                }
            }
            TouchPhase::Moved => {
                if let Some((id, o, _)) = ui.stick {
                    if id == t.id {
                        ui.stick = Some((id, o, t.position));
                    }
                }
            }
            TouchPhase::Ended | TouchPhase::Canceled => {
                if ui.stick.is_some_and(|s| s.0 == t.id) {
                    ui.stick = None;
                }
                if ui.jump == Some(t.id) {
                    ui.jump = None;
                }
            }
        }
    }
    if let Some((_, o, now)) = ui.stick {
        let (s, th) = stick_to_controls(o, now, short);
        all.merge(&RaceIntent { steer: s, push: th.max(0.0), brake: (-th).max(0.0), ..default() });
    }
    all.jump |= ui.jump.is_some();

    // Mouse on the on-screen buttons.
    for c in cursor.read() {
        ui.cursor = c.position;
    }
    for m in mouse.read() {
        if m.button == MouseButton::Left && m.state == ButtonState::Pressed {
            if let Some(b) = hit(ui.cursor) {
                press(b, &mut all);
            }
        }
    }

    let (steer, throttle) = intent_to_controls(&all);
    live.steer = steer;
    live.throttle = throttle;
    live.jump = all.jump;
    live.jump_pressed |= all.jump_pressed;
    live.respawn_pressed |= all.respawn_pressed;
    if all.again && finished {
        again.write(RaceAgain);
    }
    if all.leave {
        leave.write(LeaveRace);
    }
    if all.pause && !finished {
        pause.write(PauseRace(true));
    }
    if all.resume {
        pause.write(PauseRace(false));
    }
}
