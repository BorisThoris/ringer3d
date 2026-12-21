//! Button glyphs and prompts. The glyph set follows the device used last, the same frame:
//! keyboard keycaps, Xbox-, PlayStation- or Steam Deck-style pad buttons, all drawn here by
//! script (signed-distance shapes in the HUD's ink style; no downloaded or generated art).
//! Under Steam Input the prompt uses Valve's own glyph for whatever the player bound
//! (GetGlyphPNGForActionOrigin: Steam's runtime art, read from Steam's install at run time).
//!
//! Widget API: spawn a node with [`ButtonPrompt`] (one or more actions and a label); its
//! children are (re)built whenever the glyph set changes. [`spawn_prompt`] does it in one call.

use std::collections::HashMap;

use bevy::{
    asset::RenderAssetUsages,
    image::{CompressedImageFormats, ImageSampler, ImageType},
    prelude::*,
    text::{FontSize, FontSource, FontWeight},
};
use ringer_core::Phase;

use super::actions::{Action, ActionSetKind, ActiveActionSet, InputDevice, LastDevice, PadStyle, steam_action};
use crate::art::{self, Canvas, INK, Rgba};
use crate::hud::HudFonts;
use crate::platform::PlatformRes;
use crate::session::Session;

/// The glyph family on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlyphStyle {
    Keyboard,
    Xbox,
    PlayStation,
    Deck,
}

/// The style for a device (None: touch, where prompts hide).
pub fn style_for(last: &LastDevice) -> Option<GlyphStyle> {
    match last.device {
        InputDevice::KeyboardMouse => Some(GlyphStyle::Keyboard),
        InputDevice::Touch => None,
        InputDevice::Gamepad => Some(match last.pad_style {
            PadStyle::Xbox => GlyphStyle::Xbox,
            PadStyle::PlayStation => GlyphStyle::PlayStation,
            PadStyle::Deck => GlyphStyle::Deck,
        }),
    }
}

/// A physical control, as a glyph shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    South,
    East,
    West,
    North,
    BumperL,
    BumperR,
    TriggerL,
    TriggerR,
    StickL,
    StickR,
    DPadUpDown,
    DPadLeftRight,
    Start,
    Key(&'static str),
}

/// Where an action sits on a pad (mirrors `actions::gamepad`) or the keyboard (mirrors
/// `actions::keyboard`). None: that device has no prompt for it.
pub fn origin(a: Action, style: GlyphStyle) -> Option<Origin> {
    use Action as A;
    use Origin as O;
    if style == GlyphStyle::Keyboard {
        return Some(O::Key(match a {
            A::Up => "W",
            A::Down => "S",
            A::Left => "A",
            A::Right => "D",
            A::Confirm => "Enter",
            A::Back => "Esc",
            A::TabLeft => "Q",
            A::TabRight => "E",
            A::Pause => "Esc",
            A::Aim => "A D",
            A::FineAim => "Shift",
            A::Power => return None,
            A::Shoot => "Space",
            A::Cancel => "X",
            A::SpinLeft => "Q",
            A::SpinRight => "E",
            A::PlaceLeft => "Z",
            A::PlaceRight => "C",
            A::Camera => return None,
            A::Zoom => "R F",
            A::Steer => "A D",
            A::Throttle => "W",
            A::Brake => "S",
            A::Jump => "Space",
            A::Respawn => "R",
        }));
    }
    Some(match a {
        A::Up | A::Down | A::Zoom => O::DPadUpDown,
        A::Left | A::Right | A::PlaceLeft | A::PlaceRight => O::DPadLeftRight,
        A::Confirm | A::Shoot | A::Jump => O::South,
        A::Back | A::Cancel => O::East,
        A::TabLeft | A::SpinLeft => O::BumperL,
        A::TabRight | A::SpinRight => O::BumperR,
        A::Pause => O::Start,
        A::Aim | A::Steer => O::StickL,
        A::Camera => O::StickR,
        A::FineAim | A::Brake => O::TriggerL,
        A::Power | A::Throttle => O::TriggerR,
        A::Respawn => O::North,
    })
}

