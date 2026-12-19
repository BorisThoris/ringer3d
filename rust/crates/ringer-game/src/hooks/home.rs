//! On Home (Roblox's lobby, folded into the menu: a Steam game has no lobby to walk round):
//! - the XP strip: level badge, XP bar, title, aura rank, coins (coins fly into it);
//! - Chalky, the mascot: an original character drawn here in code (a stick of playground chalk,
//!   the thing that draws every ring), who bobs, blinks, watches the pointer or whatever has pad
//!   focus, says hello and gives tips; press it (a widget, `hooks.mascot`) for the next one;
//! - your equipped marble floating beside the title, bobbing and turning (Roblox's pet marble).
//!
//! The lobby toys (lawn coins, mushrooms, balloons) are dropped: there is no lobby to put them in,
//! and the playtime gifts and daily wheel already pay for coming back.

use bevy::{
    prelude::*,
    ui::{ComputedNode, UiGlobalTransform, UiTransform, Val2},
    window::CursorMoved,
};
use ringer_core::coach::mascot_line;

use super::party::CoinTarget;
use super::{ProfileNow, abs, text, title_text};
use crate::art::{Canvas, INK, Rgba, circle, rbox, ring, segment};
use crate::marble::{Decal, Look, MarbleKit, MarbleMaterial, spawn_marble};
use crate::platform::WallClock;
use crate::screens::{HomeEntry, Screen, ScreenAppExt};
use crate::ui::{Surface, UiEvent, UiFocus, UiTheme, UiValue, Widget, WidgetKind, ink, rgb, sliced};
use crate::view::{MainCam, SceneAssets, ViewOptions};

/// Seconds between the mascot's lines.
pub const TALK_EVERY: f32 = 8.0;

#[derive(Resource)]
pub struct MascotArt {
    pub body: Handle<Image>,
    pub hat: Handle<Image>,
}

#[derive(Component)]
pub struct Mascot {
    said: u32,
    last_talk: f32,
    hop: f32,
}

#[derive(Component)]
struct Pupil {
    eye: Entity,
}

#[derive(Component)]
struct Eye;

#[derive(Component)]
struct Bubble;

#[derive(Component)]
struct MascotBody;

/// A marble floating and turning in front of the camera (Home, Profile).
#[derive(Component)]
pub struct Pet {
    pub base: Vec3,
    pub id: String,
}

pub struct HomeHooksPlugin;

impl Plugin for HomeHooksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, make_art)
            .add_home_entry(HomeEntry::new("profile", "Profile & leaderboards", "Your level, title, aura, best marble; Steam boards", "rime", 50))
            .add_systems(OnEnter(Screen::Home), build)
            .add_systems(Update, (mascot, eyes, pet_follow).run_if(in_state(Screen::Home)))
            .add_systems(Update, (spin_pets, drop_pet_decals));
    }
}

fn make_art(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(MascotArt { body: images.add(chalky()), hat: images.add(party_hat()) });
}

