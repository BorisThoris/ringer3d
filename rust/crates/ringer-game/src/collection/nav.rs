//! No-mouse play for the economy and online screens: every tappable control carries a
//! [`Control`] with a stable id (the same id across rebuilds), focus moves between controls with
//! [`MenuNav`] directions (Steam Input's menu set, the controls layer, or the arrow keys here),
//! and Select presses the focused one by putting a tap at its centre, so it takes exactly the
//! road a mouse click takes. The focused control gets an outline.
//!
//! Text entry goes through one function, [`request_text`]: a screen asks for a field, the
//! hardware keyboard types into [`TextEntry`] here, and a Deck on-screen keyboard (Steam's
//! floating gamepad text input) can serve the same request: watch `TextEntry::active`, show the
//! keyboard, then call [`TextEntry::submit`] with what was typed.

use bevy::{
    input::{
        ButtonState,
        keyboard::{Key, KeyCode, KeyboardInput},
    },
    prelude::*,
    ui::{ComputedNode, UiGlobalTransform},
};

use super::kit::{self, UiPointer};
use crate::platform::MenuNav;

/// A control the pad / keyboard can reach. `id` is stable across rebuilds of its screen.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Control {
    pub id: String,
}

/// The focused control's id.
#[derive(Resource, Default, Debug)]
pub struct NavFocus {
    pub id: Option<String>,
}

/// Arrow keys / Enter here send [`MenuNav`] (set false when another layer already maps the
/// keyboard to menu actions, so a key does not move twice).
#[derive(Resource, Debug)]
pub struct KeysToNav(pub bool);

impl Default for KeysToNav {
    fn default() -> Self {
        KeysToNav(true)
    }
}

/// One text field being edited.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRequest {
    /// Which field (e.g. "room-code").
    pub field: &'static str,
    pub text: String,
    pub max_len: usize,
    /// Only these characters are kept (ASCII letters, letters+digits, ...).
    pub allow: Allow,
    /// Finished (Enter, or the on-screen keyboard's OK).
    pub done: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Allow {
    Letters,
    LettersDigits,
    Any,
}

impl Allow {
    fn keep(self, c: char) -> bool {
        match self {
            Allow::Letters => c.is_ascii_alphabetic(),
            Allow::LettersDigits => c.is_ascii_alphanumeric(),
            Allow::Any => !c.is_control(),
        }
    }
}

#[derive(Resource, Default, Debug)]
pub struct TextEntry {
    pub active: Option<TextRequest>,
}

impl TextEntry {
    /// The on-screen keyboard's result: replaces the text and finishes the entry.
    pub fn submit(&mut self, text: &str) {
        if let Some(r) = &mut self.active {
            r.text = text.chars().filter(|c| r.allow.keep(*c)).take(r.max_len).collect();
            r.done = true;
        }
    }
    /// The text of `field` while it is being edited.
    pub fn text_of(&self, field: &str) -> Option<&str> {
        self.active.as_ref().filter(|r| r.field == field).map(|r| r.text.as_str())
    }
}

/// THE way the screens ask for text (keyboard now; the Deck's on-screen keyboard hooks here).
pub fn request_text(entry: &mut TextEntry, field: &'static str, initial: &str, max_len: usize, allow: Allow) {
    entry.active = Some(TextRequest { field, text: initial.chars().take(max_len).collect(), max_len, allow, done: false });
}

pub struct NavPlugin;

impl Plugin for NavPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<NavFocus>()
            .init_resource::<KeysToNav>()
            .init_resource::<TextEntry>()
            .add_systems(
                Update,
                (keys, focus_move)
                    .chain()
                    .in_set(NavSet)
                    .after(crate::session::SessionSet)
                    .run_if(resource_exists::<Messages<MenuNav>>),
            )
            .add_systems(PreUpdate, hold_shell_keys)
            .add_systems(PostUpdate, outline);
    }
}

/// While a field of ours has the keyboard, the shell's widget navigation pauses (its WASD,
/// Backspace and Escape would otherwise move focus or leave the screen mid-word).
fn hold_shell_keys(entry: Res<TextEntry>, focus: Option<ResMut<crate::ui::UiFocus>>, mut held: Local<bool>) {
    let Some(mut focus) = focus else { return };
    let typing = entry.active.as_ref().is_some_and(|r| !r.done);
    if typing && !focus.editing {
        focus.editing = true;
        *held = true;
    } else if !typing && *held {
        focus.editing = false;
        *held = false;
    }
}

