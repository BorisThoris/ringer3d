//! The match as you see it: the camera, the map's pieces (`maps::generate_map`), the marbles
//! where the rules and the sim put them, the camera rig, the aim guide, and captured marbles
//! carried off to their winner's side of the table. The field itself (ground, ring, bank,
//! light, scenery) is arena_look.rs, rebuilt whenever the session's arena changes.

use std::collections::HashMap;

use bevy::{
    post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter},
    camera::Hdr,
    light::{CascadeShadowConfigBuilder, NotShadowCaster, ShadowFilteringMethod},
    pbr::{DistanceFog, FogFalloff},
    prelude::*,
    render::view::Tonemapping,
};
use ringer_core::{
    MatchEvent, Phase, Piece, SHOOTER_ID,
    arenas::{Arena, arena},
    forge::mib_looks,
    physics::placement_point,
    props::initial_props,
    world,
};

use crate::field::*;
use crate::piece_look::Finish;
use crate::input::Gesture;
use crate::marble::*;
use crate::session::{Session, SessionSet, shooter_spot};

#[derive(Component)]
pub struct MainCam;

/// Everything that belongs to one match (despawned on "play again").
#[derive(Component)]
struct MatchEntity;

#[derive(Component)]
struct PropView(usize);

/// A captured marble on its way to the winner's tray.
#[derive(Component)]
struct Carry {
    from: Vec3,
    to: Vec3,
    t: f32,
}

#[derive(Component)]
struct AimGuide;

/// Shared look data for the field, ready once the sky has loaded. `ver` changes with every
/// field build (the marbles are rebuilt to reflect the new field).
#[derive(Resource, Clone)]
pub struct SceneAssets {
    pub sky: Handle<Image>,
    pub ground: Handle<Image>,
    pub lit: MarbleLighting,
    pub ver: u32,
    pub arena: ringer_core::maps::ArenaId,
}

/// The most aim guide this match allows (a Tower floor's cap); None = the player's setting.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct GuideCap(pub Option<ringer_core::save::GuideMode>);

/// Which marble entity stands for what in the current match.
#[derive(Resource, Default)]
pub(crate) struct MatchView {
    generation: Option<u32>,
    field: u32,
    targets: HashMap<u32, Entity>,
    pub(crate) shooters: [Option<Entity>; 2],
    trays: [u32; 2],
}

/// Over-the-shoulder camera, eased toward where the game wants it.
#[derive(Resource)]
pub struct CamRig {
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub target: Vec3,
    pub ready: bool,
    /// Menus over the field: a slow orbit over the whole table.
    pub orbit: bool,
    /// The player's own camera (the `Camera` stick, `Zoom`): yaw offset (reset each turn),
    /// pitch offset and a zoom factor on top of where the game puts the camera.
    pub user_yaw: f32,
    pub user_pitch: f32,
    pub user_zoom: f32,
}

pub struct ViewPlugin {
    pub ink: bool,
    /// The render bench: three marbles close up, no match.
    pub closeup: bool,
}

#[derive(Resource, Clone, Copy)]
pub struct ViewOptions {
    pub ink: bool,
}

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ViewOptions { ink: self.ink })
            .insert_resource(MatchView::default())
            .insert_resource(CamRig { yaw: 0.0, pitch: 0.62, dist: 6.4, target: Vec3::ZERO, ready: false, orbit: false, user_yaw: 0.0, user_pitch: 0.0, user_zoom: 1.0 })
            .init_resource::<GuideCap>()
            .add_plugins(crate::arena_look::ArenaLookPlugin)
            .add_systems(Startup, spawn_camera);
        if self.closeup {
            app.add_systems(Update, (build_closeup, follow_decals).chain().after(SessionSet).after(crate::arena_look::FieldSet));
        } else {
            app.add_systems(Update, (build_match_view, sync_view, carry, aim_guide, camera_rig, follow_decals).chain().after(SessionSet).after(crate::arena_look::FieldSet));
        }
    }
}

pub fn arena_of(s: &Session) -> &'static Arena {
    arena(s.setup.arena)
}

