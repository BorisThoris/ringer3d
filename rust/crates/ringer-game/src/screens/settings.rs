//! Settings (screens.tsx `settings`), bound to `save::Settings` and saved on every change:
//! your name (typed: up to 14 characters, Enter or the pad's A to finish, Esc or B to undo),
//! aim guide, brightness, graphics quality, effects and music volume, aim sensitivity, vibration, and
//! "Reset Tower progress" behind a confirm. (The online connection choice is the online
//! screen's: it can add its own row with the kit.)

use bevy::{
    input::{ButtonState, keyboard::{Key, KeyboardInput}},
    prelude::*,
};
use ringer_core::save::{GuideMode, Quality};

use super::Screen;
use crate::persist::GameSettings;
use crate::ui::{OverlayRoot, UiEvent, UiFocus, UiKit, UiValue, ink};

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Settings), build).add_systems(Update, (react, typing).chain().after(crate::ui::UiSet).run_if(in_state(Screen::Settings)))
            .add_systems(OnExit(Screen::Settings), |mut f: ResMut<UiFocus>| f.editing = false);
    }
}

/// The TS name field's limit.
pub const NAME_MAX: usize = 14;

/// The name being typed (None = not editing) and what it was before.
#[derive(Component)]
struct NameField {
    editing: Option<String>,
    before: String,
}

pub const GUIDES: [GuideMode; 3] = [GuideMode::Full, GuideMode::Short, GuideMode::Off];
pub const QUALITIES: [Quality; 3] = [Quality::Low, Quality::Medium, Quality::High];

/// The breakables row: Auto (follows graphics quality), Off, Low, High.
const BREAK_LEVELS: [Option<crate::breakables::BreakLevel>; 4] = [None, Some(crate::breakables::BreakLevel::Off), Some(crate::breakables::BreakLevel::Low), Some(crate::breakables::BreakLevel::High)];

fn build(mut ui: UiKit, gs: Res<GameSettings>, brk: Option<Res<crate::breakables::BreakSettings>>, cs: Option<Res<crate::controls::ControlSettings>>) {
    let s = &gs.s;
    let body = ui.screen_root(Screen::Settings, "Settings", true);
    // Two panels side by side so everything fits a 1280x800 (Steam Deck) screen.
    let cols = ui.row(body, 24.0);
    ui.commands.entity(cols).insert(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(24.0), align_items: AlignItems::FlexStart, ..default() });
    let panel_node = || Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), width: Val::Px(540.0), padding: UiRect::new(Val::Px(30.0), Val::Px(30.0), Val::Px(20.0), Val::Px(24.0)), ..default() };
    let p = ui.panel(cols);
    ui.commands.entity(p).insert(panel_node());
    let row = ui.row(p, 14.0);
    ui.label(row, "Your name");
    let t = ui.text(row, &s.player_name, 24.0, true, ink());
    ui.commands.entity(t).insert((NameField { editing: None, before: s.player_name.clone() }, Node { min_width: Val::Px(200.0), ..default() }));
    let change = ui.button_quiet(row, "Change", "set.name");
    // Confirming it from a pad on a Deck brings up Steam's floating keyboard (controls/deck.rs).
    ui.commands.entity(change).insert(crate::controls::TextField { mode: ringer_steam::input::KeyboardMode::SingleLine });
    ui.stepper(p, "Aim guide", &["Full", "Short", "Off"], GUIDES.iter().position(|g| *g == s.guide).unwrap_or(0), "set.guide");
    ui.heading(p, "Graphics");
    ui.slider(p, "Brightness", s.brightness, -1.0, 1.0, 0.1, "set.bright");
    ui.stepper(p, "Quality", &["Battery saver", "Balanced", "Best"], QUALITIES.iter().position(|q| *q == s.quality).unwrap_or(2), "set.quality");
    if let Some(b) = &brk {
        let i = BREAK_LEVELS.iter().position(|l| *l == b.choice).unwrap_or(0);
        ui.stepper(p, "Breakables", &["Auto", "Off", "Low", "High"], i, "set.breakables");
    }
    let p = ui.panel(cols);
    ui.commands.entity(p).insert(panel_node());
    ui.heading(p, "Sound & feel");
    ui.slider(p, "Effects volume", s.sfx, 0.0, 1.0, 0.05, "set.sfx");
    ui.slider(p, "Music volume", s.music, 0.0, 1.0, 0.05, "set.music");
    ui.slider(p, "Aim sensitivity", s.aim_sensitivity, 0.4, 2.0, 0.05, "set.aim");
    ui.toggle(p, "Vibration", s.haptics, "set.haptics");
    if let Some(c) = &cs {
        ui.slider(p, "Rumble strength", c.rumble_strength as f64, 0.0, 1.0, 0.1, crate::controls::UI_RUMBLE_STRENGTH);
    }
    let row = ui.row(p, 12.0);
    ui.button_danger(row, "Reset Tower progress", "set.reset");
}

