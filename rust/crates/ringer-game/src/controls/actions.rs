//! Logical actions, read once per frame from every device into [`ActionState`]:
//! keyboard/mouse, touch (device tracking only: the pointer road stays in input.rs and ui/),
//! gamepads through Bevy's gilrs backend (the browser Gamepad API on wasm32), and Steam Input
//! action sets when Steam has a controller. Steam wins when it answers, so a Deck's (or any
//! Steam-remapped) pad is never read twice through the virtual pad gilrs also sees.
//!
//! Every action of every set is computed every frame; the [`ActiveActionSet`] decides which
//! Steam Input set is activated and which prompts are shown. Consumers check the set they need.

use bevy::{
    input::{
        ButtonState,
        gamepad::{Gamepad, GamepadAxis, GamepadButton},
        keyboard::{KeyCode, KeyboardInput},
        mouse::MouseButtonInput,
        touch::{TouchInput, TouchPhase},
    },
    prelude::*,
    window::CursorMoved,
};
use ringer_steam::{PadFrame, catalog};

use crate::platform::PlatformRes;

/// What the player can do. Menu actions, match actions and race actions; the same physical
/// control may feed several (gamepad south = Confirm, Shoot and Jump).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    // Menus
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    TabLeft,
    TabRight,
    Pause,
    // Match
    /// Two-axis: x turns the aim.
    Aim,
    /// One-axis (0..1): held past half, the aim turns slowly.
    FineAim,
    /// One-axis (0..1): the power trigger.
    Power,
    /// Fire (with power from the trigger), or hold to charge and release to fire.
    Shoot,
    Cancel,
    SpinLeft,
    SpinRight,
    /// First shot of a turn: slide the shooter along the lag line.
    PlaceLeft,
    PlaceRight,
    /// Two-axis: orbit (x) and tilt (y) the camera.
    Camera,
    /// One-axis (-1..1): zoom in (+) / out (-).
    Zoom,
    // Race
    /// One-axis (-1..1).
    Steer,
    Throttle,
    Brake,
    Jump,
    Respawn,
}

impl Action {
    pub const ALL: [Action; 25] = [
        Action::Up,
        Action::Down,
        Action::Left,
        Action::Right,
        Action::Confirm,
        Action::Back,
        Action::TabLeft,
        Action::TabRight,
        Action::Pause,
        Action::Aim,
        Action::FineAim,
        Action::Power,
        Action::Shoot,
        Action::Cancel,
        Action::SpinLeft,
        Action::SpinRight,
        Action::PlaceLeft,
        Action::PlaceRight,
        Action::Camera,
        Action::Zoom,
        Action::Steer,
        Action::Throttle,
        Action::Brake,
        Action::Jump,
        Action::Respawn,
    ];
    fn idx(self) -> usize {
        Action::ALL.iter().position(|a| *a == self).unwrap()
    }
    /// Analog actions: their value is continuous, and "pressed" means past half-way.
    pub fn analog(self) -> bool {
        matches!(self, Action::Aim | Action::FineAim | Action::Power | Action::Camera | Action::Zoom | Action::Steer | Action::Throttle | Action::Brake)
    }
}

/// Steam Input's three action sets, and what the game is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum ActionSetKind {
    #[default]
    Menu,
    Match,
    Race,
}

impl ActionSetKind {
    pub fn steam(self) -> &'static catalog::ActionSet {
        match self {
            ActionSetKind::Menu => &catalog::SET_MENU,
            ActionSetKind::Match => &catalog::SET_RING,
            ActionSetKind::Race => &catalog::SET_RACE,
        }
    }
}

/// Which action set is live. Screens set `requested` (Menu on menus, Match in a match, Race in
/// Marble Mountain); the focus layer forces Menu while a modal focus scope (pause menu, result
/// card, dialog) is on screen.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct ActiveActionSet {
    pub requested: ActionSetKind,
    pub menu_override: bool,
}

