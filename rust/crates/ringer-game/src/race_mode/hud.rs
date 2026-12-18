//! The race HUD (RaceClient.luau's): the timer and section, medal targets, stars, speed, a
//! progress rail with you and the ghosts, the countdown and split banners, ghost name tags,
//! touch controls, the respawn button, and the results card (medal, time, best, coins, stars,
//! "Race again"). Art drawn by script (art.rs's canvas and the game's panels); the game's fonts.

use crate::skin::{Role, Skin, SkinImage, Surface};
use bevy::{
    prelude::*,
    sprite::{BorderRect, SliceScaleMode, TextureSlicer},
    text::{FontSize, FontSource, FontWeight},
    ui::{
        UiTargetCamera, VisualBox,
        widget::{NodeImageMode, TextShadow},
    },
};
use ringer_core::race::{Course, Event, MEDALS, PathId, track};

use super::controls::{RaceButton, STICK_THROW, TouchUi};
use super::core::{RacePhase, RaceRun, RaceSet};
use super::view::{GhostView, RaceCam, RaceEntity, RaceScene};
use crate::art::{self, Canvas, INK, Rgba, circle, rbox, ring, segment};
use crate::controls::{Action, ButtonPrompt, Focusable};
use crate::marble::Look;

pub struct RaceHudPlugin;

impl Plugin for RaceHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (build_hud, update_hud, ghost_tags).chain().in_set(RaceSet::View).after(super::view::RaceViewSet));
    }
}

/// "m:ss.cc".
pub fn fmt(t: f64) -> String {
    let t = t.max(0.0);
    let m = (t / 60.0).floor();
    let s = t - m * 60.0;
    format!("{}:{:05.2}", m as u32, s)
}

/// A split: "-0.52" (ahead) or "+1.20".
pub fn fmt_split(d: f64) -> String {
    if d.abs() < 0.005 {
        return "\u{b1}0.00".into();
    }
    format!("{}{:.2}", if d < 0.0 { "-" } else { "+" }, d.abs())
}

// ---- art ------------------------------------------------------------------------------------

const MEDAL_COLS: [u32; 3] = [0xffc83c, 0xc9ced6, 0xd88a48];

fn star_sdf(p: Vec2, c: Vec2, r: f32) -> f32 {
    // Distance to a five-pointed star polygon (inner radius 0.45 r).
    let pts: Vec<Vec2> = (0..10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 / 10.0 * std::f32::consts::TAU;
            let rr = if i % 2 == 0 { r } else { r * 0.45 };
            c + Vec2::new(a.cos(), a.sin()) * rr
        })
        .collect();
    let mut d = f32::MAX;
    let mut inside = false;
    for i in 0..10 {
        let (a, b) = (pts[i], pts[(i + 1) % 10]);
        d = d.min(segment(p, a, b, 0.0));
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
    }
    if inside { -d } else { d }
}

fn icon_star() -> Image {
    let mut c = Canvas::new(128, 128);
    let gold = Rgba::hex(0xffd23f);
    c.inked(|p| star_sdf(p, Vec2::new(62.0, 66.0), 54.0), 6.0, Vec2::new(4.0, 5.0), move |p| gold.mix(Rgba::hex(0xff9f1c), ((p.y - 20.0) / 100.0).clamp(0.0, 1.0)));
    c.fill(|p| segment(p, Vec2::new(46.0, 50.0), Vec2::new(56.0, 40.0), 4.0), |_| Rgba::hex(0xffffff).a(0.8));
    c.image()
}

fn icon_medal(col: u32) -> Image {
    let mut c = Canvas::new(128, 128);
    let base = Rgba::hex(col);
    let ribbon = Rgba::hex(0x3d7bff);
    c.inked(|p| segment(p, Vec2::new(40.0, 6.0), Vec2::new(58.0, 56.0), 9.0), 5.0, Vec2::ZERO, move |_| ribbon);
    c.inked(|p| segment(p, Vec2::new(86.0, 6.0), Vec2::new(68.0, 56.0), 9.0), 5.0, Vec2::ZERO, move |_| Rgba::hex(0xff4d6d));
    let ctr = Vec2::new(62.0, 80.0);
    let dark = base.mix(Rgba::hex(INK), 0.25);
    c.inked(move |p| circle(p, ctr, 38.0), 6.0, Vec2::new(4.0, 5.0), move |p| base.mix(dark, ((p - ctr + Vec2::new(12.0, 14.0)).length() / 60.0).clamp(0.0, 1.0)));
    let lite = base.mix(Rgba::hex(0xffffff), 0.45);
    c.fill(move |p| ring(p, ctr, 27.0, 3.0), move |_| lite);
    c.fill(move |p| star_sdf(p, ctr, 17.0), move |_| lite);
    c.image()
}

