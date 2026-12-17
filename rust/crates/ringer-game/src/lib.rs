//! Ringer 3D, the Bevy app. Native (Steam) and wasm32 (web) share this library; `main.rs` only
//! parses the command line (native) or the page URL (web).
//!
//! For now it holds the rendering spike: `--scene field` (the Desk, the starting cross, the aim
//! camera) and `--scene closeup` (three marbles). `--out <dir>` renders offscreen, writes a PNG
//! and frame-time stats, and exits, so it runs on machines with no display.

pub mod field;
pub mod looks;
pub mod marble;

use std::time::Duration;

use bevy::{
    app::ScheduleRunnerPlugin,
    asset::embedded_asset,
    camera::{Hdr, RenderTarget},
    light::{CascadeShadowConfigBuilder, ShadowFilteringMethod},
    pbr::{DistanceFog, FogFalloff},
    post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter},
    prelude::*,
    render::{
        render_resource::{TextureFormat, TextureUsages},
        renderer::RenderAdapterInfo,
        view::{
            screenshot::{save_to_disk, Screenshot},
            Msaa, Tonemapping,
        },
    },
    window::ExitCondition,
};

use field::*;
use looks::*;
use marble::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneKind {
    Field,
    Closeup,
}

#[derive(Resource, Clone, Debug)]
pub struct Config {
    pub scene: SceneKind,
    /// Phenomenon clock for the capture (seconds); None = live.
    pub time: Option<f32>,
    /// Offscreen capture: directory for `<scene>-bevy-native.png` and stats.
    pub out: Option<String>,
    pub width: u32,
    pub height: u32,
    /// Frames to time after warm-up (offscreen only).
    pub bench_frames: u32,
    /// Frames to wait before timing (pipelines compile in the background).
    pub warm_frames: u64,
    pub asset_root: String,
    pub ink: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            scene: SceneKind::Field,
            time: Some(1.3),
            out: None,
            width: 1920,
            height: 1080,
            bench_frames: 600,
            warm_frames: 120,
            asset_root: "assets".into(),
            ink: true,
        }
    }
}

pub fn run(cfg: Config) {
    let mut app = App::new();
    let offscreen = cfg.out.is_some();
    let asset = AssetPlugin { file_path: cfg.asset_root.clone(), ..default() };
    if offscreen {
        app.add_plugins(
            DefaultPlugins
                .set(asset)
                .set(WindowPlugin { primary_window: None, exit_condition: ExitCondition::DontExit, ..default() })
                .disable::<bevy::winit::WinitPlugin>(),
        )
        .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO));
    } else {
        app.add_plugins(DefaultPlugins.set(asset).set(WindowPlugin {
            primary_window: Some(Window {
                title: "Ringer 3D".into(),
                canvas: Some("#bevy".into()),
                fit_canvas_to_parent: true,
                resolution: (cfg.width, cfg.height).into(),
                ..default()
            }),
            ..default()
        }));
    }
    embedded_asset!(app, "shaders/marble.wesl");
    app.add_plugins(MaterialPlugin::<MarbleMaterial>::default())
        .insert_resource(ClearColor(srgb(FOG)))
        .insert_resource(FxClock { t: cfg.time.unwrap_or(0.0), fixed: cfg.time.is_some() })
        .insert_resource(Stats::default())
        .insert_resource(cfg)
        .add_systems(Startup, load)
        .add_systems(Update, (build_when_ready, tick_clock, sync_marbles, capture_and_bench).chain())
        .run();
}

#[derive(Resource)]
struct Pending {
    sky_src: Handle<Image>,
    ground: Handle<Image>,
}

#[derive(Resource, Default)]
struct Stats {
    start: Option<f64>,
    built_at: Option<f64>,
    built_frame: u64,
    frame: u64,
    first_frames: Vec<f64>,
    last: f64,
    bench_start: Option<f64>,
    bench_n: u32,
    shot: bool,
    done: bool,
    target: Option<Handle<Image>>,
}

fn now_ms() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window().and_then(|w| w.performance()).map(|p| p.now()).unwrap_or(0.0)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::OnceLock;
        static T0: OnceLock<std::time::Instant> = OnceLock::new();
        T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
    }
}

