//! UI smash: a panel dismissed with flair shatters into shards that fly out, fall, bounce on
//! the bottom of the screen and fade. The shards are plain UI nodes (no physics world), each a
//! slab of the panel's colour with a lighter cut edge.
//!
//! Call [`smash_ui`] with the panel's entity and its rect (logical px, top-left origin), or
//! [`smash_ui_at`] to have the rect read from the panel's layout; or send [`SmashUi`]. The panel
//! is hidden (`Visibility::Hidden`) unless `hide` is false; despawning it stays its owner's job.

use bevy::{
    prelude::*,
    ui::{ComputedNode, UiGlobalTransform, UiTransform},
};

use super::{BreakLevel, Breakables};

/// Where `rect` is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// `rect` is in logical px from the top-left of the screen.
    Screen,
    /// `rect`'s size, centred at this fraction of the screen (0.5, 0.5 = the middle).
    Centre(Vec2),
}

/// Shatter a panel (or a patch of screen when `entity` is None).
#[derive(Message, Clone, Debug)]
pub struct SmashUi {
    pub entity: Option<Entity>,
    /// None: read from the entity's layout.
    pub rect: Option<Rect>,
    pub anchor: Anchor,
    /// None: the entity's background colour (else cream).
    pub color: Option<Color>,
    /// About how many shards (capped by the level).
    pub pieces: u32,
    pub seed: u32,
    /// Hide the entity as it shatters.
    pub hide: bool,
}

/// Shatter `entity`, which covers `rect` (logical px, top-left origin).
pub fn smash_ui(commands: &mut Commands, entity: Entity, rect: Rect) {
    let msg = SmashUi { entity: Some(entity), rect: Some(rect), anchor: Anchor::Screen, color: None, pieces: 18, seed: entity.index_u32(), hide: true };
    commands.queue(move |w: &mut World| {
        w.write_message(msg);
    });
}

/// Shatter `entity` where its layout puts it.
pub fn smash_ui_at(commands: &mut Commands, entity: Entity) {
    let msg = SmashUi { entity: Some(entity), rect: None, anchor: Anchor::Screen, color: None, pieces: 18, seed: entity.index_u32(), hide: true };
    commands.queue(move |w: &mut World| {
        w.write_message(msg);
    });
}

#[derive(Component)]
pub struct UiShard {
    pub pos: Vec2,
    pub vel: Vec2,
    pub size: Vec2,
    pub rot: f32,
    pub spin: f32,
    pub life: f32,
    pub max: f32,
    pub color: Color,
    pub edge: Color,
}

/// Most shards on screen at once.
pub const MAX_SHARDS: usize = 160;

pub fn add(app: &mut App) {
    app.add_systems(Update, (spawn_shards, move_shards).chain().after(super::BreakSet));
}

/// Cut a rect into about `n` slabs: split the biggest along its long side, 30..70 %.
pub fn cut_rect(r: Rect, n: usize, seed: u32) -> Vec<Rect> {
    let mut rng = ringer_core::rng::Rng::new(seed.max(1));
    let mut out = vec![r];
    while out.len() < n.max(1) {
        let (i, big) = out.iter().enumerate().max_by(|a, b| a.1.size().length_squared().total_cmp(&b.1.size().length_squared())).map(|(i, r)| (i, *r)).unwrap();
        if big.size().min_element() < 6.0 {
            break;
        }
        let t = rng.range(0.3, 0.7) as f32;
        let (a, b) = if big.width() >= big.height() {
            let x = big.min.x + big.width() * t;
            (Rect::new(big.min.x, big.min.y, x, big.max.y), Rect::new(x, big.min.y, big.max.x, big.max.y))
        } else {
            let y = big.min.y + big.height() * t;
            (Rect::new(big.min.x, big.min.y, big.max.x, y), Rect::new(big.min.x, y, big.max.x, big.max.y))
        };
        out[i] = a;
        out.push(b);
    }
    out
}

fn screen_size(windows: &Query<&Window>, cfg: &Option<Res<crate::Config>>) -> Vec2 {
    if let Some(w) = windows.iter().next() {
        return Vec2::new(w.width(), w.height());
    }
    cfg.as_ref().map(|c| Vec2::new(c.width as f32, c.height as f32)).unwrap_or(Vec2::new(1280.0, 720.0))
}

