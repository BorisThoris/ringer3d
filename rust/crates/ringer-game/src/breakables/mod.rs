//! Breakables: cosmetic physics comedy around the ring. Toy props (block towers, domino runs,
//! a jointed wooden mannequin, can pyramids, crates, sand towers) stand outside the ring; the
//! marbles knock them over, snap limbs off and shatter them into chunky pre-cut pieces that
//! tumble, settle, fade and go. UI panels can shatter too ([`smash_ui`]).
//!
//! **Never part of the match.** Everything here lives in its own Rapier world
//! ([`world::DebrisWorld`]); the marbles come in as kinematic balls copied from the match each
//! tick (`Res<Session>`, read only), and nothing is ever written back. Marbles push debris;
//! debris never pushes a marble. tests/breakables.rs plays the same match with and without this
//! plugin and checks the results are identical.
//!
//! Hooks (`hooks.rs`): `MatchEvent::Break` (a map prop broke: shatter a copy where it stood),
//! `race_mode::RaceImpact` (a wall hit: a puff of splinters), `collection::ui::BagOpened` and
//! `WheelStopped` (a burst of UI shards). Anyone can send [`ImpactEvent`] or [`SmashUi`].
//!
//! Settings: [`BreakSettings`] (Off / Low / High, or follow the graphics quality), saved as
//! its own record (`ringer3d.breakables.v1`). `RINGER_BREAK=off|low|high` (native) or
//! `?break=off|low|high` (web) forces a level for a run. Caps: [`world::Caps`].

pub mod demo;
pub mod fracture;
mod hooks;
pub mod props;
pub mod ui_smash;
pub mod world;

use std::collections::HashMap;
use std::sync::Arc;

use bevy::{
    asset::RenderAssetUsages,
    light::NotShadowCaster,
    mesh::PrimitiveTopology,
    prelude::*,
    render::render_resource::Face as CullFace,
    transform::TransformSystems,
};
use ringer_core::{Phase, Piece, maps::ArenaId, save::Quality, world as rw};
use serde::{Deserialize, Serialize};

use crate::session::{Session, SessionSet};
use fracture::MeshData;
use world::{Caps, DebrisWorld, ObjId, Role};

pub use ui_smash::{SmashUi, smash_ui, smash_ui_at};

/// How much breaking there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BreakLevel {
    Off,
    Low,
    High,
}

impl BreakLevel {
    pub fn parse(s: &str) -> Option<BreakLevel> {
        match s {
            "off" | "0" => Some(BreakLevel::Off),
            "low" => Some(BreakLevel::Low),
            "high" | "on" | "1" => Some(BreakLevel::High),
            _ => None,
        }
    }
}

/// The player's choice (None = follow the graphics quality: Low -> Low, else High), plus a
/// per-run override (`RINGER_BREAK` / `?break=`).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct BreakSettings {
    pub choice: Option<BreakLevel>,
    pub forced: Option<BreakLevel>,
}

impl BreakSettings {
    pub fn level(&self, graphics: Option<Quality>) -> BreakLevel {
        self.forced.or(self.choice).unwrap_or(match graphics {
            Some(Quality::Low) => BreakLevel::Low,
            _ => BreakLevel::High,
        })
    }
}

/// The saved record (`ringer3d.breakables.v1`).
pub const RECORD_KEY: &str = "ringer3d.breakables.v1";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Record {
    #[serde(default)]
    level: Option<BreakLevel>,
}

/// Set the player's choice and save it (the settings screen calls this; None = automatic).
pub fn set_break_level(settings: &mut BreakSettings, saves: Option<&mut crate::platform::Saves>, level: Option<BreakLevel>) {
    settings.choice = level;
    if let Some(saves) = saves {
        crate::persist::write_record(saves, RECORD_KEY, &Record { level });
    }
}