fn load(mut commands: Commands, assets: Res<AssetServer>, mut images: ResMut<Assets<Image>>, mut stats: ResMut<Stats>, adapter: Option<Res<RenderAdapterInfo>>) {
    stats.start = Some(now_ms());
    if let Some(a) = adapter {
        info!("ringer: adapter {:?} backend {:?} driver {:?} {:?}", a.name, a.backend, a.driver, a.driver_info);
    }
    let t = now_ms();
    let ground = images.add(wood_texture(1024));
    info!("ringer: wood texture painted in {:.0} ms", now_ms() - t);
    commands.insert_resource(Pending { sky_src: assets.load("desk/sky.hdr"), ground });
}

fn tick_clock(time: Res<Time>, mut clock: ResMut<FxClock>) {
    if !clock.fixed {
        clock.t = time.elapsed_secs();
    }
}

/// The desk's light, in three.js units (exposure is matched on the camera).
fn lighting(sky_up: Vec3, sky_down: Vec3) -> MarbleLighting {
    let sun = Vec3::from_array(lin(SUN_COLOR));
    let hemi_sky = Vec3::from_array(lin(0xfff0d8));
    let hemi_ground = Vec3::from_array(lin(0x5a3c22));
    // three's HemisphereLight(0.5) through a Lambert BRDF.
    let hemi = 0.5 / std::f32::consts::PI;
    MarbleLighting {
        sun_dir: SUN_DIR.normalize(),
        sun_color: sun,
        sun_strength: SUN_INTENSITY,
        sky_up: sky_up + hemi_sky * hemi,
        sky_down: sky_down + hemi_ground * hemi,
        reflect: 1.15,
        // The toon ground takes the key at full band (no N.L falloff) plus the hemisphere.
        ground_light: sun * SUN_INTENSITY / std::f32::consts::PI + hemi_sky * hemi,
        ground_tile: WOOD_TILE,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_when_ready(
    mut commands: Commands,
    pending: Option<Res<Pending>>,
    cfg: Res<Config>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut marble_mats: ResMut<Assets<MarbleMaterial>>,
    mut stats: ResMut<Stats>,
) {
    let Some(pending) = pending else { return };
    let Some(src) = images.get(&pending.sky_src) else { return };
    let Some((sky_img, up, down)) = convert_sky(src) else {
        error!("ringer: sky.hdr is not Rgba32Float");
        commands.remove_resource::<Pending>();
        return;
    };
    let sky = images.add(sky_img);
    let ground = pending.ground.clone();
    commands.remove_resource::<Pending>();
    let lit = lighting(up, down);
    info!("ringer: sky mean radiance up {up:?} down {down:?}");

    // ---- field --------------------------------------------------------------------------
    commands.spawn((
        Mesh3d(meshes.add(ground_mesh(60.0, 128, 48, WOOD_TILE))),
        MeshMaterial3d(std_mats.add(StandardMaterial {
            base_color_texture: Some(ground.clone()),
            perceptual_roughness: 0.65,
            reflectance: 0.15,
            ..default()
        })),
    ));
    // The string ring: a loop of off-white cotton (arenaBuilder 'string').
    let string = Color::from(LinearRgba::from(srgb(0xf2ece0)) * 0.7);
    commands.spawn((
        Mesh3d(meshes.add(Torus::new(RING_RADIUS - 0.045, RING_RADIUS + 0.045).mesh().minor_resolution(8).major_resolution(320))),
        MeshMaterial3d(std_mats.add(StandardMaterial { base_color: string, perceptual_roughness: 0.9, reflectance: 0.1, ..default() })),
        Transform::from_xyz(0.0, 0.04, 0.0),
    ));
    // The tray rim at the edge of play.
    let bank: Vec<(f32, f32)> =
        [(-0.1, 0.0), (-0.1, 0.4), (0.05, 0.55), (0.55, 0.55), (0.7, 0.4), (0.7, 0.0)].iter().map(|&(dr, h)| (BOUNDARY + dr, h)).collect();
    commands.spawn((
        Mesh3d(meshes.add(lathe(&bank, 180))),
        MeshMaterial3d(std_mats.add(StandardMaterial { base_color: srgb(0x8a5634), perceptual_roughness: 0.6, reflectance: 0.2, ..default() })),
    ));
    let ink_bank: Vec<(f32, f32)> = bank.iter().map(|&(r, h)| (r + if r > BOUNDARY { 0.05 } else { -0.05 }, h + 0.03)).collect();
    commands.spawn((
        Mesh3d(meshes.add(lathe(&ink_bank, 180))),
        MeshMaterial3d(std_mats.add(StandardMaterial {
            base_color: srgb(INK),
            unlit: true,
            cull_mode: Some(bevy::render::render_resource::Face::Front),
            ..default()
        })),
        bevy::light::NotShadowCaster,
    ));
    // Window light. The toon ground takes the key at its full band, which a Lambert ground
    // only reaches at N.L = 1: double the illuminance at the desk's N.L of 0.5.
    commands.spawn((
        DirectionalLight { illuminance: SUN_INTENSITY * 2.0, color: srgb(SUN_COLOR), shadow_maps_enabled: true, ..default() },
        Transform::from_translation(SUN_DIR).looking_at(Vec3::ZERO, Vec3::Y),
        CascadeShadowConfigBuilder { num_cascades: 2, first_cascade_far_bound: 6.0, maximum_distance: 30.0, ..default() }.build(),
    ));

    // ---- marbles ------------------------------------------------------------------------
    let kit = make_kit(&mut meshes, &mut std_mats, &mut images);
    let mut put = |commands: &mut Commands, look: &Look, pos: Vec2, r: f32, seed: f64| {
        spawn_marble(commands, &kit, &mut marble_mats, &mut std_mats, look, pos, r, seed, &lit, sky.clone(), ground.clone(), cfg.ink);
    };
    let (cam_pos, target, fov) = match cfg.scene {
        SceneKind::Field => {
            // physics.ts startingLayout: one in the centre, three along each arm.
            let mut cross = vec![Vec2::ZERO];
            for (ax, az) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                for k in 1..=3 {
                    cross.push(Vec2::new(ax, az) * TARGET_SPACING * k as f32);
                }
            }
            for (t, p) in cross.iter().enumerate() {
                put(&mut commands, &MIB_LOOKS[(t * 5) % 8], *p, TARGET_RADIUS, 1.0 + t as f64);
            }
            let (cam_pos, target, anchor) = aim_camera();
            put(&mut commands, &EMBER, anchor, SHOOTER_RADIUS, 0.5);
            (cam_pos, target, 48.0f32)
        }
        SceneKind::Closeup => {
            put(&mut commands, &EMBER, Vec2::new(-0.55, 0.0), SHOOTER_RADIUS, 0.5);
            put(&mut commands, &NOVA, Vec2::new(0.0, 0.0), SHOOTER_RADIUS, 0.5);
            put(&mut commands, &LAVALAMP, Vec2::new(0.55, 0.0), SHOOTER_RADIUS, 0.5);
            let (cam_pos, target) = closeup_camera();
            (cam_pos, target, 30.0)
        }
    };
    commands.insert_resource(kit);

    // ---- camera -------------------------------------------------------------------------
    let mut cam = commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection { fov: fov.to_radians(), near: 0.05, far: 400.0, ..default() }),
        Transform::from_translation(cam_pos).looking_at(target, Vec3::Y),
        Hdr,
        Msaa::Sample4,
        Tonemapping::AcesFitted,
        // three's ACESFilmic scales by exposure / 0.6 before the fit: ev100 -1 gives 1/0.6.
        bevy::camera::Exposure { ev100: -1.0 },
        Bloom {
            intensity: 0.12,
            prefilter: BloomPrefilter { threshold: 0.96, threshold_softness: 0.1 },
            composite_mode: BloomCompositeMode::Additive,
            ..Bloom::NATURAL
        },
        DistanceFog { color: srgb(FOG), falloff: FogFalloff::Linear { start: 24.0, end: 46.0 }, ..default() },
        AmbientLight { color: srgb(0xfff0d8), brightness: 0.5 / std::f32::consts::PI, ..default() },
        ShadowFilteringMethod::Gaussian,
    ));
    if cfg.out.is_some() {
        let mut img = Image::new_target_texture(cfg.width, cfg.height, TextureFormat::Rgba8UnormSrgb, None);
        img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let h = images.add(img);
        cam.insert(RenderTarget::from(h.clone()));
        stats.target = Some(h);
    }
    let t = now_ms();
    stats.built_at = Some(t);
    stats.built_frame = stats.frame;
    stats.last = t;
    info!("ringer: scene {:?} built at {:.0} ms", cfg.scene, t - stats.start.unwrap_or(0.0));
}