fn icon_coin() -> Image {
    let mut c = Canvas::new(128, 128);
    let gold = Rgba::hex(0xffc83c);
    let ctr = Vec2::new(62.0, 62.0);
    c.inked(move |p| circle(p, ctr, 48.0), 6.0, Vec2::new(4.0, 5.0), move |p| gold.mix(Rgba::hex(0xe8961c), ((p.y - 14.0) / 96.0).clamp(0.0, 1.0)));
    c.fill(move |p| ring(p, ctr, 36.0, 3.5), |_| Rgba::hex(0xfff0b0));
    c.fill(move |p| rbox(p, ctr, Vec2::new(7.0, 22.0), 4.0), |_| Rgba::hex(0xfff0b0));
    c.image()
}

fn icon_jump() -> Image {
    let mut c = Canvas::new(160, 160);
    let ctr = Vec2::new(78.0, 78.0);
    let fill = Rgba::hex(0x3ddc84);
    c.inked(move |p| circle(p, ctr, 66.0), 6.0, Vec2::new(4.0, 5.0), move |p| fill.mix(Rgba::hex(0x22a35e), ((p.y - 14.0) / 130.0).clamp(0.0, 1.0)));
    let white = Rgba::hex(0xffffff);
    c.fill(move |p| segment(p, ctr + Vec2::new(0.0, 30.0), ctr + Vec2::new(0.0, -26.0), 8.0), move |_| white);
    c.fill(move |p| segment(p, ctr + Vec2::new(-24.0, -2.0), ctr + Vec2::new(0.0, -28.0), 8.0).min(segment(p, ctr + Vec2::new(24.0, -2.0), ctr + Vec2::new(0.0, -28.0), 8.0)), move |_| white);
    c.image()
}

fn stick_ring() -> Image {
    let mut c = Canvas::new(160, 160);
    let ctr = Vec2::splat(80.0);
    c.fill(move |p| circle(p, ctr, 72.0), |_| Rgba::hex(0xffffff).a(0.18));
    c.fill(move |p| ring(p, ctr, 70.0, 4.0), |_| Rgba::hex(INK).a(0.7));
    c.image()
}

fn stick_knob() -> Image {
    let mut c = Canvas::new(96, 96);
    let ctr = Vec2::splat(46.0);
    let fill = Rgba::hex(0xfff4df);
    c.inked(move |p| circle(p, ctr, 34.0), 5.0, Vec2::new(3.0, 4.0), move |_| fill);
    c.image()
}

fn dot(col: u32) -> Image {
    let mut c = Canvas::new(48, 48);
    let ctr = Vec2::splat(23.0);
    let f = Rgba::hex(col);
    c.inked(move |p| circle(p, ctr, 15.0), 4.0, Vec2::new(2.0, 2.0), move |_| f);
    c.image()
}

// ---- layout ---------------------------------------------------------------------------------

fn sliced(image: Handle<Image>, slice: f32) -> ImageNode {
    ImageNode {
        image,
        image_mode: NodeImageMode::Sliced(TextureSlicer { border: BorderRect::all(slice), center_scale_mode: SliceScaleMode::Stretch, sides_scale_mode: SliceScaleMode::Stretch, max_corner_scale: 1.0 }),
        visual_box: VisualBox::BorderBox,
        ..default()
    }
}

fn ink() -> Color {
    Color::srgb_u8((INK >> 16) as u8, (INK >> 8) as u8, INK as u8)
}

fn cream() -> Color {
    Color::srgb_u8(0xff, 0xf4, 0xdf)
}

fn text(font: &Handle<Font>, size: f32, weight: u16, color: Color, s: &str) -> impl Bundle {
    (Text::new(s), TextFont { font: FontSource::Handle(font.clone()), font_size: FontSize::Px(size), weight: FontWeight(weight), ..default() }, TextColor(color))
}

fn shadow() -> TextShadow {
    TextShadow { offset: Vec2::new(2.0, 3.0), color: ink() }
}

/// A button's glyph slot: the device's glyph for `action` (pad button, keycap; nothing on
/// touch), built by `controls::glyphs` and rebuilt when the device changes. The button's own
/// text stays beside it, so touch still reads the label.
fn glyph(action: Action, size: f32) -> impl Bundle {
    (Node { align_items: AlignItems::Center, ..default() }, ButtonPrompt { actions: vec![action], label: String::new(), size })
}

/// A focusable button on one of the race's cards (scope 1: modal, the controls go to the Menu
/// set while it shows).
fn card_focus(order: i32) -> Focusable {
    Focusable { scope: 1, order, ..default() }
}