/// Chalky's body: a stubby stick of yellow chalk with a dusty foot, rosy cheeks, a grin and
/// two little arms (the eyes are separate, so they can blink and look about).
pub fn chalky() -> Image {
    let (w, h) = (140u32, 200u32);
    let mut c = Canvas::new(w, h);
    let chalk = Rgba::hex(0xfff0b0);
    let shade = chalk.mix(Rgba::hex(INK), 0.14);
    let hi = chalk.mix(Rgba::hex(0xffffff), 0.6);
    let ctr = Vec2::new(70.0, 112.0);
    // Arms behind the body.
    c.inked(|p| segment(p, Vec2::new(26.0, 120.0), Vec2::new(10.0, 146.0), 6.0), 4.0, Vec2::ZERO, move |_| chalk);
    c.inked(|p| segment(p, Vec2::new(114.0, 120.0), Vec2::new(132.0, 98.0), 6.0), 4.0, Vec2::ZERO, move |_| chalk);
    c.inked(move |p| rbox(p, ctr, Vec2::new(44.0, 76.0), 26.0), 6.0, Vec2::new(5.0, 6.0), move |p| {
        let t = ((p.x - 26.0) / 88.0).clamp(0.0, 1.0);
        if t < 0.25 { hi.mix(chalk, t / 0.25) } else { chalk.mix(shade, ((t - 0.25) / 0.75).powf(1.6)) }
    });
    // The dusty, worn foot where it has been drawing rings.
    c.fill(move |p| rbox(p, Vec2::new(70.0, 176.0), Vec2::new(40.0, 10.0), 8.0), |_| Rgba::hex(0xffffff).a(0.75));
    for (x, y, r) in [(34.0, 190.0, 4.0), (52.0, 194.0, 3.0), (96.0, 192.0, 4.5), (112.0, 188.0, 3.0)] {
        c.fill(move |p| circle(p, Vec2::new(x, y), r), |_| Rgba::hex(0xffffff).a(0.8));
    }
    // Cheeks and grin.
    c.fill(|p| circle(p, Vec2::new(44.0, 126.0), 9.0).min(circle(p, Vec2::new(96.0, 126.0), 9.0)), |_| Rgba::hex(0xff7a9a).a(0.55));
    c.fill(|p| ring(p, Vec2::new(70.0, 120.0), 14.0, 3.0).max(122.0 - p.y), |_| Rgba::hex(INK));
    c.image()
}

/// The supporter's party hat (Supporter Pack perk "mascot").
pub fn party_hat() -> Image {
    let mut c = Canvas::new(80, 80);
    let a = Vec2::new(40.0, 6.0);
    let tri = move |p: Vec2| {
        let e1 = (p - a).perp_dot(Vec2::new(-26.0, 66.0).normalize()) * -1.0;
        let e2 = (p - a).perp_dot(Vec2::new(26.0, 66.0).normalize());
        let e3 = p.y - 72.0;
        e1.max(e2).max(e3)
    };
    c.inked(tri, 4.0, Vec2::new(3.0, 4.0), |p| if ((p.y / 12.0) as i32) % 2 == 0 { Rgba::hex(0x8b5cff) } else { Rgba::hex(0xffd23f) });
    c.inked(move |p| circle(p, a, 7.0), 4.0, Vec2::ZERO, |_| Rgba::hex(0xff5a2a));
    c.image()
}