/// GameView 'aim': over the shoulder, shooter in the lower third (pitch 0.62, dist 6.4,
/// target 1.8 ahead of the shooter, yaw = aim + pi). Returns camera, target, shooter spot.
pub fn aim_camera() -> (Vec3, Vec3, Vec2) {
    let place = 1.95f32;
    let rr = RING_RADIUS + SHOOTER_RADIUS + 0.02;
    let anchor = Vec2::new(place.cos(), place.sin()) * rr;
    let aim = place + std::f32::consts::PI;
    let target = anchor + Vec2::new(aim.cos(), aim.sin()) * 1.8;
    let (yaw, pitch, dist) = (aim + std::f32::consts::PI, 0.62f32, 6.4f32);
    let cam = Vec3::new(target.x + yaw.cos() * pitch.cos() * dist, pitch.sin() * dist, target.y + yaw.sin() * pitch.cos() * dist);
    (cam, Vec3::new(target.x, 0.0, target.y), anchor)
}

pub fn closeup_camera() -> (Vec3, Vec3) {
    let target = Vec3::new(0.0, 0.17, 0.0);
    let (yaw, pitch, dist) = (std::f32::consts::FRAC_PI_2, 0.32f32, 2.1f32);
    (target + Vec3::new(yaw.cos() * pitch.cos(), pitch.sin(), yaw.sin() * pitch.cos()) * dist, target)
}

