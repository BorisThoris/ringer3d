//! A virtual gamepad that takes the real road: it connects through Bevy's
//! `GamepadConnectionEvent` and reports `RawGamepadEvent`s, exactly what the gilrs backend sends,
//! so Bevy's own deadzones and trigger scaling apply. Tests and the screenshot driver use it;
//! nothing here touches the desktop.

use bevy::{
    input::{
        InputSystems,
        gamepad::{GamepadAxis, GamepadButton, GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent, RawGamepadButtonChangedEvent, RawGamepadEvent},
    },
    prelude::*,
};

/// USB ids the virtual pad can pretend to have.
pub const XBOX: (u16, u16, &str) = (0x045e, 0x0b13, "Xbox Wireless Controller");
pub const DUALSENSE: (u16, u16, &str) = (0x054c, 0x0ce6, "DualSense Wireless Controller");
pub const DECK: (u16, u16, &str) = (0x28de, 0x1205, "Steam Deck");

#[derive(Resource, Debug)]
pub struct VirtualPad {
    pub entity: Entity,
    pending: Vec<RawGamepadEvent>,
    buttons: Vec<(GamepadButton, f32)>,
    axes: Vec<(GamepadAxis, f32)>,
}

impl VirtualPad {
    pub fn button(&mut self, b: GamepadButton, v: f32) {
        if self.buttons.iter().any(|(x, old)| *x == b && *old == v) {
            return;
        }
        self.buttons.retain(|(x, _)| *x != b);
        self.buttons.push((b, v));
        self.pending.push(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(self.entity, b, v)));
    }
    pub fn press(&mut self, b: GamepadButton, down: bool) {
        self.button(b, if down { 1.0 } else { 0.0 });
    }
    pub fn axis(&mut self, a: GamepadAxis, v: f32) {
        if self.axes.iter().any(|(x, old)| *x == a && *old == v) {
            return;
        }
        self.axes.retain(|(x, _)| *x != a);
        self.axes.push((a, v));
        self.pending.push(RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(self.entity, a, v)));
    }
    /// Let go of everything.
    pub fn neutral(&mut self) {
        let b: Vec<_> = self.buttons.iter().map(|x| x.0).collect();
        for x in b {
            self.button(x, 0.0);
        }
        let a: Vec<_> = self.axes.iter().map(|x| x.0).collect();
        for x in a {
            self.axis(x, 0.0);
        }
    }
}

/// Spawn and connect the virtual pad (the app must have `InputPlugin`). Adds the flush system.
pub fn connect(app: &mut App, ids: (u16, u16, &str)) -> Entity {
    let e = app.world_mut().spawn_empty().id();
    app.world_mut().write_message(GamepadConnectionEvent::new(e, GamepadConnection::Connected { name: ids.2.into(), vendor_id: Some(ids.0), product_id: Some(ids.1) }));
    app.insert_resource(VirtualPad { entity: e, pending: Vec::new(), buttons: Vec::new(), axes: Vec::new() });
    app.add_systems(PreUpdate, flush.before(InputSystems));
    e
}

/// The same from a running app's systems.
pub fn connect_cmd(commands: &mut Commands, out: &mut MessageWriter<GamepadConnectionEvent>, ids: (u16, u16, &str)) -> Entity {
    let e = commands.spawn_empty().id();
    out.write(GamepadConnectionEvent::new(e, GamepadConnection::Connected { name: ids.2.into(), vendor_id: Some(ids.0), product_id: Some(ids.1) }));
    commands.insert_resource(VirtualPad { entity: e, pending: Vec::new(), buttons: Vec::new(), axes: Vec::new() });
    e
}

pub fn flush(pad: Option<ResMut<VirtualPad>>, mut out: MessageWriter<RawGamepadEvent>) {
    let Some(mut pad) = pad else { return };
    for e in pad.pending.drain(..) {
        out.write(e);
    }
}

/// The raw trigger travel the controls read back as `v` (`actions::trigger` spreads 0.05..0.95 over 0..1).
pub fn trigger_raw(v: f64) -> f32 {
    (0.05 + v * 0.9) as f32
}
