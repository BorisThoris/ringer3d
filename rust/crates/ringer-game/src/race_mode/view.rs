//! The race as you see it: the course and world meshes (course.rs), sky dome, sun, the chase
//! camera (`State::chase_camera`, eased as RaceClient does), your marble in its look (the
//! analytic glass shader), translucent ghosts, spinning stars; positions interpolated between
//! the 60 Hz ticks.

use bevy::{
    asset::RenderAssetUsages,
    camera::Hdr,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    light::{CascadeShadowConfigBuilder, NotShadowCaster, NotShadowReceiver},
    pbr::{DistanceFog, FogFalloff},
    post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter},
    prelude::*,
    render::{
        render_resource::{Extent3d, Face, TextureDimension, TextureFormat},
        view::{Msaa, Tonemapping},
    },
};
use ringer_core::race::{Course, sim::R};

use super::core::{RacePhase, RaceRun, RaceSet};
use super::course::{self, CourseGeo};
use crate::marble::{FxClock, INK, Look, MarbleKit, MarbleLighting, MarbleMaterial, make_kit, uniform_for};

/// Everything race mode spawns (despawned when it closes).
#[derive(Component)]
pub struct RaceEntity;

/// The race's camera.
#[derive(Component)]
pub struct RaceCam;

/// Belongs to one run (respawned on "race again").
#[derive(Component)]
struct PerRun;

/// Your marble: its material's uniform follows this every frame (set here, not by
/// `marble::sync_marbles`, so the shader's sphere never trails the mesh at 100 studs/s).
#[derive(Component)]
pub struct RaceMarble {
    pub material: Handle<MarbleMaterial>,
    pub rot: Quat,
    pub ground_y: f32,
}

#[derive(Component)]
pub struct GhostView(pub usize);

#[derive(Component)]
pub struct StarView(pub usize);

#[derive(Component)]
struct SkyDome;

/// What the scene was built with.
#[derive(Resource)]
pub struct RaceScene {
    pub cam: Entity,
    generation: Option<u32>,
    kit: MarbleKit,
    sky: Handle<Image>,
    ground: Handle<Image>,
    lit: MarbleLighting,
    ink: Handle<StandardMaterial>,
    /// Chase-camera state.
    heading: Vec3,
    cam_pos: Vec3,
    cam_look: Vec3,
    snap: bool,
}

pub struct RaceViewPlugin;

impl Plugin for RaceViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (build_scene, per_run, follow, spin_stars).chain().in_set(RaceSet::View).in_set(RaceViewSet));
    }
}

/// The scene's own systems (the HUD runs after them).
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct RaceViewSet;

const SUN_DIR: Vec3 = Vec3::new(-0.42, 0.78, 0.46);

