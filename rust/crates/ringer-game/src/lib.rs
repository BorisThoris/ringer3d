//! Ringer 3D, the Bevy app. Native (Steam) and wasm32 (web) share this library; `main.rs` only
//! parses the command line (native) or the page URL (web).
//!
//! `--scene match` (default): one match on the Desk against a Casual bot. Rules, shots, the
//! field and the bot are ringer-core's (session.rs); this crate schedules, draws and reads
//! input. `--autoplay` plays the person's side with injected input events, takes screenshots
//! and checks the result against ringer-core run directly; with `--out DIR` it renders
//! offscreen (no window) and exits when done.
//! `--scene closeup` is the render bench from the spike: three marbles, timed, one PNG.
//! A plain run (no `--autoplay`, no `--out`) is the game shell: menus (screens/), the Tower,
//! settings saved under the OS data dir (or `--data DIR`, `--data mem`), sound. `--tour --out
//! DIR` walks the shell offscreen and screenshots each screen (tour.rs). `--audio-out FILE`
//! records the game's sounds to a WAV instead of playing them.

pub mod arena_look;
pub mod field_paint;
pub mod art;
pub mod audio;
pub mod autoplay;
pub mod breakables;
pub mod collection;
pub mod controls;
pub mod field;
pub mod font_cover;
pub mod hooks;
pub mod hud;
pub mod kit_model;
pub mod input;
pub mod marble;
pub mod online;
pub mod outcome;
pub mod persist;
pub mod photo;
pub mod piece_look;
pub mod pixel_view;
pub mod platform;
pub mod race_mode;
pub mod scene_ready;
pub mod screens;
pub mod session;
pub mod skin;
pub mod film;
pub mod tour;
pub mod tower;
pub mod ui;
pub mod view;

use std::time::Duration;

use bevy::{
    app::ScheduleRunnerPlugin,
    asset::embedded_asset,
    camera::RenderTarget,
    ecs::system::EntityCommands,
    prelude::*,
    render::{
        RenderPlugin,
        render_resource::{TextureFormat, TextureUsages},
        renderer::RenderAdapterInfo,
        settings::{Backends, RenderCreation, WgpuSettings},
        view::screenshot::{Screenshot, save_to_disk},
    },
    window::ExitCondition,
};

use marble::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneKind {
    Match,
    Closeup,
}

#[derive(Resource, Clone, Debug)]
pub struct Config {
    pub scene: SceneKind,
    /// Phenomenon clock (seconds); None = live.
    pub time: Option<f32>,
    /// Offscreen: directory for PNGs and stats; no window.
    pub out: Option<String>,
    pub width: u32,
    pub height: u32,
    /// Close-up bench: frames to time after warm-up.
    pub bench_frames: u32,
    pub warm_frames: u64,
    pub asset_root: String,
    pub ink: bool,
    /// Play the person's side with injected input (match scene).
    pub autoplay: bool,
    pub seed: u32,
    /// Where saves go: a directory, "mem", or None (the OS data dir; memory in automated runs).
    pub data: Option<String>,
    /// Walk the shell offscreen and screenshot each screen (needs `out`).
    pub tour: bool,
    /// Record the game's sounds into this WAV (native) instead of playing them.
    pub audio_out: Option<String>,
    /// Play sound on the output device (only ever in a normal, windowed run).
    pub audio: bool,
    /// With `tour`: walk the hooks screens instead (`--mode hooks`, hooks/tour.rs).
    pub hooks_tour: bool,
}

impl Config {
    /// Scripted or offscreen: no output device, memory saves unless `--data` says otherwise.
    pub fn automated(&self) -> bool {
        self.autoplay || self.out.is_some() || self.tour
    }
    /// The menus and screens (a normal run, or the tour).
    pub fn shell(&self) -> bool {
        self.scene == SceneKind::Match && (self.tour || !self.automated())
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            scene: SceneKind::Match,
            time: None,
            out: None,
            width: 1280,
            height: 720,
            bench_frames: 600,
            warm_frames: 120,
            asset_root: "assets".into(),
            ink: true,
            autoplay: false,
            seed: 7,
            data: None,
            tour: false,
            audio_out: None,
            audio: true,
            hooks_tour: false,
        }
    }
}