#[allow(clippy::too_many_arguments)]
fn spawn_shards(
    mut commands: Commands,
    mut ev: MessageReader<SmashUi>,
    b: Res<Breakables>,
    nodes: Query<(&ComputedNode, &UiGlobalTransform, Option<&BackgroundColor>)>,
    windows: Query<&Window>,
    cfg: Option<Res<crate::Config>>,
    shards: Query<(Entity, &UiShard)>,
) {
    let screen = screen_size(&windows, &cfg);
    let mut live: Vec<(f32, Entity)> = shards.iter().map(|(e, s)| (s.life, e)).collect();
    for m in ev.read() {
        let found = m.entity.and_then(|e| nodes.get(e).ok());
        let rect = match (m.rect, found) {
            (Some(r), _) => match m.anchor {
                Anchor::Screen => r,
                Anchor::Centre(f) => Rect::from_center_size(screen * f, r.size()),
            },
            (None, Some((node, tf, _))) => {
                let k = node.inverse_scale_factor();
                Rect::from_center_size(tf.translation * k, node.size() * k)
            }
            (None, None) => continue,
        };
        if let (Some(e), true) = (m.entity, m.hide) {
            if let Ok(mut ec) = commands.get_entity(e) {
                ec.insert(Visibility::Hidden);
            }
        }
        if b.level == BreakLevel::Off {
            continue;
        }
        let color = m.color.or_else(|| found.and_then(|f| f.2).map(|bg| bg.0)).unwrap_or(Color::srgb_u8(0xf6, 0xee, 0xd8));
        let edge = color.mix(&Color::WHITE, 0.55);
        let cap = if b.level == BreakLevel::High { 28 } else { 12 };
        let n = (m.pieces as usize).clamp(2, cap);
        // Room: the oldest shards go first.
        live.sort_by(|a, b| b.0.total_cmp(&a.0));
        while live.len() + n > MAX_SHARDS {
            let Some((_, e)) = live.pop() else { break };
            commands.entity(e).despawn();
        }
        let mut rng = ringer_core::rng::Rng::new(m.seed.wrapping_mul(2654435761).max(1));
        let hit = rect.center() + Vec2::new(rng.range(-0.2, 0.2) as f32 * rect.width(), rng.range(-0.1, 0.25) as f32 * rect.height());
        for (i, r) in cut_rect(rect, n, m.seed).into_iter().enumerate() {
            let c = r.center();
            let out = (c - hit).normalize_or(Vec2::NEG_Y);
            let speed = rng.range(240.0, 720.0) as f32;
            let vel = out * speed + Vec2::new(0.0, -rng.range(220.0, 520.0) as f32);
            let shade = 1.0 + rng.range(-0.08, 0.08) as f32;
            let col = Color::LinearRgba(color.to_linear() * shade).with_alpha(1.0);
            let shard = UiShard { pos: c, vel, size: r.size(), rot: rng.range(-0.08, 0.08) as f32, spin: rng.range(-9.0, 9.0) as f32, life: 0.0, max: rng.range(1.3, 2.0) as f32, color: col, edge };
            let e = commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(c.x - r.width() / 2.0),
                        top: Val::Px(c.y - r.height() / 2.0),
                        width: Val::Px(r.width()),
                        height: Val::Px(r.height()),
                        border: UiRect::all(Val::Px(if i % 3 == 0 { 3.0 } else { 2.0 })),
                        ..default()
                    },
                    BackgroundColor(col),
                    BorderColor::all(edge),
                    UiTransform::from_rotation(Rot2::radians(shard.rot)),
                    GlobalZIndex(90),
                    shard,
                ))
                .id();
            live.push((0.0, e));
        }
    }
}

/// Fly, fall, bounce off the bottom of the screen, fade.
fn move_shards(mut commands: Commands, time: Res<Time>, windows: Query<&Window>, cfg: Option<Res<crate::Config>>, mut q: Query<(Entity, &mut UiShard, &mut Node, &mut UiTransform, &mut BackgroundColor, &mut BorderColor)>) {
    let dt = time.delta_secs().min(1.0 / 20.0);
    let floor = screen_size(&windows, &cfg).y;
    for (e, mut s, mut node, mut tf, mut bg, mut border) in &mut q {
        s.life += dt;
        if s.life >= s.max {
            commands.entity(e).despawn();
            continue;
        }
        s.vel.y += 2300.0 * dt;
        let v = s.vel;
        s.pos += v * dt;
        let spin = s.spin;
        s.rot += spin * dt;
        let half = s.size.y.max(s.size.x) * 0.5;
        if s.pos.y + half > floor && s.vel.y > 0.0 {
            s.pos.y = floor - half;
            s.vel.y = -s.vel.y * 0.32;
            s.vel.x *= 0.7;
            s.spin *= 0.55;
        }
        node.left = Val::Px(s.pos.x - s.size.x / 2.0);
        node.top = Val::Px(s.pos.y - s.size.y / 2.0);
        tf.rotation = Rot2::radians(s.rot);
        let fade = ((s.max - s.life) / (s.max * 0.35)).clamp(0.0, 1.0);
        bg.0 = s.color.with_alpha(fade);
        *border = BorderColor::all(s.edge.with_alpha(fade));
    }
}