/// Runs before the screens read taps (they order themselves after it).
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct NavSet;

/// The hardware keyboard: into the text field being edited, else arrows / Enter as MenuNav.
fn keys(mut input: Option<MessageReader<KeyboardInput>>, mut entry: ResMut<TextEntry>, to_nav: Res<KeysToNav>, mut nav: MessageWriter<MenuNav>) {
    let Some(input) = input.as_mut() else { return };
    for k in input.read() {
        if k.state != ButtonState::Pressed {
            continue;
        }
        if let Some(r) = entry.active.as_mut().filter(|r| !r.done) {
            match &k.logical_key {
                Key::Character(s) => {
                    for ch in s.chars().filter(|c| r.allow.keep(*c)) {
                        if r.text.chars().count() < r.max_len {
                            r.text.push(ch);
                        }
                    }
                }
                Key::Backspace => {
                    r.text.pop();
                }
                Key::Enter | Key::Escape => r.done = true,
                _ => {}
            }
            continue;
        }
        if !to_nav.0 {
            continue;
        }
        let n = match k.key_code {
            KeyCode::ArrowUp => MenuNav::Up,
            KeyCode::ArrowDown => MenuNav::Down,
            KeyCode::ArrowLeft => MenuNav::Left,
            KeyCode::ArrowRight => MenuNav::Right,
            KeyCode::Enter | KeyCode::Space => MenuNav::Select,
            KeyCode::KeyQ => MenuNav::PrevTab,
            KeyCode::KeyE => MenuNav::NextTab,
            _ => continue,
        };
        nav.write(n);
    }
}

/// Directions move the focus to the nearest control that way; Select taps it.
fn focus_move(mut nav: MessageReader<MenuNav>, mut focus: ResMut<NavFocus>, mut p: Option<ResMut<UiPointer>>, q: Query<(&Control, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>) {
    let live: Vec<(&str, Vec2)> = q.iter().filter(|(_, n, _, v)| v.get() && n.size().x > 0.0).map(|(c, n, t, _)| (c.id.as_str(), kit::centre(n, t))).collect();
    if live.is_empty() {
        nav.clear();
        return;
    }
    let cur = focus.id.as_deref().and_then(|id| live.iter().find(|(i, _)| *i == id)).map(|(_, p)| *p);
    for n in nav.read() {
        let dir = match n {
            MenuNav::Up => Vec2::NEG_Y,
            MenuNav::Down => Vec2::Y,
            MenuNav::Left => Vec2::NEG_X,
            MenuNav::Right => Vec2::X,
            MenuNav::Select => {
                if let (Some(at), Some(p)) = (cur, p.as_mut()) {
                    p.tap = Some((at, at));
                }
                continue;
            }
            _ => continue,
        };
        let Some(from) = cur else {
            // Nothing focused yet: the top-left control.
            focus.id = live.iter().min_by(|a, b| (a.1.y * 4.0 + a.1.x).total_cmp(&(b.1.y * 4.0 + b.1.x))).map(|(i, _)| i.to_string());
            continue;
        };
        let best = live
            .iter()
            .filter_map(|(id, p)| {
                let d = *p - from;
                let along = d.dot(dir);
                (along > 4.0).then(|| (*id, along + 2.5 * (d - dir * along).length()))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((id, _)) = best {
            focus.id = Some(id.to_string());
        }
    }
}

/// The focused control wears an outline (the skin may restyle it).
fn outline(mut commands: Commands, focus: Res<NavFocus>, q: Query<(Entity, &Control, Has<Outline>)>) {
    for (e, c, has) in &q {
        let want = focus.id.as_deref() == Some(c.id.as_str());
        if want && !has {
            commands.entity(e).insert(Outline { width: Val::Px(4.0), offset: Val::Px(3.0), color: kit::color(kit::YELLOW) });
        } else if !want && has {
            commands.entity(e).remove::<Outline>();
        }
    }
}

/// Gives every new entity with an action component `A` a [`Control`] (id = its action).
pub fn mark_controls<A: Component + std::fmt::Debug>(mut commands: Commands, q: Query<(Entity, &A), Added<A>>) {
    for (e, a) in &q {
        commands.entity(e).insert(Control { id: format!("{a:?}") });
    }
}
