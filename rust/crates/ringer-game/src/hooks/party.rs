//! The little parties (Roblox `Rewards.luau`): a level up gets a big "LEVEL 12!" banner and
//! confetti, a win gets confetti, earned coins fly into the counter. Screen-space and cosmetic;
//! nothing here takes input or pauses anything.

use bevy::{
    prelude::*,
    ui::{ComputedNode, UiGlobalTransform, UiTransform},
};

use super::news::Celebrate;
use super::{abs, text};
use crate::ui::{UiTheme, rgb};

/// The coin counter coins fly into (any screen may mark one).
#[derive(Component)]
pub struct CoinTarget;

#[derive(Resource)]
struct PartyArt {
    coin: Handle<Image>,
}

#[derive(Component)]
struct Confetto {
    born: f32,
    x0: f32,
    drift: f32,
    fall: f32,
    spin: f32,
    delay: f32,
}

#[derive(Component)]
struct Banner {
    born: f32,
}

#[derive(Component)]
struct FlyCoin {
    born: f32,
    from: Vec2,
    mid: Vec2,
    to: Vec2,
}

pub struct PartyPlugin;

impl Plugin for PartyPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, make_art).add_systems(Update, (start, confetti, banner, coins).chain().after(super::HooksSet));
    }
}

fn make_art(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(PartyArt { coin: images.add(crate::art::icon_marble(0xffc83c)) });
}

/// A small deterministic hash in 0..1 (no RNG resource needed for paper).
fn h(i: u32, k: u32) -> f32 {
    let v = ((i as f32 * 12.9898 + k as f32 * 78.233).sin() * 43_758.547).fract();
    v.abs()
}

const PAPER: [u32; 7] = [0xff5a2a, 0xffd23f, 0x14c06c, 0x1a7cff, 0x8b5cff, 0x00d8ff, 0xffffff];