/// Something hit something (in the world, outside the match sim): shove the props near `pos`
/// and break the ones hit hard; `chips` > 0 also throws that many splinters (a race wall hit).
#[derive(Message, Clone, Copy, Debug)]
pub struct ImpactEvent {
    pub pos: Vec3,
    /// Direction and size (m/s of jolt) of the shove.
    pub impulse: Vec3,
    pub speed: f32,
    pub chips: u8,
    /// Splinter colour (sRGB hex).
    pub color: u32,
}

/// A break worth a sound (also played here when sound is on): for audio.rs to mix if it
/// prefers to own every sound.
#[derive(Message, Clone, Copy, Debug)]
pub struct BreakSfx {
    pub pos: Vec3,
    /// A clack strength on the match's impact scale (a kerb break is 900).
    pub strength: f32,
}

/// Anything with this pushes props and debris like a marble does (a race marble, a ghost).
#[derive(Component, Clone, Copy, Debug)]
pub struct BreakPusher {
    pub radius: f32,
}

/// The breakables' state: the cosmetic world, what has been stood, timings.
#[derive(Resource)]
pub struct Breakables {
    pub world: DebrisWorld,
    pub level: BreakLevel,
    pub web: bool,
    built: Option<(u32, ArenaId, BreakLevel)>,
    pub placed: Vec<(props::PropKind, Vec3)>,
    /// Wall time of the last tick's cosmetic step (ms).
    pub step_ms: f64,
    pub worst_step_ms: f64,
    /// Feed the match's marbles in (off: props only react to impacts).
    pub follow_match: bool,
    /// Hold the cosmetic world still (the demo's web screenshots).
    pub paused: bool,
}

impl Breakables {
    pub fn new(level: BreakLevel, web: bool) -> Self {
        Breakables { world: DebrisWorld::new(caps_for(level, web)), level, web, built: None, placed: Vec::new(), step_ms: 0.0, worst_step_ms: 0.0, follow_match: true, paused: false }
    }
}

pub fn caps_for(level: BreakLevel, web: bool) -> Caps {
    match level {
        BreakLevel::High => Caps::high(web),
        _ => Caps::low(web),
    }
}

/// Order: the cosmetic step runs after the match's fixed tick; drawing after `Update`.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct BreakSet;

/// Adds everything. Headless apps (no `Assets<Mesh>`) get the physics and hooks only.
pub struct BreakablesPlugin;

impl Plugin for BreakablesPlugin {
    fn build(&self, app: &mut App) {
        let web = cfg!(target_arch = "wasm32");
        let mut settings = BreakSettings { forced: forced_level(), ..default() };
        if let Some(saves) = app.world().get_resource::<crate::platform::Saves>() {
            let r: Record = crate::persist::read_record(saves, RECORD_KEY);
            settings.choice = r.level;
        }
        let graphics = app.world().get_resource::<crate::persist::GameSettings>().map(|g| g.s.quality);
        let level = settings.level(graphics);
        app.insert_resource(settings)
            .insert_resource(Breakables::new(level, web))
            .add_message::<ImpactEvent>()
            .add_message::<BreakSfx>()
            .add_message::<SmashUi>()
            .add_systems(PreUpdate, begin_frame)
            .add_systems(Update, (place_props, apply_impacts).chain().in_set(BreakSet).after(SessionSet))
            .add_systems(FixedPostUpdate, step_world);
        hooks::add(app);
        let render = app.world().contains_resource::<Assets<Mesh>>() && app.world().contains_resource::<Assets<StandardMaterial>>();
        if render {
            app.init_resource::<DebrisRender>().add_systems(PostUpdate, sync_views.before(TransformSystems::Propagate));
        }
        app.add_systems(Update, crack_sounds.after(BreakSet));
        ui_smash::add(app);
        demo::add(app);
    }
}

