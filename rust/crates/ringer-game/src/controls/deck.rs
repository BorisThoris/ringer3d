//! Steam Deck support: detection, the Deck graphics preset and frame cap, the long-frame clamp
//! after suspend/resume, pausing when the game loses focus (or the Steam overlay opens), the
//! Deck's floating keyboard for text fields, and the minimum text size rule.

use std::time::Duration;

use bevy::{prelude::*, window::WindowFocused};
use ringer_core::Phase;
use ringer_steam::{PlatformEvent, input::KeyboardMode};

use super::actions::OnDeck;
use crate::platform::{PlatformMsg, PlatformRes};
use crate::session::Session;

/// The longest frame the game ever simulates or integrates input over (s). After a suspend, a
/// stall or a breakpoint the virtual clock moves on by at most this, so the 60 Hz sim replays at
/// most 6 ticks and nothing "catches up".
pub const MAX_FRAME_DT: f64 = 0.1;

pub fn clamp_dt(dt: f64) -> f64 {
    dt.clamp(0.0, MAX_FRAME_DT)
}

// ---- text size --------------------------------------------------------------------------

/// Valve's Deck guidance: text at least ~9 px x-height at 1280x800.
pub const MIN_X_HEIGHT_PX: f32 = 9.0;

/// x-height / em of a TrueType/OpenType font, from its `OS/2` table (sxHeight, version >= 2)
/// and `head` (unitsPerEm). None if the tables are missing.
pub fn font_x_height_ratio(ttf: &[u8]) -> Option<f32> {
    let u16_at = |o: usize| ttf.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    let u32_at = |o: usize| ttf.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let n = u16_at(4)? as usize;
    let mut head = None;
    let mut os2 = None;
    for i in 0..n {
        let rec = 12 + i * 16;
        let tag = ttf.get(rec..rec + 4)?;
        let off = u32_at(rec + 8)? as usize;
        match tag {
            b"head" => head = Some(off),
            b"OS/2" => os2 = Some(off),
            _ => {}
        }
    }
    let upm = u16_at(head? + 18)? as f32;
    let os2 = os2?;
    if u16_at(os2)? < 2 {
        return None;
    }
    let x = u16_at(os2 + 86)? as i16 as f32;
    (x > 0.0 && upm > 0.0).then_some(x / upm)
}

/// The smallest font size (px, as authored, before `UiScale`) whose x-height still reaches
/// [`MIN_X_HEIGHT_PX`] on a 1280x800 screen at `ui_scale`.
pub fn min_font_px(x_height_ratio: f32, ui_scale: f32) -> f32 {
    (MIN_X_HEIGHT_PX / x_height_ratio / ui_scale).ceil()
}

// ---- detection and graphics preset --------------------------------------------------------

/// Graphics presets. `Deck*` target the Deck's 1280x800 panel; the fps cap is in-game (the
/// Deck's own Quick Access limiter also works and is the better one when set).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GraphicsPreset {
    #[default]
    Desktop,
    Deck60,
    Deck45,
    Deck40,
}

impl GraphicsPreset {
    pub fn fps_cap(self) -> Option<u32> {
        match self {
            GraphicsPreset::Desktop => None,
            GraphicsPreset::Deck60 => Some(60),
            GraphicsPreset::Deck45 => Some(45),
            GraphicsPreset::Deck40 => Some(40),
        }
    }
    /// MSAA samples the view should use.
    pub fn msaa(self) -> u32 {
        if self == GraphicsPreset::Desktop { 4 } else { 2 }
    }
    /// Shadow map size for the key light (view.rs).
    pub fn shadow_map(self) -> usize {
        if self == GraphicsPreset::Desktop { 2048 } else { 1024 }
    }
    pub fn label(self) -> &'static str {
        match self {
            GraphicsPreset::Desktop => "Desktop",
            GraphicsPreset::Deck60 => "Deck 60 fps",
            GraphicsPreset::Deck45 => "Deck 45 fps",
            GraphicsPreset::Deck40 => "Deck 40 fps (battery)",
        }
    }
}