/// The text printed on a glyph ("" when the shape says it all).
pub fn glyph_text(o: Origin, style: GlyphStyle) -> &'static str {
    use GlyphStyle as S;
    use Origin as O;
    match (o, style) {
        (O::Key(k), _) => k,
        (O::South | O::East | O::West | O::North, S::PlayStation) => "",
        (O::South, _) => "A",
        (O::East, _) => "B",
        (O::West, _) => "X",
        (O::North, _) => "Y",
        (O::BumperL, S::Xbox) => "LB",
        (O::BumperR, S::Xbox) => "RB",
        (O::TriggerL, S::Xbox) => "LT",
        (O::TriggerR, S::Xbox) => "RT",
        (O::BumperL, _) => "L1",
        (O::BumperR, _) => "R1",
        (O::TriggerL, _) => "L2",
        (O::TriggerR, _) => "R2",
        (O::StickL, _) => "L",
        (O::StickR, _) => "R",
        (O::DPadUpDown | O::DPadLeftRight | O::Start, _) => "",
    }
}

fn face_colour(o: Origin, style: GlyphStyle) -> Rgba {
    match (style, o) {
        (GlyphStyle::Xbox, Origin::South) => Rgba::hex(0x3fae49),
        (GlyphStyle::Xbox, Origin::East) => Rgba::hex(0xe0453a),
        (GlyphStyle::Xbox, Origin::West) => Rgba::hex(0x2f7fe0),
        (GlyphStyle::Xbox, Origin::North) => Rgba::hex(0xf2b51c),
        (GlyphStyle::PlayStation, _) => Rgba::hex(0x232733),
        (GlyphStyle::Deck, _) => Rgba::hex(0x3a3d45),
        _ => Rgba::hex(0x2a2236),
    }
}

/// PlayStation face symbols' colours (cross, circle, square, triangle).
fn ps_symbol(o: Origin) -> Rgba {
    Rgba::hex(match o {
        Origin::South => 0x7aa7ff,
        Origin::East => 0xff6b6b,
        Origin::West => 0xf08fd0,
        _ => 0x45d6a8,
    })
}

/// Width/height of a glyph's art in px (64 high; wide keycaps grow).
pub fn glyph_size(o: Origin) -> UVec2 {
    match o {
        Origin::Key(k) if k.chars().count() > 1 => UVec2::new((40 + 16 * k.chars().count() as u32).min(160), 64),
        Origin::BumperL | Origin::BumperR => UVec2::new(84, 64),
        _ => UVec2::new(64, 64),
    }
}

