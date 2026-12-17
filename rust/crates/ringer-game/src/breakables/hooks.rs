//! Every read of another module's messages lives here (so their changes break one small file):
//! the match's `Break` events, race wall hits, the bag and the wheel. All read only.

use bevy::prelude::*;
use ringer_core::{MatchEvent, Piece, forge::Tier};

use super::{BreakLevel, Breakables, ImpactEvent, SmashUi, fracture::{Part, Shape, Style}, world::Recipe};
use crate::collection::ui::{BagOpened, WheelStopped};
use crate::race_mode::RaceImpact;
use crate::session::{Session, SessionSet};

pub fn add(app: &mut App) {
    // Registered here too, so the readers are valid in apps without those screens.
    app.add_message::<RaceImpact>()
        .add_message::<BagOpened>()
        .add_message::<WheelStopped>()
        .init_resource::<Scheduled>()
        .add_systems(Update, (match_breaks, race_impacts, bag_and_wheel, fire_scheduled).after(SessionSet).before(super::BreakSet));
}

/// view.rs's skin colours (map props), so a broken prop shatters in its own colour.
fn skin_color(skin: &str) -> u32 {
    match skin {
        "book" => 0xc0392b,
        "eraser" => 0xf28fa6,
        "ruler" => 0xe8d8a8,
        "mug" => 0xf4efe6,
        "pot" => 0xc0623a,
        "paper" => 0xfbf7ee,
        "coin" => 0xe8b440,
        "coin-silver" => 0xc9ced6,
        "paperclip" => 0xb8c0cc,
        "pencil" => 0xf2c230,
        "coffee" => 0x5a3014,
        _ => 0x9a7a5a,
    }
}

/// A map prop broke in the match (view.rs hides it): shatter a cosmetic copy where it stood.
/// The match already plays its clack, so this one is silent.
fn match_breaks(s: Option<Res<Session>>, mut b: ResMut<Breakables>) {
    let Some(s) = s else { return };
    if b.level == BreakLevel::Off {
        return;
    }
    for e in &s.events {
        let MatchEvent::Break { piece, skin, pos } = e else { continue };
        let Some(p) = s.m.config.pieces.get(*piece) else { continue };
        let color = skin_color(skin);
        let (shape, yaw, h) = match p {
            Piece::Wall { len, thick, h, a, .. } => (Shape::Box(Vec3::new(*len as f32 / 2.0, *h as f32 / 2.0, *thick as f32 / 2.0)), -*a as f32, *h as f32),
            Piece::Post { r, h, .. } => (Shape::Prism { sides: 10, r: *r as f32, hh: *h as f32 / 2.0 }, 0.0, *h as f32),
            _ => (Shape::Box(Vec3::splat(0.2)), 0.0, 0.4),
        };
        let fine = if b.level == BreakLevel::High { 10 } else { 5 };
        let style = if matches!(p, Piece::Wall { .. }) { Style::Slabs } else { Style::Chunks };
        let kit = b.world.kit(&Recipe { parts: vec![Part { shape, offset: Vec3::ZERO, color }], fine, coarse: 3, style, seed: *piece as u32 * 31 + s.generation + 1 });
        let at = Vec3::new(pos.x as f32, h / 2.0, pos.z as f32);
        if let Some(id) = b.world.place(kit, at, Quat::from_rotation_y(yaw), 0.6, Some(0.0), 0) {
            b.world.shatter(id, at + Vec3::new(0.0, -h * 0.3, 0.0), 1.5);
            b.world.take_cracks();
        }
    }
}

/// A race wall hit: a puff of splinters at the wall (cosmetic; the race never sees it).
fn race_impacts(mut ev: MessageReader<RaceImpact>, mut out: MessageWriter<ImpactEvent>) {
    for r in ev.read() {
        let chips = (3.0 + r.speed * 0.25).min(12.0) as u8;
        out.write(ImpactEvent { pos: r.pos, impulse: r.normal * (r.impulse * 0.2), speed: r.speed, chips, color: 0xb8a58a });
    }
}

/// Tier colours for the bag's shard burst.
fn tier_color(t: Tier) -> Color {
    match t {
        Tier::Common => Color::srgb_u8(0xd9, 0xd4, 0xc7),
        Tier::Rare => Color::srgb_u8(0x4f, 0x9b, 0xff),
        Tier::Epic => Color::srgb_u8(0xb0, 0x5c, 0xff),
        Tier::Legendary => Color::srgb_u8(0xff, 0xb8, 0x2e),
        Tier::Mythic => Color::srgb_u8(0xff, 0x4f, 0x8b),
    }
}

/// Shard bursts waiting for their moment (the bag bursts `burst_in` s after it is opened).
#[derive(Resource, Default)]
struct Scheduled(Vec<(f64, SmashUi)>);

fn bag_and_wheel(mut bags: MessageReader<BagOpened>, mut wheels: MessageReader<WheelStopped>, time: Res<Time>, mut sched: ResMut<Scheduled>, b: Res<Breakables>) {
    let now = time.elapsed_secs_f64();
    for bag in bags.read() {
        if b.level == BreakLevel::Off {
            continue;
        }
        // The bag's art is centred a little above the middle (collection/ui.rs `centred`).
        let pieces = if b.level == BreakLevel::High { 26 } else { 12 };
        sched.0.push((now + bag.burst_in, SmashUi { entity: None, rect: Some(Rect::from_center_size(Vec2::ZERO, Vec2::new(300.0, 300.0))), anchor: super::ui_smash::Anchor::Centre(Vec2::new(0.5, 0.44)), color: Some(tier_color(bag.tier)), pieces, seed: bag.id.len() as u32 * 977 + 13, hide: false }));
    }
    for w in wheels.read() {
        if b.level == BreakLevel::Off {
            continue;
        }
        let _ = w.prize;
        sched.0.push((now + 0.15, SmashUi { entity: None, rect: Some(Rect::from_center_size(Vec2::ZERO, Vec2::new(120.0, 80.0))), anchor: super::ui_smash::Anchor::Centre(Vec2::new(0.5, 0.3)), color: Some(Color::srgb_u8(0xff, 0xd2, 0x4a)), pieces: 10, seed: w.slot as u32 * 131 + 7, hide: false }));
    }
}

fn fire_scheduled(time: Res<Time>, mut sched: ResMut<Scheduled>, mut out: MessageWriter<SmashUi>) {
    let now = time.elapsed_secs_f64();
    let due: Vec<SmashUi> = sched.0.iter().filter(|(t, _)| *t <= now).map(|(_, s)| s.clone()).collect();
    sched.0.retain(|(t, _)| *t > now);
    for s in due {
        out.write(s);
    }
}