fn forced_level() -> Option<BreakLevel> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var("RINGER_BREAK").ok().and_then(|v| BreakLevel::parse(&v))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let search = web_sys::window().and_then(|w| w.location().search().ok())?;
        let params = web_sys::UrlSearchParams::new_with_str(&search).ok()?;
        params.get("break").and_then(|v| BreakLevel::parse(&v))
    }
}

/// A new frame: the spawn budget refills; the level follows the settings.
fn begin_frame(mut b: ResMut<Breakables>, settings: Res<BreakSettings>, gs: Option<Res<crate::persist::GameSettings>>) {
    let level = settings.level(gs.map(|g| g.s.quality));
    if level != b.level {
        b.level = level;
        let caps = caps_for(level, b.web);
        b.world.clear();
        b.world.caps = caps;
        b.built = None;
        info!("ringer: breakables level {level:?} (caps {caps:?})");
    }
    b.world.begin_frame();
}

/// Map pieces the debris should bump into: (center, half extents, yaw) boxes.
fn static_boxes(pieces: &[Piece]) -> Vec<(Vec3, Vec3, f32)> {
    pieces
        .iter()
        .filter_map(|p| match p {
            Piece::Wall { x, z, len, thick, h, a, .. } => Some((Vec3::new(*x as f32, *h as f32 / 2.0, *z as f32), Vec3::new(*len as f32 / 2.0, *h as f32 / 2.0, *thick as f32 / 2.0), -*a as f32)),
            Piece::Post { x, z, r, h, .. } => Some((Vec3::new(*x as f32, *h as f32 / 2.0, *z as f32), Vec3::new(*r as f32, *h as f32 / 2.0, *r as f32), 0.0)),
            Piece::Bumper { x, z, r, .. } => Some((Vec3::new(*x as f32, 0.2, *z as f32), Vec3::new(*r as f32, 0.2, *r as f32), 0.0)),
            _ => None,
        })
        .collect()
}

/// Where a map piece is and how much room it takes (for placing props clear of it).
pub fn piece_spot(p: &Piece) -> Option<(f32, f32, f32)> {
    match p {
        Piece::Wall { x, z, len, .. } => Some((*x as f32, *z as f32, *len as f32 / 2.0)),
        Piece::Post { x, z, r, .. } | Piece::Bumper { x, z, r, .. } | Piece::Bump { x, z, r, .. } | Piece::Zone { x, z, r, .. } | Piece::Hole { x, z, r, .. } => Some((*x as f32, *z as f32, *r as f32)),
        Piece::Ridge { x1, z1, x2, z2, .. } => Some((((x1 + x2) / 2.0) as f32, ((z1 + z2) / 2.0) as f32, ((x2 - x1).hypot(z2 - z1) / 2.0) as f32)),
    }
}

/// Stand the field's props for each new match (or field, or level).
fn place_props(mut b: ResMut<Breakables>, s: Option<Res<Session>>) {
    let Some(s) = s else { return };
    if b.level == BreakLevel::Off {
        if b.built.is_some() || b.world.body_count() > 0 {
            b.world.clear();
            b.built = None;
            b.placed.clear();
        }
        return;
    }
    let key = (s.generation, s.setup.arena, b.level);
    if b.built == Some(key) {
        return;
    }
    let b = &mut *b;
    b.world.clear();
    b.world.forget_kits();
    b.world.reset_statics(&static_boxes(&s.m.config.pieces));
    let seats: Vec<f32> = (0..s.m.config.players.len()).map(|i| s.m.seat_angle(i) as f32).collect();
    let blocked: Vec<(f32, f32, f32)> = s.m.config.pieces.iter().filter_map(piece_spot).collect();
    b.placed = props::place_arena(&mut b.world, s.setup.arena, b.level == BreakLevel::High, s.setup.seed.wrapping_mul(2654435761).wrapping_add(s.generation), &seats, &blocked);
    b.built = Some(key);
    info!("ringer: breakables stood {} sets ({} bodies) on {:?}", b.placed.len(), b.world.body_count(), s.setup.arena);
}