#[derive(Component)]
struct HudRoot;
#[derive(Component)]
struct TimerText;
#[derive(Component)]
struct SectionText;
#[derive(Component)]
struct SpeedText;
#[derive(Component)]
struct StarText;
#[derive(Component)]
struct BannerBox;
#[derive(Component)]
struct BannerText;
#[derive(Component)]
struct SubText;
#[derive(Component)]
enum RailDot {
    Me,
    Ghost(usize),
}
#[derive(Component)]
struct Results;
#[derive(Component)]
enum ResultField {
    Title,
    Time,
    Best,
    Coins,
    Stars,
}
#[derive(Component)]
struct ResultIcon;
#[derive(Component)]
struct TouchOnly;
#[derive(Component)]
struct StickRing;
#[derive(Component)]
struct StickKnob;
#[derive(Component)]
pub struct GhostTag(pub usize);

const MAX_GHOST_TAGS: usize = 4;

/// All of the race HUD's and results card's art, in one place: insert your own before a race
/// starts (the skin) and the HUD is built from it; otherwise the drawn defaults
/// ([`RaceHudArt::drawn`]) are used. Panels and buttons are 9-sliced with `slice` px borders.
#[derive(Resource, Clone, Debug)]
pub struct RaceHudArt {
    /// Timer box, medal/star box, results card.
    pub panel: Handle<Image>,
    pub button_respawn: Handle<Image>,
    pub button_leave: Handle<Image>,
    pub button_again: Handle<Image>,
    pub slice: f32,
    pub star: Handle<Image>,
    pub coin: Handle<Image>,
    /// Gold, silver, bronze.
    pub medals: [Handle<Image>; 3],
    /// The results icon with no medal.
    pub finished: Handle<Image>,
    pub jump: Handle<Image>,
    pub stick_ring: Handle<Image>,
    pub stick_knob: Handle<Image>,
}

impl RaceHudArt {
    /// The script-drawn defaults (art.rs panels, this file's icons).
    pub fn drawn(images: &mut Assets<Image>) -> Self {
        RaceHudArt {
            panel: images.add(art::panel(0xfff4df)),
            button_respawn: images.add(art::panel(0x3d7bff)),
            button_leave: images.add(art::panel(0xff7a2a)),
            button_again: images.add(art::panel(0x3ddc84)),
            slice: art::SLICE,
            star: images.add(icon_star()),
            coin: images.add(icon_coin()),
            medals: [images.add(icon_medal(MEDAL_COLS[0])), images.add(icon_medal(MEDAL_COLS[1])), images.add(icon_medal(MEDAL_COLS[2]))],
            finished: images.add(art::icon_trophy()),
            jump: images.add(icon_jump()),
            stick_ring: images.add(stick_ring()),
            stick_knob: images.add(stick_knob()),
        }
    }
}

/// Toasts from this run's events (shortcut, all stars, respawn).
#[derive(Resource, Default)]
struct Toast {
    text: String,
    color: Color,
    until: f64,
    generation: u32,
}

const RAIL_H: f32 = 300.0;