/// Draw a glyph (the shape; text goes on top as a Text child).
pub fn draw(o: Origin, style: GlyphStyle) -> Image {
    let size = glyph_size(o);
    let (w, h) = (size.x as f32, size.y as f32);
    let mut c = Canvas::new(size.x, size.y);
    let mid = Vec2::new(w / 2.0, h / 2.0 - 1.0);
    let ink_shadow = Vec2::new(1.5, 2.5);
    let cream = Rgba::hex(crate::ui::CREAM);
    let body = face_colour(o, style);
    let light = Rgba::hex(0xf4f1ea);
    match o {
        Origin::Key(_) => {
            let half = Vec2::new(w / 2.0 - 6.0, h / 2.0 - 8.0);
            c.inked(move |p| art::rbox(p, mid, half, 9.0), 2.5, Vec2::new(0.0, 4.0), move |p| if p.y > mid.y + half.y - 7.0 { cream.mix(Rgba::hex(INK), 0.18) } else { cream });
        }
        Origin::South | Origin::East | Origin::West | Origin::North => {
            c.inked(move |p| art::circle(p, mid, 24.0), 2.5, ink_shadow, move |_| body);
            if style == GlyphStyle::PlayStation {
                let col = ps_symbol(o);
                match o {
                    Origin::South => {
                        let (a, b) = (mid + Vec2::splat(-10.0), mid + Vec2::splat(10.0));
                        let (c1, d1) = (mid + Vec2::new(-10.0, 10.0), mid + Vec2::new(10.0, -10.0));
                        c.fill(move |p| art::segment(p, a, b, 2.8).min(art::segment(p, c1, d1, 2.8)), move |_| col);
                    }
                    Origin::East => c.fill(move |p| art::ring(p, mid, 11.0, 2.8), move |_| col),
                    Origin::West => c.fill(move |p| art::rbox(p, mid, Vec2::splat(11.0), 1.0).abs() - 2.6, move |_| col),
                    _ => {
                        let (a, b, d) = (mid + Vec2::new(0.0, -12.0), mid + Vec2::new(-11.0, 8.0), mid + Vec2::new(11.0, 8.0));
                        c.fill(move |p| art::segment(p, a, b, 2.6).min(art::segment(p, b, d, 2.6)).min(art::segment(p, d, a, 2.6)), move |_| col);
                    }
                }
            }
        }
        Origin::BumperL | Origin::BumperR => {
            let half = Vec2::new(w / 2.0 - 8.0, 14.0);
            let fill = if style == GlyphStyle::Xbox { Rgba::hex(0x2a2236) } else { body };
            c.inked(move |p| art::rbox(p, mid, half, 12.0), 2.5, ink_shadow, move |_| fill);
        }
        Origin::TriggerL | Origin::TriggerR => {
            let fill = if style == GlyphStyle::Xbox { Rgba::hex(0x2a2236) } else { body };
            // A trigger: rounded on top, square at the bottom.
            let shape = move |p: Vec2| art::rbox(p, mid + Vec2::new(0.0, -4.0), Vec2::new(19.0, 16.0), 14.0).min(art::rbox(p, mid + Vec2::new(0.0, 8.0), Vec2::new(19.0, 12.0), 3.0));
            c.inked(shape, 2.5, ink_shadow, move |_| fill);
        }
        Origin::StickL | Origin::StickR => {
            let fill = Rgba::hex(0x2a2236);
            c.inked(move |p| art::circle(p, mid, 25.0), 2.5, ink_shadow, move |_| fill);
            c.fill(move |p| art::ring(p, mid, 17.0, 1.6), move |_| light.a(0.75));
        }
        Origin::DPadUpDown | Origin::DPadLeftRight => {
            let arm = |v: bool| if v { Vec2::new(8.5, 23.0) } else { Vec2::new(23.0, 8.5) };
            let cross = move |p: Vec2| art::rbox(p, mid, arm(true), 3.0).min(art::rbox(p, mid, arm(false), 3.0));
            c.inked(cross, 2.5, ink_shadow, move |_| Rgba::hex(0x2a2236));
            let vertical = o == Origin::DPadUpDown;
            let hi = Rgba::hex(crate::ui::SUN);
            for s in [-1.0f32, 1.0] {
                let tip = if vertical { mid + Vec2::new(0.0, s * 15.0) } else { mid + Vec2::new(s * 15.0, 0.0) };
                c.fill(move |p| art::circle(p, tip, 5.0), move |_| hi);
            }
        }
        Origin::Start => {
            c.inked(move |p| art::circle(p, mid, 21.0), 2.5, ink_shadow, move |_| body);
            for dy in [-7.0f32, 0.0, 7.0] {
                let (a, b) = (mid + Vec2::new(-9.0, dy), mid + Vec2::new(9.0, dy));
                c.fill(move |p| art::segment(p, a, b, 1.8), move |_| light);
            }
        }
    }
    c.image()
}

/// A prompt: the glyph(s) for `actions` and a label. Spawn on a Node; children follow the device.
#[derive(Component, Clone, Debug)]
pub struct ButtonPrompt {
    pub actions: Vec<Action>,
    pub label: String,
    /// Glyph height in logical px.
    pub size: f32,
}

impl ButtonPrompt {
    pub fn new(actions: &[Action], label: &str) -> Self {
        ButtonPrompt { actions: actions.to_vec(), label: label.into(), size: 34.0 }
    }
}

/// When a prompt of the match bar shows.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptWhen {
    Always,
    /// First shot of a turn (the shooter can still move along the lag line).
    CanPlace,
}

/// Spawn a prompt under `parent`.
pub fn spawn_prompt(commands: &mut Commands, parent: Entity, actions: &[Action], label: &str) -> Entity {
    let e = commands.spawn((Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(6.0), ..default() }, ButtonPrompt::new(actions, label))).id();
    commands.entity(parent).add_child(e);
    e
}

/// Glyph art cache and what the prompts were last built for.
#[derive(Resource, Default)]
pub struct Glyphs {
    pub style: Option<GlyphStyle>,
    pub steam: bool,
    drawn: HashMap<(GlyphStyle, Origin), Handle<Image>>,
    steam_art: HashMap<String, Option<Handle<Image>>>,
    fonts: Option<HudFonts>,
    /// Bumped when the prompts must rebuild.
    pub generation: u32,
}

impl Glyphs {
    fn drawn(&mut self, images: &mut Assets<Image>, o: Origin, s: GlyphStyle) -> Handle<Image> {
        self.drawn.entry((s, o)).or_insert_with(|| images.add(draw(o, s))).clone()
    }
}