/// The arena's light, in three.js units (exposure is matched on the camera). `tile`: the
/// world size of one ground tile (the marbles reflect the ground).
pub fn lighting(a: &Arena, sky_up: Vec3, sky_down: Vec3, tile: f32) -> MarbleLighting {
    let sun = Vec3::from_array(lin(hex(a.sun.0)));
    let hemi_sky = Vec3::from_array(lin(hex(a.ambient.0)));
    let hemi_ground = Vec3::from_array(lin(hex(a.ambient.1)));
    // arenaBuilder's HemisphereLight(0.5) through a Lambert BRDF.
    let hemi = 0.5 / std::f32::consts::PI;
    let si = sun_intensity(a);
    MarbleLighting {
        sun_dir: sun_dir(a).normalize(),
        sun_color: sun,
        sun_strength: si,
        sky_up: sky_up + hemi_sky * hemi,
        sky_down: sky_down + hemi_ground * hemi,
        reflect: 1.15,
        // The toon ground takes the key at full band (no N.L falloff) plus the hemisphere.
        ground_light: sun * si / std::f32::consts::PI + hemi_sky * hemi,
        ground_tile: tile,
    }
}

/// Shadow cascades: WebGL2 has one, so it gets a single cascade fitted to the play area.
pub fn cascades() -> CascadeShadowConfigBuilder {
    if cfg!(feature = "webgl2") {
        CascadeShadowConfigBuilder { num_cascades: 1, minimum_distance: 0.1, maximum_distance: 20.0, ..default() }
    } else {
        CascadeShadowConfigBuilder { num_cascades: 2, first_cascade_far_bound: 6.0, maximum_distance: 30.0, ..default() }
    }
}

/// The one camera (also the UI's), there from the first frame so menus draw before any field.
fn spawn_camera(mut commands: Commands, pixel: Res<crate::pixel_view::PixelView>, deck: Option<Res<crate::controls::DeckProfile>>) {
    // The graphics preset's shadow map (a Deck 1024, the desktop 2048). MSAA is the field's
    // (arena_look: by quality and preset), set once when the field is built: setting it here too
    // recompiled every pipeline mid-start and left frames with no scene or UI art.
    let preset = deck.map(|d| d.preset).unwrap_or_default();
    commands.insert_resource(bevy::light::DirectionalLightShadowMap { size: preset.shadow_map() });
    let fog = Color::srgb_u8(0xcd, 0xb7, 0x96);
    let cam = commands.spawn((
        Camera3d::default(),
        MainCam,
        // Drawn into the pixel view's image (full resolution unless RINGER_PIXEL asks otherwise).
        pixel.target(),
        Projection::Perspective(PerspectiveProjection { fov: 48f32.to_radians(), near: 0.05, far: 400.0, ..default() }),
        Transform::from_xyz(0.0, 8.0, 10.0).looking_at(Vec3::ZERO, Vec3::Y),
        Hdr,
        Tonemapping::AcesFitted,
        // three's ACESFilmic scales by exposure / 0.6 before the fit: ev100 -1 gives 1/0.6.
        bevy::camera::Exposure { ev100: -1.0 },
        DistanceFog { color: fog, falloff: FogFalloff::Linear { start: FOG_NEAR, end: FOG_FAR }, ..default() },
        AmbientLight { color: Color::srgb_u8(0xff, 0xf0, 0xd8), brightness: 0.5 / std::f32::consts::PI, ..default() },
        Bloom { intensity: 0.12, prefilter: BloomPrefilter { threshold: 0.96, threshold_softness: 0.1 }, composite_mode: BloomCompositeMode::Additive, ..Bloom::NATURAL },
        ShadowFilteringMethod::Gaussian,
    ));
    let _ = cam;
    commands.insert_resource(ClearColor(fog));
}