impl ActiveActionSet {
    pub fn new(requested: ActionSetKind) -> Self {
        ActiveActionSet { requested, menu_override: false }
    }
    pub fn current(&self) -> ActionSetKind {
        if self.menu_override { ActionSetKind::Menu } else { self.requested }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ActionValue {
    pub pressed: bool,
    pub just_pressed: bool,
    pub just_released: bool,
    /// Analog value: sticks are (x, y) with y up; triggers and buttons are (0..1, 0).
    pub value: Vec2,
    /// Seconds held (0 when up).
    pub held: f32,
}

/// Every action's state this frame.
#[derive(Resource, Clone, Debug)]
pub struct ActionState {
    v: [ActionValue; Action::ALL.len()],
}

impl Default for ActionState {
    fn default() -> Self {
        ActionState { v: [ActionValue::default(); Action::ALL.len()] }
    }
}

impl ActionState {
    pub fn get(&self, a: Action) -> ActionValue {
        self.v[a.idx()]
    }
    pub fn pressed(&self, a: Action) -> bool {
        self.v[a.idx()].pressed
    }
    pub fn just_pressed(&self, a: Action) -> bool {
        self.v[a.idx()].just_pressed
    }
    pub fn just_released(&self, a: Action) -> bool {
        self.v[a.idx()].just_released
    }
    pub fn axis(&self, a: Action) -> Vec2 {
        self.v[a.idx()].value
    }
    pub fn value(&self, a: Action) -> f32 {
        self.v[a.idx()].value.x
    }
    /// A held direction fires once, then repeats after `delay` every `every` seconds (menus).
    pub fn pulse(&self, a: Action, delay: f32, every: f32, dt: f32) -> bool {
        let v = self.v[a.idx()];
        if v.just_pressed {
            return true;
        }
        if !v.pressed || v.held < delay {
            return false;
        }
        let before = ((v.held - dt - delay) / every).floor();
        let now = ((v.held - delay) / every).floor();
        now > before
    }
    /// Feed this frame's raw values (pressed, value) for every action; edges and hold times follow.
    fn advance(&mut self, raw: &[(bool, Vec2); Action::ALL.len()], dt: f32) {
        for (i, (p, val)) in raw.iter().enumerate() {
            let old = self.v[i];
            self.v[i] = ActionValue {
                pressed: *p,
                just_pressed: *p && !old.pressed,
                just_released: !*p && old.pressed,
                value: *val,
                held: if *p { old.held + dt } else { 0.0 },
            };
        }
    }
}

/// The device family the player used last (prompts follow it at once).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum InputDevice {
    #[default]
    KeyboardMouse,
    Touch,
    Gamepad,
}

/// What a pad's face buttons look like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum PadStyle {
    #[default]
    Xbox,
    PlayStation,
    Deck,
}

#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct LastDevice {
    pub device: InputDevice,
    /// The gamepad entity used last (rumble goes there).
    pub pad: Option<Entity>,
    pub pad_style: PadStyle,
    /// The last gamepad input came through Steam Input (Valve's glyphs apply).
    pub steam: bool,
    /// Bumped on every device change.
    pub changes: u32,
}

impl LastDevice {
    fn set(&mut self, d: InputDevice) {
        if self.device != d {
            self.device = d;
            self.changes += 1;
        }
    }
}

/// Stick deflection (after Bevy's own 5% axis deadzone) below which a stick counts as centred.
pub const STICK_DEAD: f32 = 0.15;
/// Past this, a stick counts as a menu direction press.
pub const STICK_PRESS: f32 = 0.55;

/// Radial deadzone, rescaled to 0..1 beyond it.
pub fn dead_zone(v: Vec2, dead: f32) -> Vec2 {
    let l = v.length();
    if l <= dead { Vec2::ZERO } else { v / l * ((l - dead) / (1.0 - dead)).min(1.0) }
}

/// The style a pad's USB ids and name suggest. On a Deck, gilrs sees Steam's virtual pad
/// (an Xbox 360 id), so the Deck flag wins unless the pad is clearly a PlayStation one.
pub fn pad_style(vendor: Option<u16>, product: Option<u16>, name: &str, on_deck: bool) -> PadStyle {
    let n = name.to_ascii_lowercase();
    if vendor == Some(0x054c) || ["dualsense", "dualshock", "ps4", "ps5", "playstation"].iter().any(|k| n.contains(k)) {
        return PadStyle::PlayStation;
    }
    if on_deck || (vendor == Some(0x28de) && product != Some(0x11ff)) || n.contains("steam deck") {
        return PadStyle::Deck;
    }
    PadStyle::Xbox
}

/// Steam's controller family as a pad style.
pub fn steam_style(kind: ringer_steam::input::PadKind) -> PadStyle {
    use ringer_steam::input::PadKind as K;
    match kind {
        K::PlayStation => PadStyle::PlayStation,
        K::SteamDeck | K::SteamController => PadStyle::Deck,
        _ => PadStyle::Xbox,
    }
}