/// Valve's PNG for this action on the controller in hand, loaded once per file.
fn steam_glyph(g: &mut Glyphs, images: &mut Assets<Image>, platform: Option<&PlatformRes>, set: ActionSetKind, a: Action) -> Option<Handle<Image>> {
    let p = platform?;
    let services = p.get().pads()?;
    let name = steam_action(set, a)?;
    let path = services.glyph_png(set.steam(), name, ringer_steam::input::GlyphSize::Medium)?;
    g.steam_art
        .entry(path.clone())
        .or_insert_with(|| {
            let bytes = std::fs::read(&path).ok()?;
            Image::from_buffer(&bytes, ImageType::Extension("png"), CompressedImageFormats::NONE, true, ImageSampler::Default, RenderAssetUsages::RENDER_WORLD).ok().map(|i| images.add(i))
        })
        .clone()
}

fn setup_glyphs(mut g: ResMut<Glyphs>, fonts: Option<ResMut<Assets<Font>>>) {
    if let Some(mut f) = fonts {
        g.fonts = Some(crate::hud::font(&mut f));
    }
}

fn track_style(last: Res<LastDevice>, mut g: ResMut<Glyphs>) {
    let style = style_for(&last);
    let steam = last.steam && last.device == InputDevice::Gamepad;
    if g.style != style || g.steam != steam {
        g.style = style;
        g.steam = steam;
        g.generation += 1;
    }
}

#[derive(Component)]
struct BuiltFor(u32);

#[allow(clippy::too_many_arguments)]
fn build_prompts(
    mut commands: Commands,
    mut g: ResMut<Glyphs>,
    images: Option<ResMut<Assets<Image>>>,
    set: Res<ActiveActionSet>,
    platform: Option<Res<PlatformRes>>,
    q: Query<(Entity, &ButtonPrompt, Option<&BuiltFor>, Option<&Children>)>,
) {
    let Some(mut images) = images else { return };
    let gen_now = g.generation;
    for (e, p, built, children) in &q {
        if built.is_some_and(|b| b.0 == gen_now) {
            continue;
        }
        if let Some(ch) = children {
            for c in ch.iter() {
                commands.entity(c).despawn();
            }
        }
        commands.entity(e).insert(BuiltFor(gen_now));
        let Some(style) = g.style else { continue };
        let mut any = false;
        for a in &p.actions {
            let steam = if g.steam { steam_glyph(&mut g, &mut images, platform.as_deref(), set.current(), *a) } else { None };
            let (img, text, size) = match (steam, origin(*a, style)) {
                (Some(h), _) => (h, "", UVec2::splat(64)),
                (None, Some(o)) => (g.drawn(&mut images, o, style), glyph_text(o, style), glyph_size(o)),
                (None, None) => continue,
            };
            any = true;
            let hgt = p.size;
            let wid = hgt * size.x as f32 / size.y as f32;
            let glyph = commands.spawn((Node { width: Val::Px(wid), height: Val::Px(hgt), justify_content: JustifyContent::Center, align_items: AlignItems::Center, flex_shrink: 0.0, ..default() }, ImageNode::new(img))).id();
            commands.entity(e).add_child(glyph);
            if !text.is_empty() {
                if let Some(f) = &g.fonts {
                    let dark = style == GlyphStyle::Keyboard;
                    let col = if dark { Color::srgb_u8(0x17, 0x12, 0x1f) } else { Color::WHITE };
                    // Never under 14 px (Deck legibility), even on the short bumper pills.
                    let fs = (if text.chars().count() > 2 { hgt * 0.36 } else { hgt * 0.46 }).max(14.0);
                    let t = commands
                        .spawn((Text::new(text), TextFont { font: FontSource::Handle(f.title.clone()), font_size: FontSize::Px(fs), weight: FontWeight(800), ..default() }, TextColor(col), Node { margin: UiRect::bottom(Val::Px(hgt * 0.06)), ..default() }))
                        .id();
                    commands.entity(glyph).add_child(t);
                }
            }
        }
        if any && !p.label.is_empty() {
            if let Some(f) = &g.fonts {
                let t = commands
                    .spawn((Text::new(p.label.clone()), TextFont { font: FontSource::Handle(f.body.clone()), font_size: FontSize::Px(20.0), weight: FontWeight(700), ..default() }, TextColor(Color::srgb_u8(0xff, 0xf4, 0xdf))))
                    .id();
                commands.entity(e).add_child(t);
            }
        }
    }
}

