//! Steam Input extras for the game's controls layer, beyond [`Platform::input_frame`]: which
//! controller is in hand (for glyph style), Valve's own glyph art for a bound action, rumble
//! through Steam (TriggerVibration, so it reaches the Deck's haptics and remapped pads), and the
//! Deck's floating on-screen keyboard for text fields.
//!
//! Reached through [`Platform::pads`](crate::Platform::pads), which is `None` on the null
//! platform and on wasm32: the game then uses its own gamepad rumble and drawn glyphs.
//! [`NullPads`] records calls for tests.

use std::sync::Mutex;

use crate::catalog::ActionSet;

/// The controller family Steam reports for the first pad (GetInputTypeForHandle).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PadKind {
    Xbox,
    PlayStation,
    Switch,
    SteamDeck,
    SteamController,
    Generic,
}

/// Valve's PNG glyph sizes (32, 128, 256 px).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlyphSize {
    Small,
    Medium,
    Large,
}

/// The floating keyboard's layout (EFloatingGamepadTextInputMode).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardMode {
    SingleLine,
    MultipleLines,
    Email,
    Numeric,
}

/// What the controls layer asks of Steam Input beyond action frames.
pub trait PadServices: Send + Sync {
    /// The first connected controller's family, or None (none connected, Steam Input off).
    fn pad_kind(&self) -> Option<PadKind>;
    /// File path of Valve's PNG for the first origin `action` (of `set`) is bound to on the first
    /// controller. Steam ships these files; they are its runtime art, read straight from disk.
    fn glyph_png(&self, set: &ActionSet, action: &str, size: GlyphSize) -> Option<String>;
    /// Steam's name for that origin ("A Button"), for screen readers and tooltips.
    fn origin_name(&self, set: &ActionSet, action: &str) -> Option<String>;
    /// Rumble the first controller: motor speeds 0..1. Steam keeps it running until the next call,
    /// so the caller sends (0, 0) to stop.
    fn vibrate(&self, left: f32, right: f32) -> bool;
    /// ShowFloatingGamepadTextInput over `rect` (x, y, w, h in window pixels): the Deck's keyboard
    /// types into the game as ordinary key events. False when Steam won't show it.
    fn show_keyboard(&self, mode: KeyboardMode, rect: [i32; 4]) -> bool;
}

/// One call to [`NullPads`].
#[derive(Clone, Debug, PartialEq)]
pub enum PadCall {
    Vibrate(f32, f32),
    Keyboard(KeyboardMode, [i32; 4]),
}

/// A pretend Steam Input for tests: answers with `kind` and records every call.
#[derive(Default)]
pub struct NullPads {
    pub kind: Option<PadKind>,
    log: Mutex<Vec<PadCall>>,
}

impl NullPads {
    pub fn new(kind: Option<PadKind>) -> Self {
        NullPads { kind, log: Mutex::default() }
    }
    pub fn calls(&self) -> Vec<PadCall> {
        self.log.lock().unwrap().clone()
    }
}

impl PadServices for NullPads {
    fn pad_kind(&self) -> Option<PadKind> {
        self.kind
    }
    fn glyph_png(&self, _: &ActionSet, _: &str, _: GlyphSize) -> Option<String> {
        None
    }
    fn origin_name(&self, _: &ActionSet, _: &str) -> Option<String> {
        None
    }
    fn vibrate(&self, left: f32, right: f32) -> bool {
        self.log.lock().unwrap().push(PadCall::Vibrate(left, right));
        self.kind.is_some()
    }
    fn show_keyboard(&self, mode: KeyboardMode, rect: [i32; 4]) -> bool {
        self.log.lock().unwrap().push(PadCall::Keyboard(mode, rect));
        true
    }
}

/// Motor speed (0..1) as Steam's 0..65535.
pub fn motor_speed(v: f32) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0).round() as u16
}

#[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
mod steam_impl {
    use std::ffi::CStr;

    use steamworks::{FloatingGamepadTextInputMode, sys};

    use super::*;
    use crate::catalog::ActionKind;
    use crate::steam::SteamPlatform;

    /// ISteamInput's raw pointer (the safe `Input` keeps its own private). Valid once SteamAPI is
    /// up; `input_frame` has run `Input::init` by the time the controls layer asks for glyphs.
    fn raw() -> *mut sys::ISteamInput {
        unsafe { sys::SteamAPI_SteamInput_v006() }
    }

    fn first_pad(input: &steamworks::Input) -> Option<sys::InputHandle_t> {
        let mut handles = [0 as sys::InputHandle_t; sys::STEAM_INPUT_MAX_COUNT as usize];
        let n = input.get_connected_controllers_slice(&mut handles[..]);
        handles[..n.min(handles.len())].iter().copied().find(|&h| h != 0)
    }