/// Steam Input action names to game actions (the catalog's sets).
const STEAM_MAP: [(&str, Action); 25] = [
    ("menu_up", Action::Up),
    ("menu_down", Action::Down),
    ("menu_left", Action::Left),
    ("menu_right", Action::Right),
    ("menu_select", Action::Confirm),
    ("menu_back", Action::Back),
    ("menu_prev_tab", Action::TabLeft),
    ("menu_next_tab", Action::TabRight),
    ("pause", Action::Pause),
    ("aim", Action::Aim),
    ("fine_aim", Action::FineAim),
    ("power", Action::Power),
    ("shoot", Action::Shoot),
    ("cancel_shot", Action::Cancel),
    ("spin_left", Action::SpinLeft),
    ("spin_right", Action::SpinRight),
    ("place_left", Action::PlaceLeft),
    ("place_right", Action::PlaceRight),
    ("camera", Action::Camera),
    ("steer", Action::Steer),
    ("throttle", Action::Throttle),
    ("brake", Action::Brake),
    ("jump", Action::Jump),
    ("respawn", Action::Respawn),
    ("menu_cursor", Action::Camera),
];

/// The Steam action name for a game action in a set (for Valve's glyph lookup).
pub fn steam_action(set: ActionSetKind, a: Action) -> Option<&'static str> {
    let names = set.steam().actions;
    STEAM_MAP.iter().find(|(n, act)| *act == a && names.iter().any(|x| x.name == *n)).map(|(n, _)| *n)
}

type Raw = [(bool, Vec2); Action::ALL.len()];

fn put(raw: &mut Raw, a: Action, pressed: bool, value: Vec2) {
    let r = &mut raw[a.idx()];
    r.0 |= pressed;
    if value.length_squared() > r.1.length_squared() {
        r.1 = value;
    }
}

fn btn(raw: &mut Raw, a: Action, on: bool) {
    put(raw, a, on, if on { Vec2::X } else { Vec2::ZERO });
}

fn keyboard(raw: &mut Raw, k: &ButtonInput<KeyCode>) {
    // A tap that went down and up within one frame (a slow frame, a synthetic key) still counts
    // as pressed for this frame, so it is not lost.
    let any = |ks: &[KeyCode]| ks.iter().any(|c| k.pressed(*c) || k.just_pressed(*c));
    let up = any(&[KeyCode::ArrowUp, KeyCode::KeyW]);
    let down = any(&[KeyCode::ArrowDown, KeyCode::KeyS]);
    let left = any(&[KeyCode::ArrowLeft, KeyCode::KeyA]);
    let right = any(&[KeyCode::ArrowRight, KeyCode::KeyD]);
    btn(raw, Action::Up, up);
    btn(raw, Action::Down, down);
    btn(raw, Action::Left, left);
    btn(raw, Action::Right, right);
    btn(raw, Action::Confirm, any(&[KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]));
    btn(raw, Action::Back, any(&[KeyCode::Escape, KeyCode::Backspace]));
    btn(raw, Action::TabLeft, any(&[KeyCode::KeyQ, KeyCode::PageUp]));
    btn(raw, Action::TabRight, any(&[KeyCode::KeyE, KeyCode::PageDown]));
    btn(raw, Action::Pause, any(&[KeyCode::Escape, KeyCode::KeyP]));
    let lr = (right as i32 - left as i32) as f32;
    let ud = (up as i32 - down as i32) as f32;
    put(raw, Action::Aim, lr != 0.0, Vec2::new(lr, 0.0));
    btn(raw, Action::FineAim, any(&[KeyCode::ShiftLeft, KeyCode::ShiftRight]));
    btn(raw, Action::Shoot, any(&[KeyCode::Space]));
    btn(raw, Action::Cancel, any(&[KeyCode::KeyX, KeyCode::Backspace]));
    btn(raw, Action::SpinLeft, any(&[KeyCode::KeyQ]));
    btn(raw, Action::SpinRight, any(&[KeyCode::KeyE]));
    btn(raw, Action::PlaceLeft, any(&[KeyCode::KeyZ]));
    btn(raw, Action::PlaceRight, any(&[KeyCode::KeyC]));
    let zoom = (any(&[KeyCode::KeyR]) as i32 - any(&[KeyCode::KeyF]) as i32) as f32;
    put(raw, Action::Zoom, zoom != 0.0, Vec2::new(zoom, 0.0));
    put(raw, Action::Steer, lr != 0.0, Vec2::new(lr, 0.0));
    btn(raw, Action::Throttle, up);
    btn(raw, Action::Brake, down);
    btn(raw, Action::Jump, any(&[KeyCode::Space]));
    btn(raw, Action::Respawn, any(&[KeyCode::KeyR]));
    let _ = ud;
}