// ---- the match's prompt bar ---------------------------------------------------------------

#[derive(Component)]
pub struct MatchPromptBar;

fn spawn_match_bar(mut commands: Commands, session: Option<Res<Session>>, images: Option<ResMut<Assets<Image>>>, mut house: Option<ResMut<crate::skin::adopt::HouseArt>>) {
    if session.is_none() {
        return;
    }
    let Some(mut images) = images else { return };
    let bg = images.add(art::panel(0x2a2236));
    // With the skin it is an LCD strip like the HUD's.
    crate::skin::adopt::register(&mut house, &[(&bg, crate::skin::Surface::Strip)]);
    // A full-width strip at the bottom centres the bar.
    let strip = commands
        .spawn((
            MatchPromptBar,
            Node { position_type: PositionType::Absolute, bottom: Val::Px(14.0), width: Val::Percent(100.0), justify_content: JustifyContent::Center, ..default() },
            GlobalZIndex(5),
            Visibility::Hidden,
        ))
        .id();
    let bar = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(18.0),
                padding: UiRect::new(Val::Px(22.0), Val::Px(26.0), Val::Px(10.0), Val::Px(14.0)),
                ..default()
            },
            crate::ui::sliced(bg),
        ))
        .id();
    commands.entity(strip).add_child(bar);
    let items: [(&[Action], &str, PromptWhen); 7] = [
        (&[Action::PlaceLeft], "Move", PromptWhen::CanPlace),
        (&[Action::Aim], "Aim", PromptWhen::Always),
        (&[Action::FineAim], "Fine", PromptWhen::Always),
        (&[Action::Power], "Power", PromptWhen::Always),
        (&[Action::Shoot], "Shoot", PromptWhen::Always),
        (&[Action::SpinLeft, Action::SpinRight], "Spin", PromptWhen::Always),
        (&[Action::Cancel], "Cancel", PromptWhen::Always),
    ];
    for (acts, label, when) in items {
        let p = spawn_prompt(&mut commands, bar, acts, label);
        commands.entity(p).insert(when);
    }
}

/// The bar shows while the local player aims with a pad or keys (not on touch, not under a menu).
fn show_match_bar(
    g: Res<Glyphs>,
    set: Res<ActiveActionSet>,
    s: Option<Res<Session>>,
    ctx: Option<Res<crate::platform::PlayContext>>,
    mut bar: Query<&mut Visibility, With<MatchPromptBar>>,
    mut items: Query<(&PromptWhen, &mut Node)>,
) {
    let Ok(mut vis) = bar.single_mut() else { return };
    let Some(s) = s else { return };
    let me = ctx.map(|c| c.local_seat).unwrap_or(crate::session::HUMAN);
    // Not while the match is held (photo mode, the table still loading).
    let show = g.style.is_some() && set.current() == ActionSetKind::Match && s.m.phase == Phase::Aim && s.m.current == me && !s.paused;
    let want = if show { Visibility::Inherited } else { Visibility::Hidden };
    if *vis != want {
        *vis = want;
    }
    for (w, mut n) in &mut items {
        let on = *w == PromptWhen::Always || s.can_place();
        let d = if on { Display::Flex } else { Display::None };
        if n.display != d {
            n.display = d;
        }
    }
}

pub struct GlyphPlugin;

impl Plugin for GlyphPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Glyphs>()
            .add_systems(Startup, (setup_glyphs, spawn_match_bar))
            .add_systems(Update, (track_style, build_prompts, show_match_bar).chain());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_has_a_pad_glyph_and_styles_differ() {
        for a in Action::ALL {
            for s in [GlyphStyle::Xbox, GlyphStyle::PlayStation, GlyphStyle::Deck] {
                assert!(origin(a, s).is_some(), "{a:?} {s:?}");
            }
        }
        assert_eq!(glyph_text(Origin::South, GlyphStyle::Xbox), "A");
        assert_eq!(glyph_text(Origin::South, GlyphStyle::PlayStation), "");
        assert_eq!(glyph_text(Origin::TriggerR, GlyphStyle::Deck), "R2");
        let img = draw(Origin::Key("Space"), GlyphStyle::Keyboard);
        assert!(img.width() > 64);
    }
}