#[allow(clippy::too_many_arguments)]
fn build_hud(
    mut commands: Commands,
    run: Option<Res<RaceRun>>,
    scene: Option<Res<RaceScene>>,
    existing: Query<(), With<HudRoot>>,
    mut images: ResMut<Assets<Image>>,
    mut fonts: ResMut<Assets<Font>>,
    art: Option<Res<RaceHudArt>>,
    skin: Option<Res<Skin>>,
) {
    let (Some(_), Some(scene)) = (run, scene) else { return };
    if !existing.is_empty() {
        return;
    }
    let f = crate::hud::font(&mut fonts);
    let art = match &art {
        Some(a) => (**a).clone(),
        None => {
            let a = RaceHudArt::drawn(&mut images);
            commands.insert_resource(a.clone());
            a
        }
    };
    let sl = art.slice;
    // With the skin: LCD strips for the timer and medal boxes, gel buttons, the chrome frame
    // for the results card, light text on them.
    let skin = skin.map(|k| k.clone());
    let look = |house: Handle<Image>, sf: Surface| -> (ImageNode, SkinImage) {
        match &skin {
            Some(k) => k.surface(0, sf),
            None => (sliced(house, sl), SkinImage::new("")),
        }
    };
    let pad = |house: UiRect, sf: Surface| if skin.is_some() { sf.padding() } else { house };
    let on = match &skin {
        Some(k) => k.colour(0, Role::Text),
        None => ink(),
    };
    let (panel, blue, orange, green) = (art.panel.clone(), art.button_respawn.clone(), art.button_leave.clone(), art.button_again.clone());
    let (star, coin, medals, finished) = (art.star.clone(), art.coin.clone(), art.medals.clone(), art.finished.clone());

    let root = commands
        .spawn((Node { width: Val::Percent(100.0), height: Val::Percent(100.0), position_type: PositionType::Absolute, ..default() }, UiTargetCamera(scene.cam), HudRoot, RaceEntity))
        .id();
    let abs = |top: Option<f32>, right: Option<f32>, bottom: Option<f32>, left: Option<f32>| Node {
        position_type: PositionType::Absolute,
        top: top.map(Val::Px).unwrap_or(Val::Auto),
        right: right.map(Val::Px).unwrap_or(Val::Auto),
        bottom: bottom.map(Val::Px).unwrap_or(Val::Auto),
        left: left.map(Val::Px).unwrap_or(Val::Auto),
        ..default()
    };

    // ---- timer and section, top centre --------------------------------------------------
    let top = commands
        .spawn(Node { position_type: PositionType::Absolute, top: Val::Px(14.0), width: Val::Percent(100.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, ..default() })
        .id();
    let timer_box = commands.spawn((Node { padding: pad(UiRect::new(Val::Px(30.0), Val::Px(30.0), Val::Px(6.0), Val::Px(10.0)), Surface::Strip), min_width: Val::Px(220.0), justify_content: JustifyContent::Center, ..default() }, look(panel.clone(), Surface::Strip))).id();
    let timer = commands.spawn((text(&f.title, 50.0, 800, on, "0:00.00"), TimerText)).id();
    commands.entity(timer_box).add_child(timer);
    let section = commands.spawn((text(&f.title, 24.0, 800, Color::srgb_u8(0xc8, 0xf0, 0xff), ""), shadow(), SectionText)).id();
    commands.entity(top).add_children(&[timer_box, section]);
    commands.entity(root).add_child(top);

    // ---- medal targets and stars, top right ---------------------------------------------
    let targets = commands
        .spawn((Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(4.0), padding: pad(UiRect::new(Val::Px(18.0), Val::Px(22.0), Val::Px(12.0), Val::Px(16.0)), Surface::Strip), ..abs(Some(16.0), Some(16.0), None, None) }, look(panel.clone(), Surface::Strip)))
        .id();
    for (i, m) in MEDALS.iter().enumerate() {
        let row = commands.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(8.0), ..default() }).id();
        let ic = commands.spawn((Node { width: Val::Px(30.0), height: Val::Px(30.0), ..default() }, ImageNode::new(medals[i].clone()))).id();
        let t = commands.spawn(text(&f.title, 22.0, 700, on, &fmt(m.time))).id();
        commands.entity(row).add_children(&[ic, t]);
        commands.entity(targets).add_child(row);
    }
    let srow = commands.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(8.0), margin: UiRect::top(Val::Px(4.0)), ..default() }).id();
    let sic = commands.spawn((Node { width: Val::Px(30.0), height: Val::Px(30.0), ..default() }, ImageNode::new(star.clone()))).id();
    let st = commands.spawn((text(&f.title, 22.0, 800, on, &format!("0/{}", Course::get().stars.len())), StarText)).id();
    commands.entity(srow).add_children(&[sic, st]);
    commands.entity(targets).add_child(srow);
    commands.entity(root).add_child(targets);

    // ---- progress rail, left ------------------------------------------------------------
    let rail = commands
        .spawn((
            Node { width: Val::Px(14.0), height: Val::Px(RAIL_H), border_radius: BorderRadius::all(Val::Px(7.0)), border: UiRect::all(Val::Px(3.0)), ..abs(Some(150.0), None, None, Some(30.0)) },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.55)),
            BorderColor::all(ink()),
        ))
        .id();
    // Ghost slots, tinted per run to the ghost's marble (Race again changes the ghosts).
    let white = images.add(dot(0xffffff));
    for i in 0..MAX_GHOST_TAGS {
        let d = commands.spawn((Node { width: Val::Px(18.0), height: Val::Px(18.0), display: Display::None, ..abs(Some(0.0), None, None, Some(-5.0)) }, ImageNode::new(white.clone()), RailDot::Ghost(i))).id();
        commands.entity(rail).add_child(d);
    }
    let me = images.add(dot(0xffd23f));
    let d = commands.spawn((Node { width: Val::Px(26.0), height: Val::Px(26.0), ..abs(Some(0.0), None, None, Some(-9.0)) }, ImageNode::new(me), RailDot::Me)).id();
    commands.entity(rail).add_child(d);
    commands.entity(root).add_child(rail);

    // ---- speed, bottom right -------------------------------------------------------------
    let speed = commands.spawn((text(&f.title, 28.0, 800, cream(), ""), shadow(), SpeedText, abs(None, Some(26.0), Some(20.0), None))).id();
    commands.entity(root).add_child(speed);

    // ---- respawn and pause, bottom left: the device's glyph, then the label ------------------
    let bl = commands.spawn(Node { column_gap: Val::Px(10.0), align_items: AlignItems::Center, ..abs(None, None, Some(18.0), Some(18.0)) }).id();
    let hud_button = |p: UiRect, sf: Surface| Node { padding: pad(p, sf), column_gap: Val::Px(8.0), align_items: AlignItems::Center, ..default() };
    let respawn = commands.spawn((hud_button(UiRect::axes(Val::Px(22.0), Val::Px(10.0)), Surface::ButtonQuiet), look(blue.clone(), Surface::ButtonQuiet), RaceButton::Respawn)).id();
    let rg = commands.spawn(glyph(Action::Respawn, 26.0)).id();
    let rl = commands.spawn((text(&f.title, 20.0, 800, cream(), "Respawn"), shadow())).id();
    commands.entity(respawn).add_children(&[rg, rl]);
    let pause_b = commands.spawn((hud_button(UiRect::axes(Val::Px(18.0), Val::Px(10.0)), Surface::ButtonDanger), look(orange.clone(), Surface::ButtonDanger), RaceButton::Pause)).id();
    let pg = commands.spawn(glyph(Action::Pause, 26.0)).id();
    let pl = commands.spawn((text(&f.title, 20.0, 800, cream(), "Pause"), shadow())).id();
    commands.entity(pause_b).add_children(&[pg, pl]);
    commands.entity(bl).add_children(&[respawn, pause_b]);
    commands.entity(root).add_child(bl);

    // ---- touch controls ------------------------------------------------------------------
    let jump = commands
        .spawn((Node { width: Val::Px(118.0), height: Val::Px(118.0), ..abs(None, Some(40.0), Some(70.0), None) }, ImageNode::new(art.jump.clone()), RaceButton::Jump, TouchOnly, Visibility::Hidden))
        .id();
    let ring_img = art.stick_ring.clone();
    let ring_n = commands.spawn((Node { width: Val::Px(160.0), height: Val::Px(160.0), ..abs(Some(0.0), None, None, Some(0.0)) }, ImageNode::new(ring_img), StickRing, Visibility::Hidden)).id();
    let knob_n = commands.spawn((Node { width: Val::Px(84.0), height: Val::Px(84.0), ..abs(Some(0.0), None, None, Some(0.0)) }, ImageNode::new(art.stick_knob.clone()), StickKnob, Visibility::Hidden)).id();
    commands.entity(root).add_children(&[jump, ring_n, knob_n]);

    // ---- ghost name tags ----------------------------------------------------------------------
    // A tag per ghost slot (best + rival, and room for more): ghost_tags names and shows them
    // per run, since Race again changes who the ghosts are.
    for i in 0..MAX_GHOST_TAGS {
        let tag = commands.spawn((text(&f.title, 20.0, 800, Color::WHITE, ""), shadow(), GhostTag(i), abs(Some(0.0), None, None, Some(0.0)), Visibility::Hidden)).id();
        commands.entity(root).add_child(tag);
    }

    // ---- banner (countdown, splits, shortcuts) -------------------------------------------
    let bw = commands.spawn(Node { position_type: PositionType::Absolute, top: Val::Percent(24.0), width: Val::Percent(100.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, ..default() }).id();
    let bb = commands.spawn((Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, ..default() }, BannerBox, Visibility::Hidden)).id();
    let bt = commands.spawn((text(&f.title, 64.0, 800, cream(), ""), TextShadow { offset: Vec2::new(3.0, 5.0), color: ink() }, TextLayout::justify(Justify::Center), BannerText)).id();
    let sub = commands.spawn((text(&f.title, 40.0, 800, cream(), ""), shadow(), SubText)).id();
    commands.entity(bb).add_children(&[bt, sub]);
    commands.entity(bw).add_child(bb);
    commands.entity(root).add_child(bw);

    // ---- results card ------------------------------------------------------------------------
    let overlay = commands
        .spawn((
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
            BackgroundColor(ink().with_alpha(0.35)),
            Visibility::Hidden,
            Results,
        ))
        .id();
    let card = commands
        .spawn((Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(4.0), padding: pad(UiRect::new(Val::Px(60.0), Val::Px(60.0), Val::Px(26.0), Val::Px(34.0)), Surface::Panel), min_width: Val::Px(460.0), ..default() }, look(panel.clone(), Surface::Panel)))
        .id();
    let icon = commands.spawn((Node { width: Val::Px(104.0), height: Val::Px(104.0), ..default() }, ImageNode::new(finished.clone()), ResultIcon)).id();
    let title = commands.spawn((text(&f.title, 52.0, 800, on, "FINISHED!"), ResultField::Title)).id();
    let time = commands.spawn((text(&f.title, 60.0, 800, Color::srgb_u8(0xff, 0x7a, 0x2a), "0:00.00"), ResultField::Time)).id();
    let best = commands.spawn((text(&f.body, 22.0, 800, on, ""), ResultField::Best)).id();
    let row = commands.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(10.0), margin: UiRect::top(Val::Px(6.0)), ..default() }).id();
    let ci = commands.spawn((Node { width: Val::Px(36.0), height: Val::Px(36.0), ..default() }, ImageNode::new(coin))).id();
    let coins = commands.spawn((text(&f.title, 30.0, 800, on, ""), ResultField::Coins)).id();
    let si = commands.spawn((Node { width: Val::Px(36.0), height: Val::Px(36.0), margin: UiRect::left(Val::Px(18.0)), ..default() }, ImageNode::new(star))).id();
    let stars = commands.spawn((text(&f.title, 30.0, 800, on, ""), ResultField::Stars)).id();
    commands.entity(row).add_children(&[ci, coins, si, stars]);
    // Pad: the focus ring starts on Race again; A presses the focused button, B leaves.
    let buttons = commands.spawn(Node { column_gap: Val::Px(16.0), margin: UiRect::top(Val::Px(16.0)), ..default() }).id();
    let card_button = |p: UiRect, sf: Surface| Node { padding: pad(p, sf), column_gap: Val::Px(10.0), align_items: AlignItems::Center, ..default() };
    let again = commands.spawn((card_button(UiRect::axes(Val::Px(36.0), Val::Px(14.0)), Surface::ButtonGo), look(green.clone(), Surface::ButtonGo), RaceButton::RaceAgain, card_focus(0))).id();
    let ag = commands.spawn(glyph(Action::Confirm, 32.0)).id();
    let al = commands.spawn((text(&f.title, 30.0, 800, cream(), "Race again"), shadow())).id();
    commands.entity(again).add_children(&[ag, al]);
    let lv = commands.spawn((card_button(UiRect::axes(Val::Px(30.0), Val::Px(14.0)), Surface::Button), look(orange.clone(), Surface::Button), RaceButton::Leave, card_focus(1))).id();
    let lg = commands.spawn(glyph(Action::Back, 32.0)).id();
    let lvl = commands.spawn((text(&f.title, 30.0, 800, cream(), "Leave"), shadow())).id();
    commands.entity(lv).add_children(&[lg, lvl]);
    commands.entity(buttons).add_children(&[again, lv]);
    commands.entity(card).add_children(&[icon, title, time, best, row, buttons]);
    commands.entity(overlay).add_child(card);
    commands.entity(root).add_child(overlay);

    // ---- pause card (pause.rs shows it): Resume (B or Start too) / Leave ----------------------
    let pause_overlay = commands
        .spawn((
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
            BackgroundColor(ink().with_alpha(0.45)),
            Visibility::Hidden,
            super::pause::PauseCard,
        ))
        .id();
    let pcard = commands
        .spawn((Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(6.0), padding: pad(UiRect::new(Val::Px(60.0), Val::Px(60.0), Val::Px(26.0), Val::Px(34.0)), Surface::Panel), min_width: Val::Px(420.0), ..default() }, look(panel.clone(), Surface::Panel)))
        .id();
    let pt = commands.spawn(text(&f.title, 52.0, 800, on, "PAUSED")).id();
    let pbuttons = commands.spawn(Node { column_gap: Val::Px(16.0), margin: UiRect::top(Val::Px(16.0)), ..default() }).id();
    let resume = commands.spawn((card_button(UiRect::axes(Val::Px(36.0), Val::Px(14.0)), Surface::ButtonGo), look(green.clone(), Surface::ButtonGo), RaceButton::Resume, card_focus(0))).id();
    let rsg = commands.spawn(glyph(Action::Back, 32.0)).id();
    let rsl = commands.spawn((text(&f.title, 30.0, 800, cream(), "Resume"), shadow())).id();
    commands.entity(resume).add_children(&[rsg, rsl]);
    let pleave = commands.spawn((card_button(UiRect::axes(Val::Px(30.0), Val::Px(14.0)), Surface::ButtonDanger), look(orange.clone(), Surface::ButtonDanger), RaceButton::Leave, card_focus(1))).id();
    let plt = commands.spawn((text(&f.title, 30.0, 800, cream(), "Leave race"), shadow())).id();
    commands.entity(pleave).add_child(plt);
    commands.entity(pbuttons).add_children(&[resume, pleave]);
    commands.entity(pcard).add_children(&[pt, pbuttons]);
    commands.entity(pause_overlay).add_child(pcard);
    commands.entity(root).add_child(pause_overlay);

    commands.insert_resource(Toast::default());
}

