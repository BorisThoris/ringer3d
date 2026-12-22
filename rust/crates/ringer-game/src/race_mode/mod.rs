//! Race mode: Marble Mountain, the downhill race (ringer-core's `race`), as one Bevy plugin.
//!
//! - [`core`]: the sim on a fixed 60 Hz tick, one input a tick from the person, a bot or a log;
//!   the input log; ghosts (your best and a rival) and splits; countdown; the finish, verified
//!   and priced (`race::verify`), saved through [`store::RaceStore`], and sent as
//!   [`RaceFinished`] for leaderboards. Runs headless.
//! - [`course`]: the course and the mountain round it, built as a few merged meshes from
//!   ringer-core's frames (banked floor, walls, tunnel, gaps, boost pads, branches, gates, stars,
//!   the terrain, valley, river, lake, far peaks, forests, clouds), toon/ink look, no assets.
//! - [`view`]: the scene: camera (`State::chase_camera`), the marble (`premium::look_for`), ghosts,
//!   stars, interpolation between ticks.
//! - [`controls`]: keyboard, gamepad and touch into [`LiveControls`].
//! - [`hud`]: timer, section, splits, stars, medal targets, progress, countdown, results.
//! - [`autoplay`]: `--autoplay`: two bot runs with screenshots and frame times.
//!
//! A host opens it with [`EnterRace`] (or [`enter_race`]) and gets [`RaceLeft`] back when the
//! person leaves; everything race mode spawns carries [`RaceEntity`] and goes when it closes.
//! `--mode race` (web: `?mode=race`) runs it on its own via [`run`].

pub mod audio;
pub mod autoplay;
pub mod controls;
pub mod core;
pub mod course;
pub mod hud;
pub mod pause;
pub mod signs;
pub mod store;
pub mod view;

use std::time::Duration;

use bevy::{
    app::ScheduleRunnerPlugin,
    asset::io::embedded::EmbeddedAssetRegistry,
    prelude::*,
    render::{
        RenderPlugin,
        settings::{Backends, RenderCreation, WgpuSettings},
    },
    window::ExitCondition,
};

pub use self::core::{
    Driver, EnterRace, LeaveRace, LiveControls, RaceAgain, RaceCorePlugin, RaceFinished, RaceImpact, IMPACT_MIN_SPEED, RaceLeft, RacePhase, RaceRun, RaceSet,
    RaceSetup, enter_race,
};
pub use self::store::{BestRun, MemoryStore, RaceSaves, RaceStore, RivalGhost};
pub use self::controls::{PEDAL_DEAD, RaceActions, RaceIntent, intent_to_controls};
pub use self::hud::RaceHudArt;
pub use self::view::RaceEntity;

use crate::marble::{FxClock, MarbleMaterial};

/// Race mode, drawn and playable: add it to the app, then send [`EnterRace`].
#[derive(Default)]
pub struct RaceModePlugin {
    /// Run the autoplay bot (screenshots go to `Config::out` if set).
    pub autoplay: bool,
}

impl Plugin for RaceModePlugin {
    fn build(&self, app: &mut App) {
        // The marble shader (lib.rs registers it too when the match scene runs; this is the same
        // bytes under the same path, so either order works).
        if let Some(reg) = app.world_mut().get_resource_mut::<EmbeddedAssetRegistry>() {
            reg.insert_asset(std::path::PathBuf::new(), std::path::Path::new("ringer_game/shaders/marble.wesl"), include_bytes!("../shaders/marble.wesl"));
        }
        if !app.is_plugin_added::<MaterialPlugin<MarbleMaterial>>() {
            app.add_plugins(MaterialPlugin::<MarbleMaterial>::default());
        }
        if !app.world().contains_resource::<FxClock>() {
            app.insert_resource(FxClock { t: 0.0, fixed: false });
        }
        app.add_plugins((RaceCorePlugin, view::RaceViewPlugin, controls::RaceControlsPlugin, hud::RaceHudPlugin, audio::RaceAudioPlugin, pause::RacePausePlugin));
        if self.autoplay {
            app.add_plugins(autoplay::RaceAutoplayPlugin);
        }
    }
}