fn build(
    mut commands: Commands,
    theme: Option<Res<UiTheme>>,
    art: Option<Res<MascotArt>>,
    profile: Res<ProfileNow>,
) {
    let (Some(theme), Some(art)) = (theme, art) else { return };
    let c = &profile.card;
    // ---- XP strip, top left (no widget here: pad focus starts on the cards).
    let strip = commands
        .spawn((Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(12.0), padding: UiRect::new(Val::Px(14.0), Val::Px(22.0), Val::Px(10.0), Val::Px(12.0)), ..abs(Some(18.0), Some(14.0), None, None) }, sliced(theme.panel_dark.clone()), GlobalZIndex(5), DespawnOnExit(Screen::Home)))
        .id();
    let badge = commands.spawn((Node { width: Val::Px(52.0), height: Val::Px(52.0), border_radius: BorderRadius::all(Val::Px(26.0)), border: UiRect::all(Val::Px(4.0)), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() }, BorderColor::all(ink()), BackgroundColor(rgb(if c.supporter { 0xffc83c } else { 0x8b5cff }))) ).id();
    let lv = commands.spawn(title_text(&theme, c.level.level.to_string(), 26.0)).id();
    commands.entity(badge).add_child(lv);
    let col = commands.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(4.0), ..default() }).id();
    let t1 = commands.spawn(text(&theme, c.title_line(), 22.0, true, ink())).id();
    let bar = xp_bar(&mut commands, &theme, c.xp_fraction(), &format!("{} / {} XP", c.level.into, c.level.need), 260.0);
    let t2 = commands.spawn(text(&theme, c.aura_line(), 18.0, false, rgb(if c.aura >= 2000 { 0xb07800 } else { 0x6a3fe0 }))).id();
    commands.entity(col).add_children(&[t1, bar, t2]);
    let coins = commands.spawn((Node { padding: UiRect::new(Val::Px(22.0), Val::Px(26.0), Val::Px(9.0), Val::Px(15.0)), min_height: Val::Px(48.0), align_items: AlignItems::Center, margin: UiRect::left(Val::Px(8.0)), ..default() }, theme.surface(Surface::Selected), CoinTarget)).id();
    let ct = commands.spawn(text(&theme, format!("{} coins", ringer_core::profile::short(c.coins)), 20.0, true, ink())).id();
    commands.entity(coins).add_child(ct);
    commands.entity(strip).add_children(&[badge, col, coins]);

    // ---- Chalky, bottom left: a widget (press for the next tip), drawn with nodes.
    let m = commands
        .spawn((
            Node { width: Val::Px(112.0), height: Val::Px(160.0), ..abs(Some(26.0), None, None, Some(18.0)) },
            Widget { kind: WidgetKind::Button, action: "hooks.mascot".into() },
            Outline::new(Val::Px(4.0), Val::Px(3.0), Color::NONE),
            UiTransform::IDENTITY,
            GlobalZIndex(5),
            Mascot { said: 0, last_talk: -100.0, hop: -10.0 },
            DespawnOnExit(Screen::Home),
        ))
        .id();
    let body = commands.spawn((Node { width: Val::Percent(100.0), height: Val::Percent(100.0), ..abs(Some(0.0), Some(0.0), None, None) }, ImageNode::new(art.body.clone()), MascotBody)).id();
    commands.entity(m).add_child(body);
    for x in [26.0, 62.0] {
        let eye = commands.spawn((Node { width: Val::Px(24.0), height: Val::Px(28.0), border_radius: BorderRadius::all(Val::Px(12.0)), border: UiRect::all(Val::Px(3.0)), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..abs(Some(x), Some(58.0), None, None) }, BorderColor::all(ink()), BackgroundColor(Color::WHITE), UiTransform::IDENTITY, Eye)).id();
        let pupil = commands.spawn((Node { width: Val::Px(10.0), height: Val::Px(12.0), border_radius: BorderRadius::all(Val::Px(5.0)), ..default() }, BackgroundColor(ink()), UiTransform::IDENTITY, Pupil { eye })).id();
        commands.entity(eye).add_child(pupil);
        commands.entity(m).add_child(eye);
    }
    if c.supporter {
        let hat = commands.spawn((Node { width: Val::Px(48.0), height: Val::Px(48.0), ..abs(Some(40.0), Some(-30.0), None, None) }, ImageNode::new(art.hat.clone()))).id();
        commands.entity(m).add_child(hat);
    }
    let bubble = commands
        .spawn((
            Node { max_width: Val::Px(360.0), padding: UiRect::new(Val::Px(20.0), Val::Px(22.0), Val::Px(12.0), Val::Px(14.0)), ..abs(Some(146.0), None, None, Some(120.0)) },
            sliced(theme.panel.clone()),
            UiTransform::IDENTITY,
            GlobalZIndex(5),
            Bubble,
            DespawnOnExit(Screen::Home),
        ))
        .id();
    let words = commands.spawn(text(&theme, "", 20.0, true, ink())).id();
    commands.entity(bubble).add_child(words);

    // The pet marble beside the title comes from `pet_follow`, once the camera exists.
}

