//! Controls: one action layer for every device and the pieces a pad-only player needs.
//!
//! - [`actions`]: logical [`Action`]s from keyboard/mouse, touch, gamepads (gilrs natively, the
//!   browser Gamepad API on wasm32) and Steam Input action sets; [`ActionState`] each frame;
//!   [`ActiveActionSet`] (Menu / Match / Race); [`LastDevice`] for prompts.
//! - [`play`]: aim, fine aim, power trigger, charge, spin, shoot and placement for the match.
//! - [`focus`]: [`Focusable`] UI nodes, spatial d-pad navigation, the focus ring, Confirm/Back,
//!   shoulder-button tabs.
//! - [`glyphs`]: drawn Xbox/PlayStation/Deck/keyboard glyphs, Valve's glyphs under Steam,
//!   [`ButtonPrompt`] widgets and the match's prompt bar.
//! - [`rumble`]: capture, impact and charge-release rumble (Steam Input or gilrs).
//! - [`deck`]: Steam Deck detection and preset, frame cap, long-frame clamp, pause on focus
//!   loss, the floating keyboard for text fields, minimum text size.
//! - [`sim`]: a virtual gamepad on Bevy's raw gamepad road (tests, screenshot runs);
//!   [`padplay`] drives an offscreen match with it (`RINGER_PAD_AUTOPLAY`).

pub mod actions;
pub mod deck;
pub mod focus;
pub mod glyphs;
pub mod padplay;
pub mod padtour;
pub mod play;
pub mod rumble;
pub mod sim;

use std::sync::Arc;

use bevy::{input::InputSystems, prelude::*};
use ringer_steam::input::PadServices;

pub use actions::{Action, ActionSetKind, ActionState, ActiveActionSet, InputDevice, LastDevice, PadStyle};
pub use deck::{DeckProfile, GraphicsPreset, OnScreenKeyboard, PauseRequest, PauseWhy, TextField};
pub use focus::{FocusActivated, FocusBack, FocusNudge, FocusState, Focusable, TabStep};
pub use glyphs::{ButtonPrompt, GlyphStyle, spawn_prompt};
pub use play::PadShot;
pub use rumble::Rumble;

/// Player options for controls (the settings screen edits these; see `apply_settings_events`).
#[derive(Resource, Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ControlSettings {
    pub rumble: bool,
    /// 0..1, scales every rumble.
    pub rumble_strength: f32,
}

impl Default for ControlSettings {
    fn default() -> Self {
        ControlSettings { rumble: true, rumble_strength: 1.0 }
    }
}

/// Use these Steam Input extras instead of the platform's (tests: `ringer_steam::input::NullPads`).
#[derive(Resource, Clone)]
pub struct PadsOverride(pub Arc<dyn PadServices>);

/// Actions are read in PreUpdate after Bevy's input systems, so every Update system sees them.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ControlsSet;

/// The settings screen's widget actions this layer understands (UiKit `UiEvent`s).
pub const UI_RUMBLE: &str = "controls.rumble";
pub const UI_RUMBLE_STRENGTH: &str = "controls.rumble_strength";

/// Where `ControlSettings` are saved (a record in the game's saves).
pub const CONTROLS_KEY: &str = "ringer3d.controls.v1";

/// Load the saved controls once, then save them whenever they change. "Vibration" in the
/// settings (`GameSettings::haptics`) is the rumble switch: one setting, not two.
fn persist_settings(
    mut s: ResMut<ControlSettings>,
    saves: Option<ResMut<crate::platform::Saves>>,
    gs: Option<Res<crate::persist::GameSettings>>,
    mut loaded: Local<bool>,
) {
    let Some(mut saves) = saves else { return };
    if !*loaded {
        *loaded = true;
        let r: ControlSettings = crate::persist::read_record(&saves, CONTROLS_KEY);
        *s = r;
    }
    if let Some(g) = gs {
        if s.rumble != g.s.haptics {
            s.rumble = g.s.haptics;
        }
    }
    if s.is_changed() && !s.is_added() {
        crate::persist::write_record(&mut saves, CONTROLS_KEY, &*s);
    }
}