#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct DeckProfile {
    pub on_deck: bool,
    /// Steam's Big Picture / Game Mode (SteamTenfoot=1): a TV or Deck, pad in hand.
    pub big_picture: bool,
    pub preset: GraphicsPreset,
}

fn env_flag(k: &str) -> bool {
    std::env::var(k).is_ok_and(|v| v == "1")
}

/// Steam sets `SteamDeck=1` for games it starts on a Deck (native and Proton alike).
pub fn detect(platform_says: bool) -> DeckProfile {
    let on_deck = platform_says || env_flag("SteamDeck") || env_flag("RINGER_DECK");
    DeckProfile { on_deck, big_picture: env_flag("SteamTenfoot"), preset: if on_deck { GraphicsPreset::Deck60 } else { GraphicsPreset::Desktop } }
}

fn setup_deck(mut commands: Commands, p: Option<Res<PlatformRes>>, mut time: ResMut<Time<Virtual>>, mut windows: Query<&mut Window>) {
    time.set_max_delta(Duration::from_secs_f64(MAX_FRAME_DT));
    let prof = detect(p.is_some_and(|p| p.get().on_steam_deck()));
    if prof.on_deck {
        info!("ringer: Steam Deck: preset {:?}, fullscreen, {:?} fps cap", prof.preset, prof.preset.fps_cap());
        for mut w in &mut windows {
            w.mode = bevy::window::WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Current);
            w.present_mode = bevy::window::PresentMode::AutoVsync;
        }
    }
    commands.insert_resource(OnDeck(prof.on_deck));
    commands.insert_resource(prof);
}

/// A sleep-based cap (native only; the browser paces itself). Runs last in the frame.
fn frame_cap(prof: Res<DeckProfile>, mut last: Local<Option<std::time::Instant>>) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(fps) = prof.preset.fps_cap() else { return };
        let budget = Duration::from_secs_f64(1.0 / fps as f64);
        let now = std::time::Instant::now();
        if let Some(prev) = *last {
            let spent = now - prev;
            if spent < budget {
                std::thread::sleep(budget - spent);
            }
        }
        *last = Some(std::time::Instant::now());
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (prof, &mut last);
    }
}

// ---- pause on focus loss -------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseWhy {
    /// The player pressed Pause.
    Player,
    /// The window lost focus (alt-tab, the Deck's Steam button, suspend).
    FocusLost,
    /// The Steam overlay opened.
    Overlay,
}

/// "Pause the match now" for the screens' pause menu. Until a screen adopts it
/// (`FocusPause::adopted`), focus and overlay pauses hold `Session::paused` here and release it
/// when focus returns.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PauseRequest {
    pub why: PauseWhy,
}

#[derive(Resource, Default, Debug)]
pub struct FocusPause {
    /// A pause menu handles `PauseRequest` (and unpausing): this layer only sends messages.
    pub adopted: bool,
    /// We paused the session ourselves and will release it on refocus.
    pub held: bool,
}

/// This frame's focus change, gathered from whichever sources the app has.
#[derive(Resource, Default)]
struct FocusChange(Option<(bool, PauseWhy)>);

fn window_focus(mut r: MessageReader<WindowFocused>, mut c: ResMut<FocusChange>) {
    for f in r.read() {
        c.0 = Some((!f.focused, PauseWhy::FocusLost));
    }
}

fn overlay_focus(mut r: MessageReader<PlatformMsg>, mut c: ResMut<FocusChange>) {
    for m in r.read() {
        if let PlatformEvent::OverlayActive(on) = m.0 {
            c.0 = Some((on, PauseWhy::Overlay));
        }
    }
}