/// Vulkan on Windows (DX12 compiled the marble shader for 90 s on first use); WGPU_BACKEND
/// still overrides. Elsewhere Bevy's default (GL on the WebGL2 build, all natively).
fn wgpu_settings() -> WgpuSettings {
    let mut s = WgpuSettings::default();
    if cfg!(target_os = "windows") {
        s.backends = Some(Backends::from_env().unwrap_or(Backends::VULKAN));
    }
    dxc_next_to_exe(&mut s);
    s
}

/// DX12 compiles shaders with DXC when `dxcompiler.dll` (and `dxil.dll`) ship beside the exe:
/// about 10 s for the first pipelines instead of two minutes with FXC. Bevy only looks in the
/// working directory, which a launcher may not set to the install folder. WGPU_DX12_COMPILER
/// still overrides.
pub(crate) fn dxc_next_to_exe(s: &mut WgpuSettings) {
    if !cfg!(target_os = "windows") || std::env::var_os("WGPU_DX12_COMPILER").is_some() {
        return;
    }
    let dll = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("dxcompiler.dll"))).filter(|p| p.is_file());
    if let Some(dll) = dll {
        // Before LogPlugin exists, so stderr: the tours grep for this line.
        eprintln!("ringer: dx12 shader compiler: DXC {}", dll.display());
        s.dx12_shader_compiler = bevy::render::settings::Dx12Compiler::DynamicDxc { dxc_path: dll.to_string_lossy().into_owned() };
    }
}

pub fn run(cfg: Config) -> AppExit {
    let mut app = App::new();
    let offscreen = cfg.out.is_some();
    let asset = AssetPlugin { file_path: cfg.asset_root.clone(), ..default() };
    let render = RenderPlugin { render_creation: RenderCreation::Automatic(Box::new(wgpu_settings())), ..default() };
    if offscreen {
        app.add_plugins(
            DefaultPlugins
                .set(asset)
                .set(render)
                .set(WindowPlugin { primary_window: None, exit_condition: ExitCondition::DontExit, ..default() })
                .disable::<bevy::winit::WinitPlugin>()
                .disable::<bevy::audio::AudioPlugin>(),
        )
        .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO));
    } else {
        let mut plugins = DefaultPlugins.set(asset).set(render).set(WindowPlugin {
            primary_window: Some(Window {
                title: "Ringer 3D".into(),
                canvas: Some("#bevy".into()),
                fit_canvas_to_parent: true,
                prevent_default_event_handling: true,
                resolution: (cfg.width, cfg.height).into(),
                ..default()
            }),
            ..default()
        });
        // Bevy's AudioPlugin opens the output device: never in automated runs.
        if cfg.automated() || !cfg.audio {
            plugins = plugins.disable::<bevy::audio::AudioPlugin>();
        }
        app.add_plugins(plugins);
    }
    let play_audio = !offscreen && !cfg.automated() && cfg.audio;
    embedded_asset!(app, "shaders/marble.wesl");
    let setup = session::MatchSetup { seed: cfg.seed, ..default() };
    app.add_plugins(MaterialPlugin::<MarbleMaterial>::default())
        .add_plugins(session::SessionPlugin { setup })
        .add_plugins(pixel_view::PixelViewPlugin)
        .add_plugins(view::ViewPlugin { ink: cfg.ink, closeup: cfg.scene == SceneKind::Closeup })
        .insert_resource(FxClock { t: cfg.time.unwrap_or(0.0), fixed: cfg.time.is_some() })
        .insert_resource(Stats::default())
        .add_systems(Startup, log_adapter)
        .add_systems(Update, tick_clock.after(session::SessionSet))
        .add_plugins(marble::MarbleSyncPlugin)
        .add_systems(Last, count_frames);
    match cfg.scene {
        SceneKind::Match => {
            // Saves first: the platform layer keeps whatever store is already there.
            app.insert_resource(platform::Saves::new(persist::store_for(cfg.data.as_deref(), cfg.automated())))
                .add_plugins((persist::PersistPlugin, input::GameInputPlugin, hud::HudPlugin))
                .add_plugins(audio::GameAudioPlugin { play: play_audio, record: cfg.audio_out.clone() });
            // Steam (or none), the economy and its screens, online play.
            app.add_plugins(platform::GamePlatformPlugins { shell: cfg.shell() });
            app.add_plugins(breakables::BreakablesPlugin);
            // Pad, keyboard and Steam Input actions, focus navigation, glyphs, rumble, Deck.
            app.add_plugins(controls::ControlsPlugin);
            // The skin draws every surface (menus, HUD, collection, lobby), shell or not.
            app.add_plugins(skin::SkinPlugin);
            // No turn before the table can be seen (the shell folds this into its own pause).
            app.add_plugins(scene_ready::SceneReadyPlugin { hold_session: !cfg.shell() });
            if cfg.shell() {
                app.add_plugins((ui::UiKitPlugin, screens::ShellPlugin));
                if cfg.tour && cfg.hooks_tour {
                    app.add_plugins(hooks::tour::HooksTourPlugin);
                } else if cfg.tour {
                    if let Some(style) = controls::padtour::wanted() {
                        app.add_plugins(controls::padtour::PadTourPlugin { style });
                    } else {
                        app.add_plugins(tour::TourPlugin);
                    }
                }
            } else if cfg.autoplay || offscreen {
                app.add_plugins(autoplay::AutoplayPlugin);
            }
            // Levels, profile, toasts, mascot, coach, replay check, stats, juice (hooks/).
            app.add_plugins((hooks::HooksPlugin { shell: cfg.shell() }, photo::PhotoPlugin));
        }
        SceneKind::Closeup => {
            if let Some(n) = film::var("RINGER_FILM_SPIN").and_then(|v| v.parse().ok()) {
                app.add_plugins(film::SpinPlugin { frames: n });
            } else {
                app.add_systems(Update, bench);
            }
        }
    }
    outcome::finish(app.insert_resource(cfg).run())
}