fn apply_settings_events(mut ev: MessageReader<crate::ui::UiEvent>, mut s: ResMut<ControlSettings>) {
    for e in ev.read() {
        match (e.action.as_str(), &e.value) {
            (UI_RUMBLE, crate::ui::UiValue::Toggle(on)) => s.rumble = *on,
            (UI_RUMBLE_STRENGTH, crate::ui::UiValue::Slider(v)) => s.rumble_strength = *v as f32,
            _ => {}
        }
    }
}

/// Marble Mountain from the action layer: Steer, Throttle, Brake, Jump, Respawn and Pause under the
/// Race set (Steam Input's race set, gilrs pads, the keyboard), Confirm / Back on the results.
/// The race's own raw gamepad read steps aside (`owns_gamepad`).
fn race_controls(actions: Res<ActionState>, set: Res<ActiveActionSet>, run: Option<Res<crate::race_mode::RaceRun>>, mut race: ResMut<crate::race_mode::RaceActions>) {
    race.owns_gamepad = true;
    if set.current() != ActionSetKind::Race {
        return;
    }
    let finished = run.is_some_and(|r| r.phase == crate::race_mode::RacePhase::Finished);
    let a = &*actions;
    let i = crate::race_mode::RaceIntent {
        steer: a.value(Action::Steer),
        push: a.value(Action::Throttle),
        brake: a.value(Action::Brake),
        jump: a.pressed(Action::Jump),
        jump_pressed: a.just_pressed(Action::Jump),
        respawn_pressed: a.just_pressed(Action::Respawn),
        again: finished && (a.just_pressed(Action::Confirm) || a.just_pressed(Action::Pause)),
        leave: finished && a.just_pressed(Action::Back),
        // Start mid-race opens the pause card (race_mode/pause.rs); with it up the set is Menu.
        pause: !finished && a.just_pressed(Action::Pause),
        resume: false,
    };
    race.intent.merge(&i);
}

/// Actions, device tracking, match controls, rumble and the Deck layer: no UI, no assets, so a
/// headless test app (MinimalPlugins + InputPlugin) can run it.
pub struct ControlsCorePlugin;

impl Plugin for ControlsCorePlugin {
    fn build(&self, app: &mut App) {
        let requested = if app.world().contains_resource::<crate::session::Session>() { ActionSetKind::Match } else { ActionSetKind::Menu };
        if !app.world().contains_resource::<ActiveActionSet>() {
            app.insert_resource(ActiveActionSet::new(requested));
        }
        app.init_resource::<ActionState>()
            .init_resource::<LastDevice>()
            .init_resource::<ControlSettings>()
            .init_resource::<PadShot>()
            .init_resource::<rumble::RumbleLog>()
            .add_message::<Rumble>()
            .add_plugins(deck::DeckPlugin)
            .add_systems(
                PreUpdate,
                (actions::cursor_device.run_if(resource_exists::<Messages<bevy::window::CursorMoved>>), actions::read_actions).chain().in_set(ControlsSet).after(InputSystems),
            )
            .add_systems(
                Update,
                (
                    play::match_controls.run_if(resource_exists::<crate::session::Session>).before(crate::session::SessionSet),
                    rumble::from_session.run_if(resource_exists::<crate::session::Session>).after(crate::session::SessionSet),
                    rumble::play_rumble.after(rumble::from_session).after(play::match_controls),
                ),
            )
            .add_systems(Update, apply_settings_events.run_if(resource_exists::<Messages<crate::ui::UiEvent>>))
            .add_systems(Update, persist_settings.after(apply_settings_events))
            .add_systems(Update, race_controls.run_if(resource_exists::<crate::race_mode::RaceActions>).before(crate::race_mode::RaceSet::Input));
    }
}

/// Everything: the core plus focus navigation, the focus ring, glyphs and prompts, and the
/// offscreen pad driver when `RINGER_PAD_AUTOPLAY` is set.
pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((ControlsCorePlugin, focus::FocusPlugin, glyphs::GlyphPlugin));
        if let Some(style) = padplay::wanted() {
            if app.world().contains_resource::<crate::session::Session>() {
                app.add_plugins(padplay::PadPlayPlugin { style });
            }
        }
    }
}