/// Spawn `n` paper bits over the whole screen.
pub fn spawn_confetti(commands: &mut Commands, n: u32, now: f32, colors: &[u32]) {
    for i in 0..n {
        let col = colors[(h(i, 1) * colors.len() as f32) as usize % colors.len()];
        let (w, hh) = (8.0 + h(i, 2) * 6.0, 12.0 + h(i, 3) * 10.0);
        commands.spawn((
            Node { width: Val::Px(w), height: Val::Px(hh), ..abs(None, None, None, None) },
            BackgroundColor(rgb(col)),
            UiTransform::from_rotation(Rot2::degrees(h(i, 4) * 360.0)),
            GlobalZIndex(44),
            Confetto { born: now, x0: h(i, 5), drift: h(i, 6) * 0.3 - 0.15, fall: 1.8 + h(i, 7) * 1.4, spin: h(i, 8) * 1440.0 - 720.0, delay: h(i, 9) * 0.5 },
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn start(
    mut commands: Commands,
    mut msgs: MessageReader<Celebrate>,
    theme: Option<Res<UiTheme>>,
    art: Option<Res<PartyArt>>,
    time: Res<Time<Real>>,
    windows: Query<&Window>,
    cfg: Option<Res<crate::Config>>,
    targets: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<CoinTarget>>,
) {
    let (Some(theme), Some(art)) = (theme, art) else {
        msgs.clear();
        return;
    };
    let now = time.elapsed_secs();
    let size = windows.iter().next().map(|w| Vec2::new(w.width(), w.height())).or_else(|| cfg.map(|c| Vec2::new(c.width as f32, c.height as f32))).unwrap_or(Vec2::new(1280.0, 800.0));
    for m in msgs.read() {
        match m {
            Celebrate::LevelUp(lv) => {
                let root = commands
                    .spawn((
                        Node { width: Val::Percent(100.0), top: Val::Percent(22.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, ..abs(Some(0.0), None, None, None) },
                        UiTransform::from_scale(Vec2::splat(0.1)),
                        GlobalZIndex(45),
                        Banner { born: now },
                    ))
                    .id();
                let sub = commands.spawn(super::title_text(&theme, "LEVEL UP", 36.0)).id();
                let big = commands.spawn((text(&theme, format!("LEVEL {lv}!"), 96.0, true, rgb(0xffd23f)), bevy::ui::widget::TextShadow { offset: Vec2::new(5.0, 8.0), color: crate::ui::ink() })).id();
                let title = commands.spawn(super::title_text(&theme, ringer_core::progression::title_for(*lv), 30.0)).id();
                commands.entity(root).add_children(&[sub, big, title]);
                spawn_confetti(&mut commands, 70, now, &PAPER);
            }
            Celebrate::Win => spawn_confetti(&mut commands, 90, now, &PAPER),
            Celebrate::Coins(n) => {
                let to = targets.iter().find(|(_, _, v)| v.get()).map(|(c, g, _)| g.translation * c.inverse_scale_factor()).unwrap_or(Vec2::new(size.x - 90.0, 44.0));
                let from = size * Vec2::new(0.5, 0.55);
                let count = (*n / 10).clamp(4, 16) as u32;
                for i in 0..count {
                    let jitter = Vec2::new(h(i, 11) * 120.0 - 60.0, h(i, 12) * 60.0 - 30.0);
                    let mid = Vec2::new((from.x + to.x) * 0.5 + h(i, 13) * 240.0 - 120.0, from.y.min(to.y) - 40.0 - h(i, 14) * 100.0);
                    commands.spawn((
                        Node { width: Val::Px(40.0), height: Val::Px(40.0), ..abs(Some(from.x), Some(from.y), None, None) },
                        ImageNode::new(art.coin.clone()),
                        Visibility::Hidden,
                        GlobalZIndex(46),
                        FlyCoin { born: now + i as f32 * 0.05, from: from + jitter, mid, to },
                    ));
                }
            }
        }
    }
}

fn confetti(mut commands: Commands, time: Res<Time<Real>>, mut q: Query<(Entity, &Confetto, &mut Node, &mut UiTransform)>) {
    let now = time.elapsed_secs();
    for (e, c, mut n, mut tr) in &mut q {
        let t = (now - c.born - c.delay).max(0.0) / c.fall;
        if t >= 1.0 {
            commands.entity(e).despawn();
            continue;
        }
        let ease = t * t; // Quad in: falls faster as it goes.
        n.left = Val::Percent((c.x0 + c.drift * t) * 100.0);
        n.top = Val::Percent(-5.0 + ease * 115.0);
        tr.rotation = Rot2::degrees(c.spin * t);
    }
}

fn banner(mut commands: Commands, time: Res<Time<Real>>, mut q: Query<(Entity, &Banner, &mut UiTransform)>) {
    let now = time.elapsed_secs();
    for (e, b, mut tr) in &mut q {
        let age = now - b.born;
        let s = if age < 0.45 {
            let k = age / 0.45 - 1.0;
            1.0 + 2.70158 * k.powi(3) + 1.70158 * k.powi(2) // back out
        } else if age < 2.4 {
            1.0
        } else {
            1.0 - ((age - 2.4) / 0.3).min(1.0)
        };
        if age > 2.75 {
            commands.entity(e).despawn();
            continue;
        }
        tr.scale = Vec2::splat(s.max(0.001));
    }
}

fn coins(mut commands: Commands, time: Res<Time<Real>>, mut q: Query<(Entity, &FlyCoin, &mut Node, &mut Visibility)>) {
    let now = time.elapsed_secs();
    for (e, c, mut n, mut v) in &mut q {
        let age = now - c.born;
        if age < 0.0 {
            continue;
        }
        if age > 0.65 {
            commands.entity(e).despawn();
            continue;
        }
        *v = Visibility::Inherited;
        let p = if age < 0.3 {
            let k = age / 0.3;
            c.from.lerp(c.mid, 1.0 - (1.0 - k) * (1.0 - k))
        } else {
            let k = (age - 0.3) / 0.35;
            c.mid.lerp(c.to, k * k)
        };
        let size = if age < 0.3 { 40.0 } else { 40.0 - 22.0 * ((age - 0.3) / 0.35) };
        n.left = Val::Px(p.x - size * 0.5);
        n.top = Val::Px(p.y - size * 0.5);
        n.width = Val::Px(size);
        n.height = Val::Px(size);
    }
}