/// The marbles, read from the match (never written): where each is this tick.
pub fn marbles_of(s: &Session) -> Vec<(u32, Vec3, f32)> {
    let mut out = Vec::new();
    if let Some(sim) = &s.m.sim {
        for b in &sim.bodies {
            let (t, _) = sim.pose_of(b.body);
            out.push((b.id, Vec3::new(t.x, t.y, t.z), b.radius as f32));
        }
        return out;
    }
    for t in &s.m.layout.targets {
        out.push((t.id, Vec3::new(t.x as f32, t.y as f32, t.z as f32), rw::TARGET_RADIUS as f32));
    }
    if let Some(sh) = &s.m.layout.shooter {
        if s.m.phase != Phase::GameOver {
            out.push((sh.id, Vec3::new(sh.x as f32, sh.y as f32, sh.z as f32), rw::SHOOTER_RADIUS as f32));
        }
    }
    out
}

/// One cosmetic tick, after the match's.
fn step_world(mut b: ResMut<Breakables>, s: Option<Res<Session>>, pushers: Query<(Entity, &GlobalTransform, &BreakPusher)>) {
    if b.level == BreakLevel::Off || b.paused {
        return;
    }
    let t0 = crate::now_ms();
    let mut list = match (&s, b.follow_match) {
        (Some(s), true) => marbles_of(s),
        _ => Vec::new(),
    };
    for (e, tf, p) in &pushers {
        list.push(((e.index_u32()) | 0x8000_0000, tf.translation(), p.radius));
    }
    b.world.set_marbles(&list);
    b.world.step();
    let ms = crate::now_ms() - t0;
    b.step_ms = ms;
    b.worst_step_ms = b.worst_step_ms.max(ms);
}

fn apply_impacts(mut b: ResMut<Breakables>, mut ev: MessageReader<ImpactEvent>) {
    for e in ev.read() {
        if b.level == BreakLevel::Off {
            continue;
        }
        b.world.impact(e.pos, e.impulse, 1.2 + e.speed * 0.04);
        if e.chips > 0 {
            b.world.burst(e.pos, e.impulse, e.color, e.chips as usize, 2.0 + e.speed * 0.25);
        }
    }
}

// ---- drawing -----------------------------------------------------------------------------

#[derive(Component)]
pub struct DebrisView(pub ObjId);

#[derive(Resource, Default)]
struct DebrisRender {
    mat: Option<Handle<StandardMaterial>>,
    ink: Option<Handle<StandardMaterial>>,
    meshes: HashMap<usize, (Arc<MeshData>, Handle<Mesh>)>,
    ents: HashMap<ObjId, Entity>,
}

pub fn mesh_from(d: &MeshData) -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, d.pos.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, d.nrm.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, d.col.clone())
}