/// Desk props and ground clutter, by skin: (colour, roughness).
fn skin_color(skin: &str, i: usize) -> u32 {
    match skin {
        "book" => [0xc0392b, 0x2e6fb5, 0x3c8c4a, 0xe0a526][i % 4],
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

#[allow(clippy::too_many_arguments)]
fn build_match_view(
    mut commands: Commands,
    s: Res<Session>,
    assets: Option<Res<SceneAssets>>,
    kit: Option<Res<MarbleKit>>,
    opts: Res<ViewOptions>,
    mut view: ResMut<MatchView>,
    old: Query<Entity, With<MatchEntity>>,
    decals: Query<(Entity, &Decal)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut marble_mats: ResMut<Assets<MarbleMaterial>>,
    mut rig: ResMut<CamRig>,
    mut images: ResMut<Assets<Image>>,
    mut detail: Local<Option<Handle<Image>>>,
) {
    let (Some(assets), Some(kit)) = (assets, kit) else { return };
    // A new match, or a new field (the marbles reflect it): build the table's things again.
    if view.generation == Some(s.generation) && view.field == assets.ver {
        return;
    }
    // A field still on its way (the arena changed): wait for it.
    if assets.arena != s.setup.arena {
        return;
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    for (e, d) in &decals {
        if old.contains(d.of) {
            commands.entity(e).despawn();
        }
    }
    *view = MatchView { generation: Some(s.generation), field: assets.ver, ..default() };
    rig.ready = false;
    let ink_mat = kit.ink.clone();
    // The pieces' pixel-art detail (arena_look::pixel_detail), twice per UV square so a long wall's
    // texels match the scenery's.
    let detail = detail.get_or_insert_with(|| images.add(crate::arena_look::pixel_detail())).clone();

    // ---- the map's pieces ---------------------------------------------------------------
    for (i, p) in s.map.pieces.iter().enumerate() {
        let skin = p.skin().unwrap_or(p.kind());
        // The piece's toy look on this field (piece_look.rs); the desk's own skins keep theirs.
        let look = crate::piece_look::look(s.setup.arena, p, i);
        let paint = |std_mats: &mut Assets<StandardMaterial>, hex: u32, finish: Finish| {
            let (rough, refl, metal) = match finish {
                Finish::Matte => (0.75, 0.2, 0.0),
                Finish::Gloss => (0.35, 0.45, 0.0),
                Finish::Metal => (0.3, 0.5, 0.85),
                Finish::Glow | Finish::Glass(_) => (0.2, 0.5, 0.0),
            };
            std_mats.add(StandardMaterial {
                base_color: match finish {
                    Finish::Glass(a) => srgb(hex).with_alpha(a),
                    _ => srgb(hex),
                },
                base_color_texture: matches!(finish, Finish::Matte | Finish::Gloss).then(|| detail.clone()),
                uv_transform: bevy::math::Affine2::from_scale(Vec2::splat(2.0)),
                perceptual_roughness: rough,
                reflectance: refl,
                metallic: metal,
                unlit: finish == Finish::Glow,
                alpha_mode: if matches!(finish, Finish::Glass(_)) { AlphaMode::Blend } else { AlphaMode::Opaque },
                ..default()
            })
        };
        let desk_skin = matches!(skin, "eraser" | "ruler" | "mug" | "pot" | "paper" | "coin" | "coin-silver" | "pencil" | "paperclip" | "coffee" | "book");
        let body = match look.body {
            Some((hex, finish)) => Some((if desk_skin && !matches!(skin, "book" | "mug") { skin_color(skin, i) } else { hex }, finish)),
            None => None,
        };
        let mat = body.map(|(hex, finish)| paint(&mut std_mats, hex, finish));
        let (mesh, hull, tf): (Handle<Mesh>, Option<Handle<Mesh>>, Transform) = match p {
            Piece::Wall { x, z, len, thick, h, a, .. } => {
                let (l, t, hh) = (*len as f32, *thick as f32, *h as f32);
                (
                    meshes.add(Cuboid::new(l, hh, t)),
                    Some(meshes.add(Cuboid::new(l + 0.07, hh + 0.07, t + 0.07))),
                    Transform::from_xyz(*x as f32, hh / 2.0, *z as f32).with_rotation(Quat::from_rotation_y(-*a as f32)),
                )
            }
            Piece::Post { x, z, r, h, .. } => {
                let (rr, hh) = (*r as f32, *h as f32);
                (meshes.add(Cylinder::new(rr, hh)), Some(meshes.add(Cylinder::new(rr + 0.035, hh + 0.07))), Transform::from_xyz(*x as f32, hh / 2.0, *z as f32))
            }
            Piece::Bumper { x, z, r, .. } => (meshes.add(Cylinder::new(*r as f32, 0.45)), Some(meshes.add(Cylinder::new(*r as f32 + 0.035, 0.52))), Transform::from_xyz(*x as f32, 0.225, *z as f32)),
            Piece::Bump { x, z, r, sink, .. } => (meshes.add(Sphere::new(*r as f32).mesh().uv(32, 16)), None, Transform::from_xyz(*x as f32, (r * (1.0 - 2.0 * sink)) as f32, *z as f32)),
            Piece::Ridge { x1, z1, x2, z2, r, .. } => {
                let d = Vec3::new((x2 - x1) as f32, 0.0, (z2 - z1) as f32);
                let len = d.length();
                if len < 1e-3 {
                    continue;
                }
                (
                    meshes.add(Capsule3d::new(*r as f32, len)),
                    None,
                    Transform::from_xyz(((x1 + x2) / 2.0) as f32, (-r * 0.35) as f32, ((z1 + z2) / 2.0) as f32).with_rotation(Quat::from_rotation_arc(Vec3::Y, d / len)),
                )
            }
            Piece::Zone { x, z, r, a, .. } => {
                let rr = *r as f32;
                let mesh = if skin == "paper" { meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(rr * 0.9)).mesh()) } else { meshes.add(Circle::new(rr).mesh()) };
                let rot = if skin == "paper" { Quat::from_rotation_y(-*a as f32) } else { Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2) };
                (mesh, None, Transform::from_xyz(*x as f32, 0.004 + i as f32 * 0.0004, *z as f32).with_rotation(rot))
            }
            Piece::Hole { x, z, r, .. } => (meshes.add(Circle::new(*r as f32).mesh()), None, Transform::from_xyz(*x as f32, 0.006, *z as f32).with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))),
        };
        let mat = if matches!(p, Piece::Hole { .. }) { Some(std_mats.add(StandardMaterial { base_color: srgb(INK), unlit: true, ..default() })) } else { mat };
        let flat = matches!(p, Piece::Zone { .. } | Piece::Hole { .. });
        let mut e = commands.spawn((tf, Visibility::default(), MatchEntity, PropView(i)));
        if let Some(mat) = mat.clone() {
            e.insert((Mesh3d(mesh), MeshMaterial3d(mat)));
            if flat {
                e.insert(NotShadowCaster);
            }
        }
        let pivot = e.id();
        // A see-through body skips the ink hull: its inside would show through the glass as a
        // dark box (the glass's edges read on their own).
        let glass_body = matches!(body, Some((_, Finish::Glass(_))));
        if let (Some(h), true, true, false) = (hull, opts.ink, mat.is_some(), glass_body) {
            commands.entity(pivot).with_children(|c| {
                c.spawn((Mesh3d(h), MeshMaterial3d(ink_mat.clone()), NotShadowCaster));
            });
        }
        for d in look.decos {
            let inked = d.ink && !matches!(d.finish, Finish::Glass(_));
            let ink_scale = inked.then(|| crate::piece_look::half_extents(&d.mesh)).flatten().map(|he| {
                let he = he.max(Vec3::splat(1e-4));
                Vec3::ONE + Vec3::splat(0.018) / (he * d.tf.scale.abs().max(Vec3::splat(1e-4)))
            });
            let mesh = meshes.add(d.mesh);
            let m = paint(&mut std_mats, d.color, d.finish);
            let mut c = commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(m), d.tf, Visibility::default()));
            if flat || !inked {
                c.insert(NotShadowCaster);
            }
            if let (Some(k), true) = (ink_scale, opts.ink) {
                c.with_children(|h| {
                    h.spawn((Mesh3d(mesh), MeshMaterial3d(ink_mat.clone()), Transform::from_scale(k), NotShadowCaster));
                });
            }
            let id = c.id();
            commands.entity(pivot).add_child(id);
        }
    }

    // ---- marbles ------------------------------------------------------------------------
    let mibs = mib_looks();
    let mut put = |commands: &mut Commands, look: &Look, pos: Vec2, r: f32, seed: f64| {
        let e = spawn_marble(commands, &kit, &mut marble_mats, &mut std_mats, look, pos, r, seed, &assets.lit, assets.sky.clone(), assets.ground.clone(), opts.ink);
        commands.entity(e).insert(MatchEntity);
        e
    };
    for t in &s.m.layout.targets {
        let look = Look::of(&mibs[(t.id as usize * 5) % mibs.len()]);
        let e = put(&mut commands, &look, Vec2::new(t.x as f32, t.z as f32), world::TARGET_RADIUS as f32, 1.0 + t.id as f64);
        view.targets.insert(t.id, e);
    }
    for (seat, p) in s.m.config.players.iter().enumerate().take(2) {
        let look = Look::for_id(&p.marble);
        let (x, z) = placement_point(s.m.seat_angle(seat));
        let e = put(&mut commands, &look, Vec2::new(x as f32, z as f32), world::SHOOTER_RADIUS as f32, 0.5 + seat as f64);
        view.shooters[seat] = Some(e);
    }

    // ---- aim guide: an ink-edged arrow on the table -----------------------------------
    let quad = meshes.add(Plane3d::new(Vec3::Y, Vec2::new(0.5, 0.5)).mesh());
    let white = std_mats.add(StandardMaterial { base_color: Color::srgba(1.0, 0.97, 0.9, 0.9), unlit: true, alpha_mode: AlphaMode::Blend, ..default() });
    let ink = std_mats.add(StandardMaterial { base_color: srgb(INK).with_alpha(0.85), unlit: true, alpha_mode: AlphaMode::Blend, ..default() });
    commands
        .spawn((Transform::default(), Visibility::Hidden, AimGuide, MatchEntity))
        .with_children(|c| {
            c.spawn((Mesh3d(quad.clone()), MeshMaterial3d(ink), Transform::from_xyz(0.5, 0.015, 0.0).with_scale(Vec3::new(1.0, 1.0, 0.11)), NotShadowCaster));
            c.spawn((Mesh3d(quad), MeshMaterial3d(white), Transform::from_xyz(0.5, 0.02, 0.0).with_scale(Vec3::new(0.98, 1.0, 0.06)), NotShadowCaster));
        });
}