fn capture_and_bench(mut commands: Commands, cfg: Res<Config>, mut stats: ResMut<Stats>, mut exit: MessageWriter<AppExit>) {
    stats.frame += 1;
    let Some(built) = stats.built_at else { return };
    let now = now_ms();
    let since = stats.frame - stats.built_frame;
    if stats.first_frames.len() < 12 {
        let dt = now - stats.last;
        stats.first_frames.push(dt);
        if stats.first_frames.len() == 12 {
            info!("ringer: first frames after build (ms): {:?}", stats.first_frames.iter().map(|v| v.round()).collect::<Vec<_>>());
            info!("ringer: start->build {:.0} ms, build->frame12 {:.0} ms", built - stats.start.unwrap_or(0.0), now - built);
        }
    }
    stats.last = now;
    // Warm up (pipelines compile in the background on native), then time a stretch of frames.
    let warm = cfg.warm_frames;
    if since == warm {
        stats.bench_start = Some(now);
        stats.bench_n = 0;
    } else if since > warm && !stats.done {
        stats.bench_n += 1;
        if stats.bench_n == cfg.bench_frames {
            let ms = (now - stats.bench_start.unwrap()) / stats.bench_n as f64;
            info!("ringer: {} frames, {:.3} ms/frame, {:.1} fps ({}x{})", stats.bench_n, ms, 1000.0 / ms, cfg.width, cfg.height);
            if let Some(out) = &cfg.out {
                let scene = if cfg.scene == SceneKind::Field { "field" } else { "closeup" };
                let _ = std::fs::write(
                    format!("{out}/{scene}-bevy-native-stats.txt"),
                    format!("frames {}\nms_per_frame {ms:.3}\nfps {:.1}\nsize {}x{}\nfirst_frames_ms {:?}\n", stats.bench_n, 1000.0 / ms, cfg.width, cfg.height, stats.first_frames),
                );
            }
            stats.done = true;
        }
    }
    // Offscreen: shoot once the bench is done (pipelines long ready), then leave.
    if let (Some(out), true) = (&cfg.out, stats.done) {
        if !stats.shot {
            stats.shot = true;
            let scene = if cfg.scene == SceneKind::Field { "field" } else { "closeup" };
            let path = format!("{out}/{scene}-bevy-native.png");
            let target = stats.target.clone().unwrap();
            commands.spawn(Screenshot::image(target)).observe(save_to_disk(path));
            stats.bench_start = Some(now);
        } else if now - stats.bench_start.unwrap() > 3000.0 {
            exit.write(AppExit::Success);
        }
    }
}
