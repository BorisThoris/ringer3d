//! No-mouse play for the economy and online screens: every tappable control carries a
//! [`Control`] with a stable id (the same id across rebuilds) and joins the controls layer's
//! focus ([`crate::controls::Focusable`]: one focus, one ring, every device). Confirm on the
//! focused one puts a tap at its centre, so it takes exactly the road a mouse click takes.
//!
//! Text entry goes through one function, [`request_text`]: a screen asks for a field, the
//! hardware keyboard types into [`TextEntry`] here, and a Deck on-screen keyboard (Steam's
//! floating gamepad text input) can serve the same request: watch `TextEntry::active`, show the
//! keyboard, then call [`TextEntry::submit`] with what was typed.

use bevy::{
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    },
    prelude::*,
    ui::{ComputedNode, UiGlobalTransform},
};

use super::kit::{self, UiPointer};
use crate::controls::{FocusActivated, Focusable};

/// A control the pad / keyboard can reach. `id` is stable across rebuilds of its screen.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Control {
    pub id: String,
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
        app.init_resource::<TextEntry>()
            .add_systems(Update, (keys, adopt, press).chain().in_set(NavSet).after(crate::session::SessionSet))
            .add_systems(PreUpdate, hold_shell_keys);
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

/// The hardware keyboard into the text field being edited (navigation is the controls layer's).
fn keys(mut input: Option<MessageReader<KeyboardInput>>, mut entry: ResMut<TextEntry>) {
    let Some(input) = input.as_mut() else { return };
    for k in input.read() {
        if k.state != ButtonState::Pressed {
            continue;
        }
        let Some(r) = entry.active.as_mut().filter(|r| !r.done) else { continue };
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
    }
}

/// Every control joins the one focus (screen scope: these screens are the screen).
fn adopt(mut commands: Commands, q: Query<Entity, (With<Control>, Without<Focusable>)>) {
    for e in &q {
        commands.entity(e).insert(Focusable::default());
    }
}

/// Confirm on a focused control taps its centre.
fn press(msgs: Option<MessageReader<FocusActivated>>, mut p: Option<ResMut<UiPointer>>, q: Query<(&ComputedNode, &UiGlobalTransform), With<Control>>) {
    let Some(mut msgs) = msgs else { return };
    for m in msgs.read() {
        if let (Ok((n, t)), Some(p)) = (q.get(m.0), p.as_mut()) {
            let at = kit::centre(n, t);
            p.tap = Some((at, at));
        }
    }
}

/// Gives every new entity with an action component `A` a [`Control`] (id = its action).
pub fn mark_controls<A: Component + std::fmt::Debug>(mut commands: Commands, q: Query<(Entity, &A), Added<A>>) {
    for (e, a) in &q {
        commands.entity(e).insert(Control { id: format!("{a:?}") });
    }
}