#[allow(clippy::type_complexity)]
fn sync_view(
    mut commands: Commands,
    s: Res<Session>,
    mut view: ResMut<MatchView>,
    mut marbles: Query<(&mut Transform, &mut Visibility), (With<MarbleBody>, Without<PropView>, Without<Carry>)>,
    mut props: Query<(&PropView, &mut Transform, &mut Visibility), Without<MarbleBody>>,
) {
    if view.generation != Some(s.generation) {
        return;
    }
    let m = &s.m;
    // Captures: carry the marble off to its winner's tray on the bank.
    for e in &s.events {
        if let MatchEvent::Capture { player, marble_id, .. } = e {
            if let Some(ent) = view.targets.remove(marble_id) {
                let k = view.trays[*player.min(&1)];
                view.trays[*player.min(&1)] += 1;
                let seat = m.seat_angle(*player) as f32;
                let ang = seat + (k as f32 - 6.0) * 0.05;
                let r = world::BOUNDARY_RADIUS as f32 + 0.3;
                let to = Vec3::new(ang.cos() * r, 0.55 + world::TARGET_RADIUS as f32, ang.sin() * r);
                let from = marbles.get(ent).map(|(t, _)| t.translation).unwrap_or(to);
                commands.entity(ent).insert(Carry { from, to, t: 0.0 });
            }
        }
    }
    let shooter_ent = view.shooters[m.current.min(1)];
    if let Some(sim) = &m.sim {
        for b in &sim.bodies {
            let ent = if b.id == SHOOTER_ID { shooter_ent } else { view.targets.get(&b.id).copied() };
            let Some(ent) = ent else { continue };
            let (t, r) = sim.pose_of(b.body);
            if let Ok((mut tf, _)) = marbles.get_mut(ent) {
                tf.translation = Vec3::new(t.x, t.y, t.z);
                tf.rotation = Quat::from_xyzw(r.x, r.y, r.z, r.w);
            }
        }
        for p in &sim.props {
            let (t, r) = sim.pose_of(p.body);
            for (pv, mut tf, mut vis) in &mut props {
                if pv.0 == p.i {
                    tf.translation = Vec3::new(t.x, t.y, t.z);
                    tf.rotation = Quat::from_xyzw(r.x, r.y, r.z, r.w);
                    if p.broken && *vis != Visibility::Hidden {
                        *vis = Visibility::Hidden;
                    }
                }
            }
        }
        for (seat, e) in view.shooters.iter().enumerate() {
            if let (Some(e), true) = (e, seat != m.current) {
                if let Ok((_, mut v)) = marbles.get_mut(*e) {
                    *v = Visibility::Hidden;
                }
            }
        }
        return;
    }
    // Between shots: the layout is the truth.
    for t in &m.layout.targets {
        if let Some(ent) = view.targets.get(&t.id) {
            if let Ok((mut tf, _)) = marbles.get_mut(*ent) {
                let p = Vec3::new(t.x as f32, t.y as f32, t.z as f32);
                if tf.translation != p {
                    tf.translation = p;
                }
            }
        }
    }
    for (seat, e) in view.shooters.iter().enumerate() {
        let Some(e) = e else { continue };
        let Ok((mut tf, mut v)) = marbles.get_mut(*e) else { continue };
        let show = seat == m.current && m.phase != Phase::GameOver;
        let want = if show { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
        if show {
            let (x, z) = shooter_spot(m, s.place_angle);
            let p = Vec3::new(x as f32, world::SHOOTER_RADIUS as f32, z as f32);
            if tf.translation != p {
                tf.translation = p;
            }
        }
    }
    let states = m.layout.props.clone().unwrap_or_else(|| initial_props(&m.config.pieces));
    for st in states {
        for (pv, mut tf, mut vis) in &mut props {
            if pv.0 != st.i {
                continue;
            }
            let y = tf.translation.y;
            let p = Vec3::new(st.x as f32, y, st.z as f32);
            if tf.translation != p {
                tf.translation = p;
                if matches!(m.config.pieces[st.i], Piece::Wall { .. }) {
                    tf.rotation = Quat::from_rotation_y(-st.a as f32);
                }
            }
            let want = if st.broken { Visibility::Hidden } else { Visibility::Inherited };
            if *vis != want {
                *vis = want;
            }
        }
    }
}

fn carry(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut Carry, &mut Transform)>) {
    for (e, mut c, mut tf) in &mut q {
        c.t = (c.t + time.delta_secs() / 0.9).min(1.0);
        let k = c.t * c.t * (3.0 - 2.0 * c.t);
        let hop = (c.t * std::f32::consts::PI).sin() * 1.4;
        tf.translation = c.from.lerp(c.to, k) + Vec3::Y * hop;
        if c.t >= 1.0 {
            commands.entity(e).remove::<Carry>();
            // Parked: leave it where the tray put it (sync_view no longer knows it).
            commands.entity(e).insert(Parked);
        }
    }
}