/// Spawn, move and despawn the drawn objects to match the cosmetic world.
fn sync_views(
    mut commands: Commands,
    mut b: ResMut<Breakables>,
    mut r: ResMut<DebrisRender>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut q: Query<&mut Transform, With<DebrisView>>,
) {
    let b = &mut *b;
    let r = &mut *r;
    if r.mat.is_none() {
        r.mat = Some(mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.78, reflectance: 0.18, ..default() }));
        r.ink = Some(mats.add(StandardMaterial { base_color: Color::srgb_u8(0x17, 0x12, 0x1f), unlit: true, cull_mode: Some(CullFace::Front), ..default() }));
    }
    for id in b.world.removed.drain(..) {
        if let Some(e) = r.ents.remove(&id) {
            commands.entity(e).despawn();
        }
    }
    let high = b.level == BreakLevel::High;
    for id in std::mem::take(&mut b.world.spawned) {
        let Some(o) = b.world.obj(id) else { continue };
        let Some((t, rot, s)) = b.world.pose(id) else { continue };
        let key = Arc::as_ptr(&o.mesh) as usize;
        let h = match r.meshes.get(&key) {
            Some((_, h)) => h.clone(),
            None => {
                let h = meshes.add(mesh_from(&o.mesh));
                r.meshes.insert(key, (o.mesh.clone(), h.clone()));
                h
            }
        };
        let mut e = commands.spawn((Mesh3d(h.clone()), MeshMaterial3d(r.mat.clone().unwrap()), Transform { translation: t, rotation: rot, scale: Vec3::splat(s) }, DebrisView(id)));
        let small = matches!(o.role, Role::Chip | Role::Debris);
        if !high || o.role == Role::Chip {
            e.insert(NotShadowCaster);
        }
        if high && !matches!(o.role, Role::Chip) {
            let ink = r.ink.clone().unwrap();
            let k = if small { 1.07 } else { 1.04 };
            e.with_children(|c| {
                c.spawn((Mesh3d(h), MeshMaterial3d(ink), Transform::from_scale(Vec3::splat(k)), NotShadowCaster));
            });
        }
        r.ents.insert(id, e.id());
    }
    for (id, e) in &r.ents {
        let Ok(mut tf) = q.get_mut(*e) else { continue };
        let Some((t, rot, s)) = b.world.pose(*id) else { continue };
        tf.translation = t;
        tf.rotation = rot;
        tf.scale = Vec3::splat(s);
    }
    // Meshes nobody uses any more (only this cache holds them).
    if r.meshes.len() > 256 {
        r.meshes.retain(|_, (a, _)| Arc::strong_count(a) > 1);
    }
}

// ---- sound ---------------------------------------------------------------------------------

#[derive(Default)]
struct CrackGate {
    gate: ringer_audio::ClackGate,
    last: Option<f64>,
    seed: u32,
}

/// Breaks clack (the match's kerb recordings via `sample_for`, its own gate, at most one every
/// 70 ms). Only where the game plays sound at all (Bevy's audio plugin is never added to
/// automated runs); [`BreakSfx`] is sent either way.
#[allow(clippy::too_many_arguments)]
fn crack_sounds(
    mut commands: Commands,
    mut b: ResMut<Breakables>,
    mut out: MessageWriter<BreakSfx>,
    time: Res<Time>,
    s: Option<Res<Session>>,
    assets: Option<Res<AssetServer>>,
    audio: Option<Res<Assets<bevy::audio::AudioSource>>>,
    gs: Option<Res<crate::persist::GameSettings>>,
    mut gate: Local<CrackGate>,
) {
    let cracks = b.world.take_cracks();
    if cracks.is_empty() {
        return;
    }
    let now = time.elapsed_secs_f64();
    let surface = s.as_ref().map(|s| crate::audio::surface_of(ringer_core::arenas::arena(s.setup.arena).surface_kind)).unwrap_or(ringer_audio::Surface::Wood);
    for c in cracks {
        out.write(BreakSfx { pos: c.pos, strength: c.strength });
        if gate.last.is_some_and(|t| now - t < 0.07) || !gate.gate.allow(now, c.strength as f64) {
            continue;
        }
        gate.last = Some(now);
        let (Some(assets), Some(_)) = (&assets, &audio) else { continue };
        gate.seed = gate.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let sfx = ringer_audio::Sfx::Clack { strength: c.strength as f64, kind: ringer_audio::ContactKind::Kerb };
        let Some(sp) = ringer_audio::sample_for(&sfx, surface, gate.seed) else { continue };
        let vol = gs.as_ref().map(|g| ringer_audio::Volumes::from_settings(g.s.sfx, g.s.music)).unwrap_or_default();
        let gain = vol.gain(sfx.category()) * sp.gain as f32 * 0.8;
        if gain <= 0.0 {
            continue;
        }
        let h: Handle<bevy::audio::AudioSource> = assets.load(format!("sfx/{}", sp.file));
        commands.spawn((AudioPlayer(h), PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(gain)).with_speed(sp.rate as f32)));
    }
}