#[derive(Resource, Default)]
pub struct Stats {
    pub start: Option<f64>,
    pub built_at: Option<f64>,
    pub built_frame: u64,
    pub frame: u64,
    pub first_frames: Vec<f64>,
    pub last: f64,
    pub bench_start: Option<f64>,
    pub bench_n: u32,
    pub shot: bool,
    pub done: bool,
    /// The offscreen render target.
    pub target: Option<Handle<Image>>,
}

pub fn now_ms() -> f64 {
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

pub(crate) fn log_adapter(adapter: Option<Res<RenderAdapterInfo>>, mut stats: ResMut<Stats>, cfg: Res<Config>, mut exit: MessageWriter<AppExit>) {
    stats.start = Some(now_ms());
    if let Some(a) = adapter {
        info!("ringer: adapter {:?} backend {:?} driver {:?} {:?}", a.name, a.backend, a.driver, a.driver_info);
        if cfg.out.is_some() {
            check_render_adapter(&a, &mut exit);
        }
    }
}

/// Offscreen render runs (`--out`: tours, shots, autoplay) fail closed on the wrong adapter: a
/// software rasteriser (lavapipe/llvmpipe, softpipe, swrast, SwiftShader, WARP, any CPU device)
/// is refused unless `RINGER_ALLOW_SOFTWARE=1`, and the adapter's name must contain
/// `RINGER_REQUIRE_ADAPTER` (default "RTX 3090", the render machine; set it empty to take any
/// hardware GPU). The app exits with an error instead of rendering on the CPU.
pub fn check_render_adapter(a: &RenderAdapterInfo, exit: &mut MessageWriter<AppExit>) {
    let env = |k: &str| std::env::var(k).ok();
    let name = format!("{} {} {}", a.name, a.driver, a.driver_info).to_lowercase();
    let soft = format!("{:?}", a.device_type) == "Cpu"
        || ["llvmpipe", "lavapipe", "softpipe", "swrast", "swiftshader", "warp", "basic render"].iter().any(|s| name.contains(s));
    let want = env("RINGER_REQUIRE_ADAPTER").unwrap_or_else(|| "RTX 3090".into());
    let allow_soft = env("RINGER_ALLOW_SOFTWARE").is_some_and(|v| v == "1");
    let why = if soft && !allow_soft {
        Some("a software renderer (set RINGER_ALLOW_SOFTWARE=1 to allow it)".to_string())
    } else if !soft && !want.is_empty() && !a.name.to_lowercase().contains(&want.to_lowercase()) {
        Some(format!("not the required GPU {want:?} (RINGER_REQUIRE_ADAPTER)"))
    } else {
        None
    };
    if let Some(why) = why {
        error!("ringer: refusing to render offscreen on {:?}: {why}", a.name);
        outcome::note_failure("render adapter refused");
        exit.write(AppExit::error());
    }
}

/// Offscreen runs draw into an image the screenshots read back.
pub fn attach_offscreen_target(cam: &mut EntityCommands, cfg: &Config, images: &mut Assets<Image>, stats: &mut Stats) {
    if cfg.out.is_none() {
        return;
    }
    let mut img = Image::new_target_texture(cfg.width, cfg.height, TextureFormat::Rgba8UnormSrgb, None);
    img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let h = images.add(img);
    cam.insert(RenderTarget::from(h.clone()));
    stats.target = Some(h);
}

fn tick_clock(time: Res<Time>, mut clock: ResMut<FxClock>) {
    if !clock.fixed {
        clock.t = time.elapsed_secs();
    }
}

fn count_frames(mut stats: ResMut<Stats>) {
    stats.frame += 1;
    let Some(built) = stats.built_at else { return };
    if stats.first_frames.len() < 12 {
        let now = now_ms();
        let dt = now - stats.last;
        stats.last = now;
        stats.first_frames.push(dt);
        if stats.first_frames.len() == 12 {
            info!("ringer: first frames after build (ms): {:?}", stats.first_frames.iter().map(|v| v.round()).collect::<Vec<_>>());
            info!("ringer: start->build {:.0} ms, build->frame12 {:.0} ms", built - stats.start.unwrap_or(0.0), now - built);
        }
    }
}

/// The close-up bench: warm up, time a stretch of frames, write a PNG (offscreen), exit.
fn bench(mut commands: Commands, cfg: Res<Config>, mut stats: ResMut<Stats>, mut exit: MessageWriter<AppExit>) {
    if stats.built_at.is_none() {
        return;
    }
    let now = now_ms();
    let since = stats.frame - stats.built_frame;
    if since == cfg.warm_frames {
        stats.bench_start = Some(now);
        stats.bench_n = 0;
    } else if since > cfg.warm_frames && !stats.done {
        stats.bench_n += 1;
        if stats.bench_n == cfg.bench_frames {
            let ms = (now - stats.bench_start.unwrap()) / stats.bench_n as f64;
            info!("ringer: {} frames, {:.3} ms/frame, {:.1} fps ({}x{})", stats.bench_n, ms, 1000.0 / ms, cfg.width, cfg.height);
            if let Some(out) = &cfg.out {
                let _ = std::fs::write(format!("{out}/closeup-bevy-native-stats.txt"), format!("frames {}\nms_per_frame {ms:.3}\nfps {:.1}\nsize {}x{}\n", stats.bench_n, 1000.0 / ms, cfg.width, cfg.height));
            }
            stats.done = true;
        }
    }
    if let (Some(out), true) = (&cfg.out, stats.done) {
        if !stats.shot {
            stats.shot = true;
            let target = stats.target.clone().unwrap();
            commands.spawn(Screenshot::image(target)).observe(save_to_disk(format!("{out}/closeup-bevy-native.png")));
            stats.bench_start = Some(now);
        } else if now - stats.bench_start.unwrap() > 3000.0 {
            exit.write(AppExit::Success);
        }
    }
}