#[derive(Component)]
struct Parked;

#[allow(clippy::too_many_arguments)]
fn aim_guide(
    s: Res<Session>,
    g: Res<Gesture>,
    cap: Res<GuideCap>,
    gs: Option<Res<crate::persist::GameSettings>>,
    mut q: Query<(&mut Transform, &mut Visibility), With<AimGuide>>,
) {
    let Ok((mut tf, mut vis)) = q.single_mut() else { return };
    let Some((aim, power)) = g.preview.filter(|_| s.human_to_aim()) else {
        if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
        return;
    };
    let (x, z) = shooter_spot(&s.m, s.place_angle);
    // The aim guide setting, capped by a Tower floor (save::cap_guide): full, a short stub, or
    // only the shooter's own arrow head.
    let mode = ringer_core::save::cap_guide(gs.map(|g| g.s.guide).unwrap_or(ringer_core::save::GuideMode::Full), cap.0);
    let full = 0.6 + power as f32 * 4.4;
    let len = match mode {
        ringer_core::save::GuideMode::Full => full,
        ringer_core::save::GuideMode::Short => full.min(ringer_core::save::guide_length(mode) as f32),
        ringer_core::save::GuideMode::Off => 0.45,
    };
    *tf = Transform::from_xyz(x as f32, 0.0, z as f32).with_rotation(Quat::from_rotation_y(-aim as f32)).with_scale(Vec3::new(len, 1.0, 1.0));
    tf.translation += Vec3::new(aim.cos() as f32, 0.0, aim.sin() as f32) * world::SHOOTER_RADIUS as f32 * 1.3;
    *vis = Visibility::Inherited;
}