#[allow(clippy::too_many_arguments)]
fn react(
    mut ev: MessageReader<UiEvent>,
    mut gs: ResMut<GameSettings>,
    mut ui: UiKit,
    overlays: Query<Entity, With<OverlayRoot>>,
    mut tower: crate::tower::TowerWriter,
    brk: Option<ResMut<crate::breakables::BreakSettings>>,
) {
    let mut brk = brk;
    for e in ev.read() {
        let s = &mut gs.s;
        match (e.action.as_str(), &e.value) {
            ("set.breakables", UiValue::Choice(i)) => {
                if let Some(b) = brk.as_deref_mut() {
                    crate::breakables::set_break_level(b, Some(&mut tower.saves), BREAK_LEVELS[(*i).min(3)]);
                }
                continue;
            }
            ("set.guide", UiValue::Choice(i)) => s.guide = GUIDES[*i],
            ("set.quality", UiValue::Choice(i)) => s.quality = QUALITIES[*i],
            ("set.sfx", UiValue::Slider(v)) => s.sfx = *v,
            ("set.music", UiValue::Slider(v)) => s.music = *v,
            ("set.aim", UiValue::Slider(v)) => s.aim_sensitivity = *v,
            ("set.bright", UiValue::Slider(v)) => s.brightness = *v,
            ("set.haptics", UiValue::Toggle(on)) => s.haptics = *on,
            ("set.name", UiValue::Pressed) => {
                // Handled by `typing` (start, or finish when already typing).
                continue;
            }
            ("set.reset", UiValue::Pressed) => {
                let card = ui.overlay(Screen::Settings);
                ui.heading(card, "Reset the Tower?");
                let t = ui.label(card, "Your climb, cleared fighters and unlocked fighters start over. Coins and marbles stay.");
                ui.commands.entity(t).insert(Node { max_width: Val::Px(440.0), ..default() });
                let row = ui.row(card, 14.0);
                ui.button_danger(row, "Reset", "set.reset.yes");
                ui.button_quiet(row, "Cancel", "set.reset.no");
                continue;
            }
            ("set.reset.yes", UiValue::Pressed) | ("set.reset.no", UiValue::Pressed) => {
                if e.action == "set.reset.yes" {
                    tower.reset();
                }
                for o in &overlays {
                    ui.commands.entity(o).despawn();
                }
                continue;
            }
            _ => continue,
        }
        gs.changed();
    }
}

/// Apply one key to the name being typed: Some(true) = done, Some(false) = undo.
pub fn type_key(name: &mut String, key: &Key) -> Option<bool> {
    match key {
        Key::Enter => return Some(true),
        Key::Escape => return Some(false),
        Key::Backspace => {
            name.pop();
        }
        Key::Space if name.chars().count() < NAME_MAX => name.push(' '),
        Key::Character(c) => {
            for ch in c.chars().filter(|c| !c.is_control()) {
                if name.chars().count() < NAME_MAX {
                    name.push(ch);
                }
            }
        }
        _ => {}
    }
    None
}

/// This frame's typing into an open text field: Some(true) = done, Some(false) = undo. A pad (any
/// road: gilrs, Steam Input) keeps with A / Start and undoes with B. Only a pad's: the keyboard's
/// Space and Backspace are typing here. `started`: the field opened this frame, and the press that
/// opened it is not also the one that closes it.
pub fn typed(text: &mut String, keys: &mut MessageReader<KeyboardInput>, actions: Option<&crate::controls::ActionState>, last: Option<&crate::controls::LastDevice>, started: bool) -> Option<bool> {
    let mut finish = None;
    for k in keys.read() {
        if k.state == ButtonState::Pressed && finish.is_none() && !started {
            finish = type_key(text, &k.logical_key);
        }
    }
    let pad = last.is_some_and(|l| l.device == crate::controls::InputDevice::Gamepad);
    if let (Some(a), true, false) = (actions, pad, started) {
        if a.just_pressed(crate::controls::Action::Confirm) || a.just_pressed(crate::controls::Action::Pause) {
            finish = Some(true);
        } else if a.just_pressed(crate::controls::Action::Back) {
            finish = Some(false);
        }
    }
    finish
}

/// The name field: "Change" starts typing, keys edit, Enter / A / "Change" keep it, Esc / B undo.
#[allow(clippy::too_many_arguments)]
fn typing(
    mut ev: MessageReader<UiEvent>,
    mut keys: MessageReader<KeyboardInput>,
    actions: Option<Res<crate::controls::ActionState>>,
    last: Option<Res<crate::controls::LastDevice>>,
    mut f: ResMut<UiFocus>,
    mut gs: ResMut<GameSettings>,
    mut field: Query<(&mut NameField, &mut Text)>,
) {
    let Ok((mut nf, mut text)) = field.single_mut() else { return };
    let mut finish: Option<bool> = None;
    let mut started = false;
    for e in ev.read() {
        if e.action == "set.name" {
            match nf.editing {
                None => {
                    nf.before = gs.s.player_name.clone();
                    nf.editing = Some(gs.s.player_name.clone());
                    f.editing = true;
                    started = true;
                }
                Some(_) => finish = Some(true),
            }
        }
    }
    if let Some(name) = nf.editing.as_mut() {
        finish = finish.or(typed(name, &mut keys, actions.as_deref(), last.as_deref(), started));
    } else {
        keys.clear();
    }
    match (finish, nf.editing.clone()) {
        (Some(keep), Some(name)) => {
            let name = name.trim().to_string();
            gs.s.player_name = if keep && !name.is_empty() { name } else { nf.before.clone() };
            gs.changed();
            nf.editing = None;
            f.editing = false;
            text.0 = gs.s.player_name.clone();
        }
        (None, Some(name)) => {
            let shown = format!("{name}_");
            if text.0 != shown {
                text.0 = shown;
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_field_types_up_to_fourteen_characters() {
        let mut n = String::from("Vee");
        assert_eq!(type_key(&mut n, &Key::Backspace), None);
        assert_eq!(type_key(&mut n, &Key::Character("ry long marble name".into())), None);
        assert_eq!(n, "Very long marb");
        assert_eq!(n.chars().count(), NAME_MAX);
        assert_eq!(type_key(&mut n, &Key::Enter), Some(true));
        assert_eq!(type_key(&mut n, &Key::Escape), Some(false));
    }
}