/// A small LDR equirect sky for the marble's reflections: deep blue overhead, pale at the
/// horizon, the green valley below, a warm sun.
fn sky_image() -> Image {
    let (w, h) = (128u32, 64u32);
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    let sun = SUN_DIR.normalize();
    for y in 0..h {
        let lat = std::f32::consts::FRAC_PI_2 - (y as f32 + 0.5) / h as f32 * std::f32::consts::PI;
        for x in 0..w {
            let lon = (x as f32 + 0.5) / w as f32 * std::f32::consts::TAU - std::f32::consts::PI;
            let d = Vec3::new(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin());
            let mut c = if lat > 0.0 {
                let t = (lat / 1.2).clamp(0.0, 1.0).powf(0.7);
                Vec3::new(0.86, 0.93, 1.0).lerp(Vec3::new(0.32, 0.55, 0.92), t)
            } else {
                let t = (-lat / 0.5).clamp(0.0, 1.0);
                Vec3::new(0.62, 0.74, 0.6).lerp(Vec3::new(0.3, 0.46, 0.24), t)
            };
            let s = d.dot(sun).max(0.0).powf(400.0);
            c = c.lerp(Vec3::new(1.0, 0.97, 0.88), s.min(1.0));
            for v in [c.x, c.y, c.z] {
                data.push((v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8);
            }
            data.push(255);
        }
    }
    let mut img = Image::new(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    img
}

/// What the glass shows of the track through itself: pale stripes.
fn ground_image() -> Image {
    let n = 32u32;
    let mut data = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for _x in 0..n {
            let c = if (y / 8) % 2 == 0 { [235u8, 240, 250] } else { [205, 220, 240] };
            data.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    let mut img = Image::new(Extent3d { width: n, height: n, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    img
}

/// A sky dome: a gradient sphere round the camera, unlit, no fog.
fn dome_mesh() -> Mesh {
    let mut m = Sphere::new(1.0).mesh().uv(32, 16);
    let pos: Vec<[f32; 3]> = match m.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) => p.clone(),
        _ => Vec::new(),
    };
    let cols: Vec<[f32; 4]> = pos
        .iter()
        .map(|p| {
            let y = p[1];
            let c = if y > 0.0 {
                Vec3::new(0.62, 0.8, 0.97).lerp(Vec3::new(0.16, 0.36, 0.78), (y / 0.8).clamp(0.0, 1.0).powf(0.8))
            } else {
                Vec3::new(0.62, 0.8, 0.97)
            };
            [c.x, c.y, c.z, 1.0]
        })
        .collect();
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, cols);
    m
}

/// Shadow cascades sized for a chase camera over studs (WebGL2 has one).
fn cascades() -> CascadeShadowConfigBuilder {
    if cfg!(feature = "webgl2") {
        CascadeShadowConfigBuilder { num_cascades: 1, minimum_distance: 1.0, maximum_distance: 160.0, ..default() }
    } else {
        CascadeShadowConfigBuilder { num_cascades: 2, minimum_distance: 1.0, first_cascade_far_bound: 70.0, maximum_distance: 320.0, ..default() }
    }
}

fn ink_color() -> Color {
    Color::srgb_u8((INK >> 16) as u8, (INK >> 8) as u8, INK as u8)
}

/// Render switches (all on by default); see `race_mode::run`.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RaceFx {
    pub shadows: bool,
    pub bloom: bool,
    pub msaa: bool,
    pub ink: bool,
    pub land: bool,
}

impl Default for RaceFx {
    fn default() -> Self {
        RaceFx { shadows: true, bloom: true, msaa: true, ink: true, land: true }
    }
}

impl RaceFx {
    pub fn parse(s: &str) -> Self {
        let off = |k: &str| s.split(',').any(|w| w.trim() == k);
        RaceFx { shadows: !off("noshadow"), bloom: !off("nobloom"), msaa: !off("nomsaa"), ink: !off("noink"), land: !off("noland") }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_scene(
    pixel: Option<Res<crate::pixel_view::PixelView>>,
    fx: Option<Res<RaceFx>>,
    mut commands: Commands,
    run: Option<Res<RaceRun>>,
    scene: Option<Res<RaceScene>>,
    old: Query<Entity, With<RaceEntity>>,
    cfg: Option<Res<crate::Config>>,
    stats: Option<ResMut<crate::Stats>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    match (&run, &scene) {
        (None, Some(_)) => {
            for e in &old {
                commands.entity(e).despawn();
            }
            commands.remove_resource::<RaceScene>();
            return;
        }
        (Some(_), None) => {}
        _ => return,
    }
    let t0 = crate::now_ms();
    let mut cg = CourseGeo::default();
    course::build_course(&mut cg);
    let t1 = crate::now_ms();
    course::build_world(&mut cg);
    let t2 = crate::now_ms();
    info!(
        "ringer: race course {} tris ({} ink, {} glow), world {} tris, {} water, {} cloud; built in {:.0} + {:.0} ms",
        cg.track.tris(),
        cg.ink.tris(),
        cg.glow.tris(),
        cg.land.tris(),
        cg.water.tris(),
        cg.clouds.tris(),
        t1 - t0,
        t2 - t1
    );
    // The table's pixel-art detail (with mips: the mountains are seen from far off), under the
    // course's vertex colours.
    let detail = images.add(crate::arena_look::pixel_detail_mipped());
    let lit_mat = mats.add(StandardMaterial { base_color: Color::WHITE, base_color_texture: Some(detail.clone()), perceptual_roughness: 0.82, reflectance: 0.12, ..default() });
    let land_mat = mats.add(StandardMaterial { base_color: Color::WHITE, base_color_texture: Some(detail), perceptual_roughness: 0.95, reflectance: 0.04, ..default() });
    let ink = mats.add(StandardMaterial { base_color: ink_color(), unlit: true, cull_mode: Some(Face::Front), ..default() });
    let glow = mats.add(StandardMaterial { base_color: Color::linear_rgb(2.2, 2.2, 2.2), unlit: true, ..default() });
    let water = mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.15, reflectance: 0.4, alpha_mode: AlphaMode::Blend, cull_mode: None, ..default() });
    let clouds = mats.add(StandardMaterial { base_color: Color::linear_rgb(1.15, 1.15, 1.2), unlit: true, ..default() });
    let fx = fx.map(|f| *f).unwrap_or_default();
    let CourseGeo { track, ink: ink_geo, glow: glow_geo, land, water: water_geo, clouds: cloud_geo, labels } = cg;
    super::signs::spawn_labels(&mut commands, &labels, &mut meshes, &mut mats, &mut images);
    commands.spawn((Mesh3d(meshes.add(track.mesh())), MeshMaterial3d(lit_mat), RaceEntity));
    if fx.ink {
        commands.spawn((Mesh3d(meshes.add(ink_geo.mesh())), MeshMaterial3d(ink.clone()), NotShadowCaster, RaceEntity));
    }
    commands.spawn((Mesh3d(meshes.add(glow_geo.mesh())), MeshMaterial3d(glow), NotShadowCaster, RaceEntity));
    if fx.land {
        commands.spawn((Mesh3d(meshes.add(land.mesh())), MeshMaterial3d(land_mat), RaceEntity));
    }
    commands.spawn((Mesh3d(meshes.add(water_geo.mesh())), MeshMaterial3d(water), NotShadowCaster, NotShadowReceiver, RaceEntity));
    commands.spawn((Mesh3d(meshes.add(cloud_geo.mesh())), MeshMaterial3d(clouds), NotShadowCaster, NotShadowReceiver, RaceEntity));
    let dome = mats.add(StandardMaterial { base_color: Color::WHITE, unlit: true, fog_enabled: false, cull_mode: None, ..default() });
    commands.spawn((Mesh3d(meshes.add(dome_mesh())), MeshMaterial3d(dome), Transform::from_scale(Vec3::splat(9000.0)), NotShadowCaster, NotShadowReceiver, SkyDome, RaceEntity));

    // The sun.
    let sun_col = Vec3::new(1.0, 0.95, 0.85);
    commands.spawn((
        DirectionalLight { illuminance: 4.2, color: Color::linear_rgb(sun_col.x, sun_col.y, sun_col.z), shadow_maps_enabled: fx.shadows, ..default() },
        Transform::from_translation(SUN_DIR).looking_at(Vec3::ZERO, Vec3::Y),
        cascades().build(),
        RaceEntity,
    ));
    let horizon = Color::linear_rgb(0.62, 0.8, 0.97);
    let start = run.as_ref().map(|r| r.cur).unwrap_or(Vec3::ZERO);
    let mut cam = commands.spawn((
        Camera3d::default(),
        RaceCam,
        RaceEntity,
        Projection::Perspective(PerspectiveProjection { fov: 70f32.to_radians(), near: 0.3, far: 14000.0, ..default() }),
        Transform::from_translation(start + Vec3::new(-20.0, 9.0, 0.0)).looking_at(start, Vec3::Y),
        Hdr,
        if fx.msaa { Msaa::Sample4 } else { Msaa::Off },
        Tonemapping::AcesFitted,
        bevy::camera::Exposure { ev100: -1.0 },
        DistanceFog { color: horizon, falloff: FogFalloff::Linear { start: 900.0, end: 6000.0 }, ..default() },
        AmbientLight { color: Color::srgb(0.75, 0.85, 1.0), brightness: 0.32, ..default() },
    ));
    if let (Some(cfg), Some(mut stats)) = (cfg, stats) {
        let _ = &cfg;
        let t = crate::now_ms();
        stats.built_at = Some(t);
        stats.built_frame = stats.frame;
        stats.last = t;
    }
    if let Some(p) = pixel.as_ref() {
        cam.insert(p.target());
    }
    if fx.bloom {
        cam.insert(Bloom { intensity: 0.1, prefilter: BloomPrefilter { threshold: 1.1, threshold_softness: 0.2 }, composite_mode: BloomCompositeMode::Additive, ..Bloom::NATURAL });
    }
    let cam = cam.id();
    commands.insert_resource(ClearColor(horizon));

    let sky = images.add(sky_image());
    let ground = images.add(ground_image());
    let sun = Vec3::new(1.0, 0.95, 0.85);
    let lit = MarbleLighting {
        sun_dir: SUN_DIR.normalize(),
        sun_color: sun,
        sun_strength: 2.1,
        sky_up: Vec3::new(0.62, 0.76, 1.0),
        sky_down: Vec3::new(0.34, 0.4, 0.3),
        reflect: 1.15,
        ground_light: sun * 2.1 / std::f32::consts::PI + Vec3::new(0.6, 0.7, 0.9) * 0.16,
        ground_tile: 16.0,
    };
    let kit = make_kit(&mut meshes, &mut mats, &mut images);
    commands.insert_resource(RaceScene { cam, generation: None, kit, sky, ground, lit, ink, heading: Vec3::X, cam_pos: Vec3::ZERO, cam_look: Vec3::ZERO, snap: true });
}

/// Spawn a run's marble, ghosts and stars (again on "race again").
#[allow(clippy::too_many_arguments)]
fn per_run(
    mut commands: Commands,
    run: Option<Res<RaceRun>>,
    scene: Option<ResMut<RaceScene>>,
    old: Query<Entity, With<PerRun>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut marble_mats: ResMut<Assets<MarbleMaterial>>,
) {
    let (Some(run), Some(mut scene)) = (run, scene) else { return };
    if scene.generation == Some(run.generation) {
        return;
    }
    scene.generation = Some(run.generation);
    scene.snap = true;
    for e in &old {
        commands.entity(e).despawn();
    }
    let r = R as f32;
    // Your marble: the glass shader in your look, an ink line round it.
    let look = Look::for_id(&run.setup.marble);
    let u = uniform_for(&look, r, 0.5, &scene.lit);
    let material = marble_mats.add(MarbleMaterial { u, sky: scene.sky.clone(), ground: scene.ground.clone() });
    commands
        .spawn((Transform::from_translation(run.cur), Visibility::default(), RaceMarble { material: material.clone(), rot: Quat::IDENTITY, ground_y: run.cur.y - r }, crate::breakables::BreakPusher { radius: r }, PerRun, RaceEntity))
        .with_children(|p| {
            p.spawn((Mesh3d(scene.kit.proxy.clone()), MeshMaterial3d(material), Transform::from_scale(Vec3::splat(r))));
            p.spawn((Mesh3d(scene.kit.hull.clone()), MeshMaterial3d(scene.kit.ink.clone()), Transform::from_scale(Vec3::splat(r * 1.14)), NotShadowCaster));
        });
    // Ghosts: see-through, in their marble's colour.
    for (i, g) in run.ghosts.iter().enumerate() {
        let col = Look::for_id(&g.marble).ui;
        let c = Color::srgb_u8((col >> 16) as u8, (col >> 8) as u8, col as u8);
        let body = mats.add(StandardMaterial { base_color: c.with_alpha(GHOST_ALPHA), perceptual_roughness: 0.2, reflectance: 0.5, alpha_mode: AlphaMode::Blend, ..default() });
        let line = mats.add(StandardMaterial { base_color: ink_color().with_alpha(GHOST_LINE_ALPHA), unlit: true, alpha_mode: AlphaMode::Blend, cull_mode: Some(Face::Front), ..default() });
        commands
            .spawn((Transform::from_translation(g.cur), Visibility::default(), GhostView(i), GhostMats { body: body.clone(), line: line.clone(), fade: 1.0 }, PerRun, RaceEntity))
            .with_children(|p| {
                p.spawn((Mesh3d(scene.kit.hull.clone()), MeshMaterial3d(body), Transform::from_scale(Vec3::splat(r)), NotShadowCaster));
                p.spawn((Mesh3d(scene.kit.hull.clone()), MeshMaterial3d(line), Transform::from_scale(Vec3::splat(r * 1.12)), NotShadowCaster));
            });
    }
    // Stars on the learnable lines.
    let star = meshes.add(course::star_mesh(2.2, 0.7));
    let gold = mats.add(StandardMaterial { base_color: Color::linear_rgb(1.6, 1.05, 0.2), unlit: true, ..default() });
    for (i, s) in Course::get().stars.iter().enumerate() {
        let p = Vec3::new(s.x as f32, s.y as f32 + 0.6, s.z as f32);
        commands
            .spawn((Mesh3d(star.clone()), MeshMaterial3d(gold.clone()), Transform::from_translation(p), StarView(i), NotShadowCaster, PerRun, RaceEntity))
            .with_children(|c| {
                c.spawn((Mesh3d(star.clone()), MeshMaterial3d(scene.ink.clone()), Transform::from_scale(Vec3::splat(1.2)), NotShadowCaster));
            });
    }
}

const GHOST_ALPHA: f32 = 0.42;
const GHOST_LINE_ALPHA: f32 = 0.35;
/// A ghost between the chase camera and your marble fills the view (at the start the ghosts sit
/// on your spot; a slower one drops back past the camera). Its distance from the camera as a
/// share of your marble's: at `GHOST_GONE` or nearer it is gone, from there to `GHOST_CLEAR` it
/// fades in, level with you or ahead it is solid. (The camera's distance grows with speed, so a
/// share, not studs.)
pub const GHOST_GONE: f32 = 0.5;
pub const GHOST_CLEAR: f32 = 0.85;

/// A ghost's opacity factor: `share` = its distance from the camera / your marble's.
pub fn ghost_fade(share: f32) -> f32 {
    let k = ((share - GHOST_GONE) / (GHOST_CLEAR - GHOST_GONE)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// A ghost's materials (its own pair) and the fade they were last set to.
#[derive(Component)]
pub struct GhostMats {
    body: Handle<StandardMaterial>,
    line: Handle<StandardMaterial>,
    fade: f32,
}

/// Marble, ghosts and camera follow the run (interpolated between ticks).
#[allow(clippy::type_complexity)]
fn follow(
    run: Option<Res<RaceRun>>,
    scene: Option<ResMut<RaceScene>>,
    time: Res<Time>,
    clock: Option<Res<FxClock>>,
    mut marble: Query<(&mut Transform, &mut RaceMarble), (Without<GhostView>, Without<RaceCam>, Without<SkyDome>)>,
    mut ghosts: Query<(&GhostView, &mut Transform, &mut Visibility, Option<&mut GhostMats>), (Without<RaceMarble>, Without<RaceCam>, Without<SkyDome>)>,
    mut cams: Query<(&mut Transform, &mut Projection), (With<RaceCam>, Without<SkyDome>)>,
    mut dome: Query<&mut Transform, (With<SkyDome>, Without<RaceCam>, Without<RaceMarble>, Without<GhostView>)>,
    mut marble_mats: ResMut<Assets<MarbleMaterial>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
) {
    let (Some(run), Some(mut scene)) = (run, scene) else { return };
    // Last frame's camera (it moves a little a frame): enough to fade a ghost in its face.
    let cam_at = cams.iter().next().map(|(t, _)| t.translation);
    let dt = time.delta_secs().min(0.1);
    let alpha = run.alpha();
    let pos = run.render_pos();
    let vel = (run.cur - run.prev) / ringer_core::race::sim::DT as f32;
    let horiz = Vec3::new(vel.x, 0.0, vel.z);
    if horiz.length() > 2.0 && !run.paused {
        scene.heading = scene.heading.lerp(horiz.normalize(), (dt * 4.0).min(1.0)).normalize_or(Vec3::X);
    }
    if scene.snap {
        let f = run.st.pose().forward;
        let h = Vec3::new(f[0] as f32, 0.0, f[2] as f32);
        scene.heading = h.normalize_or(Vec3::X);
    }
    if let Ok((mut tf, mut m)) = marble.single_mut() {
        if horiz.length() > 2.0 && !run.paused {
            let axis = Vec3::Y.cross(horiz.normalize());
            m.rot = (Quat::from_axis_angle(axis, vel.length() * dt / R as f32) * m.rot).normalize();
        }
        if !run.st.air {
            m.ground_y = pos.y - R as f32;
        }
        tf.translation = pos;
        tf.rotation = m.rot;
        if let Some(mut mat) = marble_mats.get_mut(&m.material) {
            let rm = Mat3::from_quat(m.rot);
            let u = &mut mat.u;
            u.center = pos.extend(R as f32);
            u.rot_x = rm.x_axis.extend(0.0);
            u.rot_y = rm.y_axis.extend(0.0);
            u.rot_z = rm.z_axis.extend(0.0);
            u.ground_light.w = m.ground_y;
            u.shape.w = clock.map(|c| c.t).unwrap_or(0.0);
        }
    }
    for (gv, mut tf, mut vis, gm) in &mut ghosts {
        let Some(g) = run.ghosts.get(gv.0) else { continue };
        tf.translation = g.prev.lerp(g.cur, alpha) + g.offset;
        let fade = cam_at.map(|c| ghost_fade(c.distance(tf.translation) / c.distance(pos).max(1.0))).unwrap_or(1.0);
        let want = if g.p.st.finished || fade <= 0.01 { Visibility::Hidden } else { Visibility::Inherited };
        if *vis != want {
            *vis = want;
        }
        if let Some(mut gm) = gm {
            if (gm.fade - fade).abs() > 0.02 {
                gm.fade = fade;
                if let Some(mut m) = std_mats.get_mut(&gm.body) {
                    m.base_color = m.base_color.with_alpha(GHOST_ALPHA * fade);
                }
                if let Some(mut m) = std_mats.get_mut(&gm.line) {
                    m.base_color = m.base_color.with_alpha(GHOST_LINE_ALPHA * fade);
                }
            }
        }
    }
    // The chase camera: behind and above, wider and further back with speed.
    let Ok((mut cam, mut proj)) = cams.single_mut() else { return };
    let p = [pos.x as f64, pos.y as f64, pos.z as f64];
    let hd = scene.heading;
    let c = run.st.chase_camera(p, [hd.x as f64, hd.y as f64, hd.z as f64]);
    let mut want_pos = Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32);
    // On the start deck the track behind the marble runs out (chase_camera clamps to s = 0 and
    // sits on the marble): pull back straight along the heading instead, as in the air.
    let back = 18.0 + run.st.speed() as f32 * 0.06;
    if run.st.path == ringer_core::race::PathId::Main && !run.st.air && (run.st.s as f32) < back {
        let lift = 7.0 + run.st.speed() as f32 * 0.02;
        want_pos = pos - hd * back + Vec3::Y * lift;
    }
    let want_look = pos + hd * 14.0 + Vec3::Y * 2.0;
    let k = if scene.snap || run.events.contains(&ringer_core::race::Event::Respawn) { 1.0 } else { (dt * 8.0).min(1.0) };
    scene.snap = false;
    if !run.paused || k >= 1.0 {
        scene.cam_pos = scene.cam_pos.lerp(want_pos, k);
        scene.cam_look = scene.cam_look.lerp(want_look, k);
    }
    *cam = Transform::from_translation(scene.cam_pos).looking_at(scene.cam_look, Vec3::Y);
    let spd = run.st.speed() as f32;
    if let Projection::Perspective(pp) = &mut *proj {
        let fov = (70.0 + (spd * 0.15).min(25.0)).to_radians();
        pp.fov += (fov - pp.fov) * (dt * 4.0).min(1.0);
    }
    if let Ok(mut d) = dome.single_mut() {
        d.translation = scene.cam_pos;
    }
    let _ = run.phase == RacePhase::Racing;
}

fn spin_stars(run: Option<Res<RaceRun>>, time: Res<Time>, mut stars: Query<(&StarView, &mut Transform, &mut Visibility)>) {
    let Some(run) = run else { return };
    let t = time.elapsed_secs();
    for (s, mut tf, mut vis) in &mut stars {
        let got = run.st.stars.get(s.0).copied().unwrap_or(false);
        let want = if got { Visibility::Hidden } else { Visibility::Inherited };
        if *vis != want {
            *vis = want;
        }
        tf.rotation = Quat::from_rotation_y(t * 2.2 + s.0 as f32 * 0.7);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ghost_in_the_camera_face_fades_out() {
        assert_eq!(ghost_fade(0.0), 0.0);
        assert_eq!(ghost_fade(GHOST_GONE), 0.0);
        assert!(ghost_fade((GHOST_GONE + GHOST_CLEAR) * 0.5) > 0.3 && ghost_fade((GHOST_GONE + GHOST_CLEAR) * 0.5) < 0.7);
        assert_eq!(ghost_fade(GHOST_CLEAR), 1.0);
        // Level with your marble, or ahead: solid.
        assert_eq!(ghost_fade(1.0), 1.0);
        assert_eq!(ghost_fade(3.0), 1.0);
        // The 2026-12-18 shot: a ghost at ~11 studs, your marble at ~25 (98 studs/s): gone.
        assert_eq!(ghost_fade(11.0 / 25.0), 0.0);
    }
}