/// Where the camera wants to be: behind the shooter facing the targets while aiming, up and
/// back while the shot rolls, a slow orbit over the result.
fn camera_rig(
    s: Res<Session>,
    g: Res<Gesture>,
    time: Res<Time>,
    mut rig: ResMut<CamRig>,
    mut cams: Query<&mut Transform, With<MainCam>>,
    marbles: Query<&Transform, (With<MarbleBody>, Without<MainCam>)>,
    view: Res<MatchView>,
    actions: Option<Res<crate::controls::ActionState>>,
    set: Option<Res<crate::controls::ActiveActionSet>>,
    mut turn: Local<Option<(usize, u32)>>,
    photo: Query<(), With<crate::photo::PhotoOverlay>>,
) {
    // Photo mode drives the camera itself (photo.rs).
    if !photo.is_empty() {
        return;
    }
    let Ok(mut cam) = cams.single_mut() else { return };
    // The player's camera: the right stick orbits and tilts, Zoom (d-pad up/down, R/F) zooms.
    // The orbit goes back to the game's view on every new turn.
    {
        let dt = time.delta_secs().min(0.1);
        let key = (s.m.current, s.m.shots_taken);
        if *turn != Some(key) {
            *turn = Some(key);
            rig.user_yaw = 0.0;
        }
        let in_match = set.as_ref().is_none_or(|a| a.current() == crate::controls::ActionSetKind::Match);
        if let (Some(a), true, false) = (actions.as_ref(), in_match, rig.orbit) {
            let c = a.axis(crate::controls::Action::Camera);
            rig.user_yaw += c.x * 1.8 * dt;
            rig.user_pitch = (rig.user_pitch - c.y * 0.9 * dt).clamp(-0.35, 0.45);
            let z = a.value(crate::controls::Action::Zoom);
            rig.user_zoom = (rig.user_zoom * (1.0 - z * 0.9 * dt)).clamp(0.6, 1.8);
        }
    }
    // A held pointer pins the camera, so a drag maps steadily onto the table.
    if g.active() {
        return;
    }
    let m = &s.m;
    let dt = time.delta_secs().min(0.1);
    if rig.orbit {
        // Menus: a slow turn over the whole table.
        let k = 1.0 - (-1.2 * dt).exp();
        rig.target = rig.target.lerp(Vec3::ZERO, k);
        rig.yaw += dt * 0.08;
        rig.pitch += (0.62 - rig.pitch) * k;
        rig.dist += (15.5 - rig.dist) * k;
        rig.ready = true;
        let (yaw, pitch, dist) = (rig.yaw, rig.pitch, rig.dist);
        *cam = Transform::from_translation(rig.target + Vec3::new(yaw.cos() * pitch.cos(), pitch.sin(), yaw.sin() * pitch.cos()) * dist).looking_at(rig.target, Vec3::Y);
        return;
    }
    let centroid = if m.layout.targets.is_empty() {
        Vec2::ZERO
    } else {
        let n = m.layout.targets.len() as f32;
        m.layout.targets.iter().fold(Vec2::ZERO, |a, t| a + Vec2::new(t.x as f32, t.z as f32)) / n
    };
    let (want_target, want_yaw, want_pitch, want_dist, rate) = match m.phase {
        Phase::Aim => {
            let (x, z) = shooter_spot(m, s.place_angle);
            let anchor = Vec2::new(x as f32, z as f32);
            let dir = (centroid - anchor).normalize_or(-anchor.normalize_or(Vec2::X));
            let aim = dir.y.atan2(dir.x);
            let t = anchor + dir * 1.8;
            (Vec3::new(t.x, 0.0, t.y), aim + std::f32::consts::PI, 0.62, 6.4, 3.5)
        }
        Phase::Rolling => {
            let shooter = view.shooters[m.current.min(1)].and_then(|e| marbles.get(e).ok()).map(|t| t.translation).unwrap_or(Vec3::ZERO);
            let t = shooter.with_y(0.0).lerp(Vec3::ZERO, 0.55);
            (t, rig.yaw, 0.9, 10.0, 1.6)
        }
        Phase::GameOver => (Vec3::ZERO, rig.yaw + dt * 0.12, 0.95, 13.5, 1.2),
    };
    if !rig.ready {
        rig.target = want_target;
        rig.yaw = want_yaw;
        rig.pitch = want_pitch;
        rig.dist = want_dist;
        rig.ready = true;
    }
    let k = 1.0 - (-rate * dt).exp();
    rig.target = rig.target.lerp(want_target, k);
    let mut dy = (want_yaw - rig.yaw) % std::f32::consts::TAU;
    if dy > std::f32::consts::PI {
        dy -= std::f32::consts::TAU;
    } else if dy < -std::f32::consts::PI {
        dy += std::f32::consts::TAU;
    }
    rig.yaw += dy * k;
    rig.pitch += (want_pitch - rig.pitch) * k;
    rig.dist += (want_dist - rig.dist) * k;
    let (yaw, pitch, dist) = (rig.yaw + rig.user_yaw, (rig.pitch + rig.user_pitch).clamp(0.2, 1.3), rig.dist * rig.user_zoom);
    let pos = rig.target + Vec3::new(yaw.cos() * pitch.cos(), pitch.sin(), yaw.sin() * pitch.cos()) * dist;
    *cam = Transform::from_translation(pos).looking_at(rig.target, Vec3::Y);
}