/// A green XP bar with its numbers on it.
pub fn xp_bar(commands: &mut Commands, theme: &UiTheme, frac: f32, label: &str, width: f32) -> Entity {
    // Never wider than the card it sits in (a skinned card pads its content onto the face).
    // The skin's pixel groove and its green fill (the slider's pieces).
    let back = commands
        .spawn((Node { width: Val::Px(width), max_width: Val::Percent(100.0), height: Val::Px(33.0), padding: UiRect::new(Val::Px(9.0), Val::Px(9.0), Val::Px(9.0), Val::Px(12.0)), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() }, theme.surface(Surface::Well)))
        .id();
    let inner = commands.spawn(Node { width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() }).id();
    let fill = commands.spawn((Node { width: Val::Percent(frac * 100.0), height: Val::Percent(100.0), ..abs(Some(0.0), Some(0.0), None, None) }, theme.surface(Surface::Fill))).id();
    let t = commands.spawn((text(theme, label, 18.0, true, rgb(crate::ui::CREAM)), TextShadow { offset: Vec2::new(2.0, 2.0), color: ink() })).id();
    commands.entity(inner).add_children(&[fill, t]);
    commands.entity(back).add_child(inner);
    back
}

/// Spawn `id`'s marble as a child of the camera at `at` (camera space), live while `screen` is.
#[allow(clippy::too_many_arguments)]
pub fn spawn_pet(
    commands: &mut Commands,
    cam: Entity,
    id: &str,
    at: Vec3,
    radius: f32,
    assets: &SceneAssets,
    kit: &MarbleKit,
    ink: bool,
    marble_mats: &mut Assets<MarbleMaterial>,
    std_mats: &mut Assets<StandardMaterial>,
    screen: Screen,
) -> Entity {
    let look = Look::for_id(id);
    // No ink hull: a pet floats a few metres from the camera, where the table's back-face hull
    // drew as a big dark disc behind the glass.
    let _ = ink;
    let e = spawn_marble(commands, kit, marble_mats, std_mats, &look, Vec2::ZERO, radius, 3.0, &assets.lit, assets.sky.clone(), assets.ground.clone(), false);
    commands.entity(e).insert((Transform::from_translation(at), Pet { base: at, id: id.to_string() }, DespawnOnExit(screen), ChildOf(cam)));
    e
}