fn wgpu_settings() -> WgpuSettings {
    let mut s = WgpuSettings::default();
    if cfg!(target_os = "windows") {
        s.backends = Some(Backends::from_env().unwrap_or(Backends::VULKAN));
    }
    crate::dxc_next_to_exe(&mut s);
    s
}

/// `--mode race`: race mode on its own (the menu that opens it is another screen's job).
pub fn run(cfg: crate::Config) -> AppExit {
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
        // Bevy's AudioPlugin opens the output device: never in automated runs (as lib.rs).
        let quiet = cfg.automated() || !cfg.audio;
        let plugins = DefaultPlugins.set(asset).set(render).set(WindowPlugin {
            primary_window: Some(Window {
                title: "Ringer 3D: Marble Mountain".into(),
                canvas: Some("#bevy".into()),
                fit_canvas_to_parent: true,
                prevent_default_event_handling: true,
                resolution: (cfg.width, cfg.height).into(),
                ..default()
            }),
            ..default()
        });
        if quiet {
            app.add_plugins(plugins.disable::<bevy::audio::AudioPlugin>());
        } else {
            app.add_plugins(plugins);
        }
    }
    let autoplay = cfg.autoplay || offscreen;
    let marble = std::env::var("RINGER_RACE_MARBLE").unwrap_or_else(|_| "ember".into());
    let fx = view::RaceFx::parse(&fx_switches());
    if fx != view::RaceFx::default() {
        info!("ringer: race fx {fx:?}");
    }
    app.insert_resource(fx);
    // The rest of the game round the race: saves, the platform (Steam, awards, boards, the
    // economy's race pay), breakables (the marble shoves props, wall hits throw splinters), and
    // the action layer in its Race set (Steam Input, pads, keyboard, the Deck).
    app.insert_resource(crate::platform::Saves::new(crate::persist::store_for(cfg.data.as_deref(), cfg.automated())))
        .insert_resource(crate::controls::ActiveActionSet::new(crate::controls::ActionSetKind::Race))
        .add_plugins(crate::persist::PersistPlugin)
        .add_plugins(crate::skin::SkinPlugin)
        // The online and economy plugins also serve ring matches: their shot and restart
        // messages exist here too (nothing sends them in a race).
        .add_message::<crate::session::ShotIntent>()
        .add_message::<crate::session::Restart>()
        .add_plugins(crate::platform::GamePlatformPlugins { shell: false })
        .add_plugins(crate::breakables::BreakablesPlugin)
        .add_plugins(crate::controls::ControlsPlugin);
    app.insert_resource(FxClock { t: cfg.time.unwrap_or(0.0), fixed: cfg.time.is_some() })
        .insert_resource(crate::Stats::default())
        .add_plugins(RaceModePlugin { autoplay })
        .add_systems(Update, tick_clock.after(RaceSet::View))
        .add_plugins(crate::marble::MarbleSyncPlugin)
        .add_systems(Startup, crate::log_adapter)
        .add_systems(Startup, move |mut w: MessageWriter<EnterRace>| {
            let driver = if autoplay { autoplay::first_driver() } else { Driver::Live };
            w.write(EnterRace(RaceSetup { marble: marble.clone(), driver, ..default() }));
        });
    crate::outcome::finish(app.insert_resource(cfg).run())
}

/// Render switches for measuring (`fx=noshadow,nobloom,nomsaa,noink,noland`): the env var
/// RINGER_RACE_FX natively, the `fx` URL parameter on the web.
fn fx_switches() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.location().search().ok())
            .and_then(|q| web_sys::UrlSearchParams::new_with_str(&q).ok())
            .and_then(|p| p.get("fx"))
            .unwrap_or_default()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var("RINGER_RACE_FX").unwrap_or_default()
    }
}

fn tick_clock(time: Res<Time>, mut clock: ResMut<FxClock>) {
    if !clock.fixed {
        clock.t = time.elapsed_secs();
    }
}