fn focus_pause(mut change: ResMut<FocusChange>, mut fp: ResMut<FocusPause>, s: Option<ResMut<Session>>, mut out: MessageWriter<PauseRequest>) {
    let lost = change.0.take();
    let Some((gone, why)) = lost else { return };
    let Some(mut s) = s else { return };
    if gone {
        if s.m.phase == Phase::GameOver {
            return;
        }
        out.write(PauseRequest { why });
        if !fp.adopted && !s.paused {
            s.paused = true;
            fp.held = true;
            info!("ringer: paused ({why:?})");
        }
    } else if fp.held {
        fp.held = false;
        s.paused = false;
        info!("ringer: resumed (focus back)");
    }
}

// ---- on-screen keyboard -------------------------------------------------------------------

/// Marks a text field: confirming it (focus layer) asks for the Deck's floating keyboard.
#[derive(Component, Clone, Copy, Debug)]
pub struct TextField {
    pub mode: KeyboardMode,
}

/// Ask for the floating keyboard over `rect` (logical px; converted to window px here).
#[derive(Message, Clone, Copy, Debug)]
pub struct OnScreenKeyboard {
    pub rect: Rect,
    pub mode: KeyboardMode,
}

/// What became of each keyboard request (tests and the log read it).
#[derive(Resource, Default, Debug)]
pub struct KeyboardRequests {
    pub shown: Vec<(KeyboardMode, [i32; 4])>,
    /// Requests where there was no Deck keyboard to show (keyboard in hand, or no Steam).
    pub skipped: u32,
}

fn on_screen_keyboard(
    mut msgs: MessageReader<OnScreenKeyboard>,
    prof: Res<DeckProfile>,
    platform: Option<Res<PlatformRes>>,
    over: Option<Res<super::PadsOverride>>,
    windows: Query<&Window>,
    mut log: ResMut<KeyboardRequests>,
) {
    for m in msgs.read() {
        let scale = windows.iter().next().map(|w| w.scale_factor()).unwrap_or(1.0);
        let r = [(m.rect.min.x * scale) as i32, (m.rect.min.y * scale) as i32, (m.rect.width() * scale) as i32, (m.rect.height() * scale) as i32];
        let services = over.as_ref().map(|o| &*o.0).or_else(|| platform.as_ref().and_then(|p| p.get().pads()));
        let shown = (prof.on_deck || prof.big_picture) && services.is_some_and(|s| s.show_keyboard(m.mode, r));
        if shown {
            log.shown.push((m.mode, r));
        } else {
            log.skipped += 1;
        }
    }
}

pub struct DeckPlugin;

impl Plugin for DeckPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DeckProfile>()
            .init_resource::<OnDeck>()
            .init_resource::<FocusPause>()
            .init_resource::<KeyboardRequests>()
            .add_message::<PauseRequest>()
            .add_message::<OnScreenKeyboard>()
            .init_resource::<FocusChange>()
            .add_systems(PreStartup, setup_deck)
            .add_systems(
                Update,
                (
                    window_focus.run_if(resource_exists::<Messages<WindowFocused>>),
                    overlay_focus.run_if(resource_exists::<Messages<PlatformMsg>>),
                    focus_pause,
                )
                    .chain(),
            )
            .add_systems(Update, on_screen_keyboard)
            .add_systems(Last, frame_cap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dt_clamp() {
        assert_eq!(clamp_dt(30.0), MAX_FRAME_DT);
        assert_eq!(clamp_dt(1.0 / 60.0), 1.0 / 60.0);
        assert_eq!(clamp_dt(-1.0), 0.0);
    }

    #[test]
    fn x_height_of_the_game_fonts() {
        let body = font_x_height_ratio(include_bytes!("../../assets/fonts/Manrope.ttf")).unwrap();
        let title = font_x_height_ratio(include_bytes!("../../assets/fonts/BricolageGrotesque.ttf")).unwrap();
        assert!((0.4..0.65).contains(&body) && (0.4..0.65).contains(&title), "{body} {title}");
        println!("x-height/em: Manrope {body:.3}, Bricolage {title:.3}; min px at UiScale 1: {} / {}, at 1.25: {} / {}", min_font_px(body, 1.0), min_font_px(title, 1.0), min_font_px(body, 1.25), min_font_px(title, 1.25));
    }
}