/// The bench scene: Ember, Nova and the Lava Lamp side by side, close up.
#[allow(clippy::too_many_arguments)]
fn build_closeup(
    mut commands: Commands,
    assets: Option<Res<SceneAssets>>,
    kit: Option<Res<MarbleKit>>,
    opts: Res<ViewOptions>,
    mut done: Local<bool>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut marble_mats: ResMut<Assets<MarbleMaterial>>,
    mut cams: Query<(&mut Transform, &mut Projection), With<MainCam>>,
) {
    let (Some(assets), Some(kit)) = (assets, kit) else { return };
    let Ok((mut tf, mut proj)) = cams.single_mut() else { return };
    if *done {
        return;
    }
    *done = true;
    let r = world::SHOOTER_RADIUS as f32;
    for (i, id) in crate::film::marbles().iter().enumerate() {
        let look = Look::for_id(id);
        spawn_marble(&mut commands, &kit, &mut marble_mats, &mut std_mats, &look, Vec2::new(-0.55 + 0.55 * i as f32, 0.0), r, 0.5, &assets.lit, assets.sky.clone(), assets.ground.clone(), opts.ink);
    }
    let target = Vec3::new(0.0, 0.17, 0.0);
    let (yaw, pitch, dist) = (std::f32::consts::FRAC_PI_2, 0.32f32, 2.1f32);
    *tf = Transform::from_translation(target + Vec3::new(yaw.cos() * pitch.cos(), pitch.sin(), yaw.sin() * pitch.cos()) * dist).looking_at(target, Vec3::Y);
    *proj = Projection::Perspective(PerspectiveProjection { fov: 30f32.to_radians(), near: 0.05, far: 400.0, ..default() });
}