    fn first_origin(p: &SteamPlatform, set: &ActionSet, action: &str) -> Option<sys::EInputActionOrigin> {
        let input = p.client().input();
        let pad = first_pad(&input)?;
        let a = set.actions.iter().find(|a| a.name == action)?;
        let set_h = input.get_action_set_handle(set.name);
        if set_h == 0 {
            return None;
        }
        let origins = match a.kind {
            ActionKind::Button => input.get_digital_action_origins(pad, set_h, input.get_digital_action_handle(a.name)),
            _ => input.get_analog_action_origins(pad, set_h, input.get_analog_action_handle(a.name)),
        };
        origins.into_iter().find(|o| *o != sys::EInputActionOrigin::k_EInputActionOrigin_None)
    }

    impl PadServices for SteamPlatform {
        fn pad_kind(&self) -> Option<PadKind> {
            let input = self.client().input();
            let pad = first_pad(&input)?;
            use steamworks::InputType as T;
            Some(match input.get_input_type_for_handle(pad) {
                T::XBox360Controller | T::XBoxOneController => PadKind::Xbox,
                T::PS3Controller | T::PS4Controller | T::PS5Controller => PadKind::PlayStation,
                T::SwitchJoyConPair | T::SwitchJoyConSingle | T::SwitchProController => PadKind::Switch,
                T::SteamDeckController => PadKind::SteamDeck,
                T::SteamController => PadKind::SteamController,
                _ => PadKind::Generic,
            })
        }
        fn glyph_png(&self, set: &ActionSet, action: &str, size: GlyphSize) -> Option<String> {
            let origin = first_origin(self, set, action)?;
            let size = match size {
                GlyphSize::Small => sys::ESteamInputGlyphSize::k_ESteamInputGlyphSize_Small,
                GlyphSize::Medium => sys::ESteamInputGlyphSize::k_ESteamInputGlyphSize_Medium,
                GlyphSize::Large => sys::ESteamInputGlyphSize::k_ESteamInputGlyphSize_Large,
            };
            let path = unsafe { sys::SteamAPI_ISteamInput_GetGlyphPNGForActionOrigin(raw(), origin, size, 0) };
            if path.is_null() {
                return None;
            }
            let s = unsafe { CStr::from_ptr(path) }.to_string_lossy().into_owned();
            (!s.is_empty()).then_some(s)
        }
        fn origin_name(&self, set: &ActionSet, action: &str) -> Option<String> {
            let origin = first_origin(self, set, action)?;
            Some(self.client().input().get_string_for_action_origin(origin))
        }
        fn vibrate(&self, left: f32, right: f32) -> bool {
            let input = self.client().input();
            let Some(pad) = first_pad(&input) else { return false };
            unsafe { sys::SteamAPI_ISteamInput_TriggerVibration(raw(), pad, motor_speed(left), motor_speed(right)) };
            true
        }
        fn show_keyboard(&self, mode: KeyboardMode, rect: [i32; 4]) -> bool {
            let mode = match mode {
                KeyboardMode::SingleLine => FloatingGamepadTextInputMode::SingleLine,
                KeyboardMode::MultipleLines => FloatingGamepadTextInputMode::MultipleLines,
                KeyboardMode::Email => FloatingGamepadTextInputMode::Email,
                KeyboardMode::Numeric => FloatingGamepadTextInputMode::Numeric,
            };
            self.client().utils().show_floating_gamepad_text_input(mode, rect[0], rect[1], rect[2], rect[3], || {})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NullPlatform, Platform};

    #[test]
    fn null_platform_has_no_steam_input_extras() {
        assert!(NullPlatform::default().pads().is_none());
    }

    #[test]
    fn null_pads_record_rumble_and_keyboard_calls() {
        let p = NullPads::new(Some(PadKind::SteamDeck));
        assert_eq!(p.pad_kind(), Some(PadKind::SteamDeck));
        assert!(p.vibrate(0.5, 1.0));
        assert!(p.show_keyboard(KeyboardMode::Numeric, [10, 20, 300, 40]));
        assert_eq!(p.calls(), vec![PadCall::Vibrate(0.5, 1.0), PadCall::Keyboard(KeyboardMode::Numeric, [10, 20, 300, 40])]);
        assert!(p.glyph_png(&crate::catalog::SET_RING, "shoot", GlyphSize::Small).is_none());
    }

    #[test]
    fn motor_speeds_clamp_to_steams_range() {
        assert_eq!((motor_speed(-1.0), motor_speed(0.5), motor_speed(2.0)), (0, 32768, 65535));
    }
}