/// Pets bob and turn (Roblox: a little behind the shoulder, bobbing, spinning slowly).
fn spin_pets(time: Res<Time>, mut q: Query<(&Pet, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (p, mut tf) in &mut q {
        tf.translation = p.base + Vec3::Y * (t * 2.4).sin() * 0.06;
        tf.rotation = Quat::from_rotation_x(0.35) * Quat::from_rotation_y(t * 1.3);
    }
}

/// A pet floats: no contact shadow or caustic on the table under it.
fn drop_pet_decals(mut commands: Commands, pets: Query<(), With<Pet>>, decals: Query<(Entity, &Decal)>) {
    if pets.is_empty() {
        return;
    }
    for (e, d) in &decals {
        if pets.contains(d.of) {
            commands.entity(e).despawn();
        }
    }
}

/// The equipped marble changed while on Home: swap the pet.
/// Where the Home pet floats, in camera space (beside the title).
pub const HOME_PET: Vec3 = Vec3::new(-1.66, 0.75, -4.6);

/// Spawns the Home pet once the camera and scene exist (OnEnter(Home) can run before them), and
/// swaps it when the equipped marble changes.
#[allow(clippy::too_many_arguments)]
fn pet_follow(mut commands: Commands, profile: Res<ProfileNow>, cams: Query<Entity, With<MainCam>>, pets: Query<(Entity, &Pet, &ChildOf)>, assets: Option<Res<SceneAssets>>, kit: Option<Res<MarbleKit>>, opts: Option<Res<ViewOptions>>, mut mm: ResMut<Assets<MarbleMaterial>>, mut sm: ResMut<Assets<StandardMaterial>>) {
    let (Some(assets), Some(kit)) = (assets, kit) else { return };
    if pets.is_empty() {
        if let Some(cam) = cams.iter().next() {
            spawn_pet(&mut commands, cam, &profile.equipped, HOME_PET, 0.3, &assets, &kit, opts.as_ref().map(|o| o.ink).unwrap_or(true), &mut mm, &mut sm, Screen::Home);
        }
        return;
    }
    for (e, p, parent) in &pets {
        if p.id != profile.equipped {
            let (base, cam) = (p.base, parent.parent());
            commands.entity(e).despawn();
            spawn_pet(&mut commands, cam, &profile.equipped, base, 0.3, &assets, &kit, opts.as_ref().map(|o| o.ink).unwrap_or(true), &mut mm, &mut sm, Screen::Home);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn mascot(
    time: Res<Time<Real>>,
    clock: Res<WallClock>,
    mut ev: MessageReader<UiEvent>,
    mut q: Query<(&mut Mascot, &mut UiTransform), Without<Bubble>>,
    mut bubble: Query<(&Children, &mut UiTransform, &mut Visibility), With<Bubble>>,
    mut texts: Query<&mut Text>,
) {
    let t = time.elapsed_secs();
    let poked = ev.read().filter(|e| e.action == "hooks.mascot" && e.value == UiValue::Pressed).count() > 0;
    for (mut m, mut tr) in &mut q {
        if poked {
            m.hop = t;
        }
        let talk = poked || t - m.last_talk > TALK_EVERY;
        if talk {
            m.last_talk = t;
            let line = mascot_line(m.said, clock.day().rem_euclid(97) as u32);
            m.said += 1;
            for (kids, _, _) in &bubble {
                for k in kids.iter() {
                    if let Ok(mut tx) = texts.get_mut(k) {
                        tx.0 = line.to_string();
                    }
                }
            }
        }
        // Bob, and a happy hop when poked.
        let hop_t = t - m.hop;
        let hop = if (0.0..0.45).contains(&hop_t) { -(hop_t / 0.45 * std::f32::consts::PI).sin() * 26.0 } else { 0.0 };
        let bob = (t * 2.2).sin() * 3.0;
        tr.translation = Val2::px(0.0, bob + hop);
        tr.rotation = Rot2::radians((t * 1.1).sin() * 0.04);
        // The bubble pops in when a line starts and goes after a while.
        let age = t - m.last_talk;
        for (_, mut btr, mut vis) in &mut bubble {
            let s = if age < 0.25 { 0.5 + 0.5 * (age / 0.25) } else { 1.0 };
            btr.scale = Vec2::splat(s);
            let want = if age < TALK_EVERY - 1.5 { Visibility::Inherited } else { Visibility::Hidden };
            if *vis != want {
                *vis = want;
            }
        }
    }
}

/// The eyes follow the pointer, or the widget with pad focus; a blink every few seconds.
#[allow(clippy::too_many_arguments)]
fn eyes(
    time: Res<Time<Real>>,
    mut cursor: MessageReader<CursorMoved>,
    focus: Res<UiFocus>,
    nodes: Query<(&ComputedNode, &UiGlobalTransform)>,
    mut eyes: Query<(Entity, &mut UiTransform), (With<Eye>, Without<Pupil>)>,
    mut pupils: Query<(&Pupil, &mut UiTransform), Without<Eye>>,
    mut last_cursor: Local<Option<(Vec2, f32)>>,
) {
    let t = time.elapsed_secs();
    if let Some(c) = cursor.read().last() {
        *last_cursor = Some((c.position, t));
    }
    let centre = |e: Entity| nodes.get(e).ok().map(|(n, g)| g.translation * n.inverse_scale_factor());
    // The pointer if it moved lately, else the focused widget, else straight ahead.
    let target = match *last_cursor {
        Some((p, at)) if t - at < 4.0 => Some(p),
        _ => focus.focused.and_then(centre),
    };
    let blink = (t % 3.7) < 0.12;
    for (e, mut tr) in &mut eyes {
        tr.scale = Vec2::new(1.0, if blink { 0.12 } else { 1.0 });
        let _ = e;
    }
    for (p, mut tr) in &mut pupils {
        let off = match (target, centre(p.eye)) {
            (Some(tg), Some(c)) => (tg - c).clamp_length_max(1.0e9).normalize_or_zero() * (tg - c).length().min(160.0) / 160.0 * 6.0,
            _ => Vec2::new(0.0, 2.0),
        };
        tr.translation = Val2::px(off.x, off.y);
    }
}