fn gamepad(raw: &mut Raw, p: &Gamepad) {
    use GamepadButton as B;
    let ls = dead_zone(p.left_stick(), STICK_DEAD);
    let rs = dead_zone(p.right_stick(), STICK_DEAD);
    let b = |x: B| p.pressed(x) || p.just_pressed(x);
    btn(raw, Action::Up, b(B::DPadUp) || ls.y > STICK_PRESS);
    btn(raw, Action::Down, b(B::DPadDown) || ls.y < -STICK_PRESS);
    btn(raw, Action::Left, b(B::DPadLeft) || ls.x < -STICK_PRESS);
    btn(raw, Action::Right, b(B::DPadRight) || ls.x > STICK_PRESS);
    btn(raw, Action::Confirm, b(B::South));
    btn(raw, Action::Back, b(B::East));
    btn(raw, Action::TabLeft, b(B::LeftTrigger));
    btn(raw, Action::TabRight, b(B::RightTrigger));
    btn(raw, Action::Pause, b(B::Start));
    put(raw, Action::Aim, ls != Vec2::ZERO, ls);
    let lt = trigger(p.get(B::LeftTrigger2).unwrap_or(0.0));
    let rt = trigger(p.get(B::RightTrigger2).unwrap_or(0.0));
    put(raw, Action::FineAim, lt > 0.5, Vec2::new(lt, 0.0));
    put(raw, Action::Power, rt > 0.5, Vec2::new(rt, 0.0));
    btn(raw, Action::Shoot, b(B::South));
    btn(raw, Action::Cancel, b(B::East));
    btn(raw, Action::SpinLeft, b(B::LeftTrigger));
    btn(raw, Action::SpinRight, b(B::RightTrigger));
    btn(raw, Action::PlaceLeft, b(B::DPadLeft));
    btn(raw, Action::PlaceRight, b(B::DPadRight));
    put(raw, Action::Camera, rs != Vec2::ZERO, rs);
    let zoom = (b(B::DPadUp) as i32 - b(B::DPadDown) as i32) as f32;
    put(raw, Action::Zoom, zoom != 0.0, Vec2::new(zoom, 0.0));
    put(raw, Action::Steer, ls.x != 0.0, Vec2::new(ls.x, 0.0));
    put(raw, Action::Throttle, rt > 0.5, Vec2::new(rt, 0.0));
    put(raw, Action::Brake, lt > 0.5, Vec2::new(lt, 0.0));
    btn(raw, Action::Jump, b(B::South));
    btn(raw, Action::Respawn, b(B::North));
}

/// Bevy reports a trigger as its raw travel, snapped to 0 at or below 5% and to 1 at or above
/// 95% (`ButtonAxisSettings`). Spread the live band back over 0..1 so every power is reachable.
pub fn trigger(v: f32) -> f32 {
    ((v - 0.05) / 0.9).clamp(0.0, 1.0)
}

/// Whether a pad was touched this frame (button edge, stick or trigger moved past half).
fn pad_active(p: &Gamepad) -> bool {
    p.get_just_pressed().next().is_some()
        || dead_zone(p.left_stick(), STICK_DEAD).length() > 0.5
        || dead_zone(p.right_stick(), STICK_DEAD).length() > 0.5
        || p.get(GamepadButton::LeftTrigger2).unwrap_or(0.0) > 0.3
        || p.get(GamepadButton::RightTrigger2).unwrap_or(0.0) > 0.3
}

fn steam(raw: &mut Raw, f: &PadFrame) -> bool {
    let mut active = false;
    for (name, v) in &f.analog {
        let Some((_, a)) = STEAM_MAP.iter().find(|(n, _)| n == name) else { continue };
        let mut v = Vec2::from_array(*v);
        if *a == Action::Aim {
            v = dead_zone(v, STICK_DEAD);
        }
        active |= v.length() > 0.3;
        put(raw, *a, v.length() > 0.5, v);
        if *a == Action::Steer {
            put(raw, Action::Steer, v.x.abs() > 0.5, Vec2::new(v.x, 0.0));
        }
    }
    for (name, on) in &f.buttons {
        let Some((_, a)) = STEAM_MAP.iter().find(|(n, _)| n == name) else { continue };
        active |= *on;
        btn(raw, *a, *on);
        // One Steam action feeds the game's twins (the ring set has no "confirm").
        match a {
            Action::Shoot => btn(raw, Action::Confirm, *on),
            Action::Cancel => btn(raw, Action::Back, *on),
            Action::Jump => btn(raw, Action::Confirm, *on),
            _ => {}
        }
    }
    active
}

/// Set by the deck layer: the platform says we run on a Steam Deck.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct OnDeck(pub bool);