fn set_text(t: &mut Text, s: &str) {
    if t.0 != s {
        t.0 = s.to_string();
    }
}

fn set_vis(v: &mut Visibility, show: bool) {
    let want = if show { Visibility::Inherited } else { Visibility::Hidden };
    if *v != want {
        *v = want;
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_hud(
    run: Option<Res<RaceRun>>,
    art: Option<Res<RaceHudArt>>,
    toast: Option<ResMut<Toast>>,
    touch: Res<TouchUi>,
    mut texts: ParamSet<(
        Query<&mut Text, With<TimerText>>,
        Query<&mut Text, With<SectionText>>,
        Query<&mut Text, With<SpeedText>>,
        Query<&mut Text, With<StarText>>,
        Query<(&mut Text, &mut TextColor), With<BannerText>>,
        Query<(&mut Text, &mut TextColor), With<SubText>>,
        Query<(&ResultField, &mut Text)>,
    )>,
    mut vis: ParamSet<(
        Query<&mut Visibility, With<BannerBox>>,
        Query<&mut Visibility, With<Results>>,
        Query<&mut Visibility, With<TouchOnly>>,
        Query<(&mut Visibility, &mut Node), With<StickRing>>,
        Query<(&mut Visibility, &mut Node), With<StickKnob>>,
    )>,
    mut dots: Query<(&RailDot, &mut Node, &mut ImageNode), (Without<StickRing>, Without<StickKnob>)>,
    mut icon: Query<&mut ImageNode, (With<ResultIcon>, Without<RailDot>)>,
) {
    let (Some(run), Some(art), Some(mut toast)) = (run, art, toast) else { return };
    let course = Course::get();
    if toast.generation != run.generation {
        *toast = Toast { generation: run.generation, ..default() };
    }
    let now = run.clock;
    for mut t in &mut texts.p0() {
        set_text(&mut t, &fmt(run.race_time()));
    }
    let f = course.path(run.st.path).frame(run.st.s);
    for mut t in &mut texts.p1() {
        set_text(&mut t, &f.section.to_uppercase());
    }
    for mut t in &mut texts.p2() {
        set_text(&mut t, &format!("{} studs/s", run.st.speed().floor() as i64));
    }
    for mut t in &mut texts.p3() {
        set_text(&mut t, &format!("{}/{}", run.st.star_count, course.stars.len()));
    }
    // Toasts from this frame's events.
    for e in &run.events {
        match e {
            Event::Path(p) if *p != PathId::Main => {
                toast.text = "SHORTCUT!".into();
                toast.color = Color::srgb_u8(0xff, 0xdc, 0x3c);
                toast.until = now + 1.6;
            }
            Event::Star(_) if run.st.star_count as usize == course.stars.len() => {
                toast.text = "ALL STARS!".into();
                toast.color = Color::srgb_u8(0xff, 0xdc, 0x3c);
                toast.until = now + 2.0;
            }
            Event::Respawn => {
                toast.text = "BACK TO THE CHECKPOINT".into();
                toast.color = Color::srgb_u8(0x8a, 0xd0, 0xff);
                toast.until = now + 1.2;
            }
            _ => {}
        }
    }
    // The banner: countdown, GO, the latest split, a toast.
    let go_until = run.setup.countdown + 0.8;
    let (big, big_col, sub, sub_col): (String, Color, String, Color) = if run.phase == RacePhase::Countdown {
        (format!("{}", run.countdown_left.ceil().max(1.0) as u32), Color::srgb_u8(0xff, 0xe6, 0x78), String::new(), cream())
    } else if run.setup.countdown > 0.0 && now < go_until && run.phase == RacePhase::Racing {
        ("GO!".into(), Color::srgb_u8(0x78, 0xff, 0x8c), String::new(), cream())
    } else if let Some(sp) = run.last_split.as_ref().filter(|s| now - s.when < 2.4) {
        let (s, c) = match sp.delta {
            Some(d) => (format!("{}  {}", fmt(sp.at), fmt_split(d)), if d.abs() < 0.005 { cream() } else if d < 0.0 { Color::srgb_u8(0x78, 0xff, 0x8c) } else { Color::srgb_u8(0xff, 0x78, 0x78) }),
            None => (fmt(sp.at), Color::srgb_u8(0x96, 0xdc, 0xff)),
        };
        (sp.label.clone(), if sp.label == "FINISH" { Color::srgb_u8(0xff, 0x78, 0xb4) } else { cream() }, s, c)
    } else if now < toast.until {
        (toast.text.clone(), toast.color, String::new(), cream())
    } else {
        (String::new(), cream(), String::new(), cream())
    };
    let show_banner = !big.is_empty() && !(run.phase == RacePhase::Finished && results_up(&run));
    for (mut t, mut c) in &mut texts.p4() {
        set_text(&mut t, &big);
        if c.0 != big_col {
            c.0 = big_col;
        }
    }
    for (mut t, mut c) in &mut texts.p5() {
        set_text(&mut t, &sub);
        if c.0 != sub_col {
            c.0 = sub_col;
        }
    }
    for mut v in &mut vis.p0() {
        set_vis(&mut v, show_banner);
    }
    // The rail.
    for (d, mut n, mut img) in &mut dots {
        let (p, size) = match d {
            RailDot::Me => (run.st.progress(), 26.0),
            RailDot::Ghost(i) => {
                let g = run.ghosts.get(*i);
                let display = if g.is_some() { Display::Flex } else { Display::None };
                if n.display != display {
                    n.display = display;
                }
                if let Some(g) = g {
                    let col = Rgba::hex(Look::for_id(&g.marble).ui);
                    let want = Color::srgb(col.0[0], col.0[1], col.0[2]);
                    if img.color != want {
                        img.color = want;
                    }
                }
                (g.map(|g| g.p.st.progress()).unwrap_or(0.0), 18.0)
            }
        };
        let top = Val::Px(p as f32 * (RAIL_H - 6.0) - size / 2.0);
        if n.top != top {
            n.top = top;
        }
    }
    // Touch controls.
    for mut v in &mut vis.p2() {
        set_vis(&mut v, touch.shown && run.phase != RacePhase::Finished);
    }
    let short = 720.0f32;
    let _ = short;
    let stick = touch.stick;
    for (mut v, mut n) in &mut vis.p3() {
        set_vis(&mut v, stick.is_some());
        if let Some((_, o, _)) = stick {
            n.left = Val::Px(o.x - 80.0);
            n.top = Val::Px(o.y - 80.0);
        }
    }
    for (mut v, mut n) in &mut vis.p4() {
        set_vis(&mut v, stick.is_some());
        if let Some((_, o, p)) = stick {
            let d = (p - o).clamp_length_max(70.0 * STICK_THROW / 0.11);
            n.left = Val::Px(o.x + d.x - 42.0);
            n.top = Val::Px(o.y + d.y - 42.0);
        }
    }
    // Results.
    let up = results_up(&run);
    for mut v in &mut vis.p1() {
        set_vis(&mut v, up);
    }
    if let (true, Some(r)) = (up, &run.result) {
        let mi = MEDALS.iter().position(|m| Some(m.name) == r.medal);
        for (field, mut t) in &mut texts.p6() {
            let s = match field {
                ResultField::Title => r.medal.map(|m| m.to_uppercase()).unwrap_or_else(|| "FINISHED!".into()),
                ResultField::Time => fmt(r.time),
                ResultField::Best => {
                    let mut s = if r.new_best {
                        match r.prev_best {
                            Some(b) => format!("NEW PERSONAL BEST!  {}", fmt_split(r.time - b)),
                            None => "NEW PERSONAL BEST!".into(),
                        }
                    } else {
                        format!("Best {}", fmt(r.prev_best.unwrap_or(r.time)))
                    };
                    if let (false, Some(d)) = (r.new_best, r.finish_split) {
                        s = format!("{s}   ({} vs best)", fmt_split(d));
                    }
                    s
                }
                ResultField::Coins => {
                    if r.reduced {
                        format!("+{} coins (1/4 after 5 a day)", r.coins)
                    } else {
                        format!("+{} coins", r.coins)
                    }
                }
                ResultField::Stars => format!("{}/{}", r.stars, r.star_total),
            };
            set_text(&mut t, &s);
        }
        for mut i in &mut icon {
            let want = mi.map(|k| art.medals[k].clone()).unwrap_or_else(|| art.finished.clone());
            if i.image != want {
                i.image = want;
            }
        }
    }
    let _ = track::VERSION;
}

/// The results card is up a moment after the finish.
fn results_up(run: &RaceRun) -> bool {
    run.phase == RacePhase::Finished && run.result.is_some() && run.last_split.as_ref().is_some_and(|s| run.clock - s.when > 1.4)
}

/// Name tags over the ghosts.
#[allow(clippy::type_complexity)]
fn ghost_tags(
    run: Option<Res<RaceRun>>,
    cams: Query<(&Camera, &GlobalTransform), With<RaceCam>>,
    ghosts: Query<(&GhostView, &Transform, &Visibility), Without<GhostTag>>,
    mut tags: Query<(&GhostTag, &mut Node, &mut Visibility, &mut Text, &mut TextColor)>,
) {
    let Some(run) = run else { return };
    let Ok((cam, gt)) = cams.single() else { return };
    let cam_pos = gt.translation();
    for (tag, mut n, mut v, mut text, mut color) in &mut tags {
        // The tags outlive a run (Race again swaps the rival for your best): follow the ghost's name.
        if let Some(g) = run.ghosts.get(tag.0) {
            if text.0 != g.name {
                text.0 = g.name.clone();
                color.0 = if g.best { Color::WHITE } else { Color::srgb_u8(0xff, 0x8a, 0x8a) };
            }
        }
        // No tag for a ghost that is hidden (finished, or faded out in front of the camera).
        let Some((_, tf, _)) = ghosts.iter().find(|(g, _, gv)| g.0 == tag.0 && **gv != Visibility::Hidden) else {
            set_vis(&mut v, false);
            continue;
        };
        let finished = run.ghosts.get(tag.0).is_none_or(|g| g.p.st.finished);
        let p = tf.translation + Vec3::Y * 4.5;
        let near = p.distance(cam_pos) < 420.0;
        match cam.world_to_viewport(gt, p) {
            Ok(px) if near && !finished => {
                set_vis(&mut v, true);
                n.left = Val::Px(px.x - 40.0);
                n.top = Val::Px(px.y - 22.0);
            }
            _ => set_vis(&mut v, false),
        }
    }
}