#[allow(clippy::too_many_arguments)]
pub fn read_actions(
    time: Res<Time<Real>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut key_msgs: MessageReader<KeyboardInput>,
    mut mouse_btn: MessageReader<MouseButtonInput>,
    mut touches: MessageReader<TouchInput>,
    pads: Query<(Entity, &Gamepad, Option<&Name>)>,
    platform: Option<Res<PlatformRes>>,
    pads_override: Option<Res<super::PadsOverride>>,
    deck: Res<OnDeck>,
    set: Res<ActiveActionSet>,
    mut state: ResMut<ActionState>,
    mut last: ResMut<LastDevice>,
) {
    let dt = time.delta_secs();
    let mut raw: Raw = [(false, Vec2::ZERO); Action::ALL.len()];
    if let Some(k) = &keys {
        keyboard(&mut raw, k);
    }
    // Steam Input first: when it has a controller, gilrs's view of the same pad is ignored.
    let frame = platform.as_ref().and_then(|p| p.get().input_frame(set.current().steam()));
    let mut steam_active = false;
    if let Some(f) = &frame {
        steam_active = steam(&mut raw, f);
    } else {
        for (e, p, name) in &pads {
            gamepad(&mut raw, p);
            if pad_active(p) {
                last.set(InputDevice::Gamepad);
                last.pad = Some(e);
                last.steam = false;
                let name = name.map(|n| n.as_str()).unwrap_or("");
                last.pad_style = pad_style(p.vendor_id(), p.product_id(), name, deck.0);
            }
        }
    }
    if steam_active {
        last.set(InputDevice::Gamepad);
        last.steam = true;
        let services = pads_override.as_ref().map(|o| o.0.pad_kind()).or_else(|| platform.as_ref().map(|p| p.get().pads().and_then(|s| s.pad_kind())));
        last.pad_style = match services.flatten() {
            Some(k) => steam_style(k),
            None if deck.0 => PadStyle::Deck,
            None => PadStyle::Xbox,
        };
    }
    // Keyboard, mouse and touch switch the device on any real use.
    if key_msgs.read().any(|k| k.state == ButtonState::Pressed) || mouse_btn.read().any(|b| b.state == ButtonState::Pressed) {
        last.set(InputDevice::KeyboardMouse);
    }
    if touches.read().any(|t| t.phase == TouchPhase::Started) {
        last.set(InputDevice::Touch);
    }
    state.advance(&raw, dt);
}

/// Mouse movement switches to keyboard/mouse (only where bevy_window registers `CursorMoved`).
pub fn cursor_device(mut cursor: MessageReader<CursorMoved>, mut last: ResMut<LastDevice>, mut last_cursor: Local<Option<Vec2>>) {
    for c in cursor.read() {
        if last_cursor.is_some_and(|p| p.distance(c.position) > 4.0) {
            last.set(InputDevice::KeyboardMouse);
        }
        *last_cursor = Some(c.position);
    }
}

/// A shorthand used by the gamepad readers in tests: the axis Bevy reports for a pad.
pub fn pad_axis(p: &Gamepad, a: GamepadAxis) -> f32 {
    p.get(a).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_repeat_pulses_after_the_delay() {
        let mut s = ActionState::default();
        let mut raw: Raw = [(false, Vec2::ZERO); Action::ALL.len()];
        raw[Action::Down.idx()] = (true, Vec2::X);
        let dt = 0.05;
        let mut pulses = 0;
        for _ in 0..20 {
            s.advance(&raw, dt);
            if s.pulse(Action::Down, 0.35, 0.1, dt) {
                pulses += 1;
            }
        }
        // 1 s held: the press, then repeats at 0.45, 0.55, ... 0.95 (7).
        assert!((7..=8).contains(&pulses), "{pulses}");
    }

    #[test]
    fn styles_from_ids() {
        assert_eq!(pad_style(Some(0x054c), Some(0x0ce6), "DualSense Wireless Controller", false), PadStyle::PlayStation);
        assert_eq!(pad_style(Some(0x045e), Some(0x028e), "Xbox 360 Controller", false), PadStyle::Xbox);
        // Steam's virtual pad on a Deck reports an Xbox 360 id.
        assert_eq!(pad_style(Some(0x045e), Some(0x028e), "Steam Virtual Gamepad", true), PadStyle::Deck);
        assert_eq!(pad_style(Some(0x28de), Some(0x1205), "Steam Deck", false), PadStyle::Deck);
        assert_eq!(dead_zone(Vec2::new(0.1, 0.0), 0.15), Vec2::ZERO);
        assert!((dead_zone(Vec2::new(1.0, 0.0), 0.15).x - 1.0).abs() < 1e-6);
    }
}
