//! `--mode screens`: the economy and online screens walked through on a fixed clock with a
//! seeded wallet, each one screenshotted (`{out}/{name}-native.png` offscreen; on the web the
//! page script screenshots on the console line `ringer: moment NAME`). The lobby has a real
//! guest: a second ringer-net session in-process over `MemNet`, which joins and gets ready. The
//! bag is opened with a synthetic tap on its button (the same road as a mouse), and a reveal is
//! shown for each tier (minted with that tier, `mint_collectible(uid, Some(tier))`).
//! Ends with `ringer: tour done` (and exits offscreen).

use std::time::Duration;

use bevy::{
    app::ScheduleRunnerPlugin,
    input::{ButtonState, mouse::MouseButtonInput},
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
    time::TimeUpdateStrategy,
    window::{CursorMoved, ExitCondition},
};
use ringer_core::economy::Owned;
use ringer_core::forge::{Tier, local_uid, mint_collectible};
use ringer_core::progression as prog;
use ringer_net::transport::{MemLink, MemNet};
use ringer_net::{Session as NetSession, SessionConfig};

use super::ui::{CollectionScreen, Reveal, Tab, UiAct, find_act, shake_end};
use super::{EcoAction, Economy, QUEST_PARTS};
use crate::online::lobby_ui::OnlineScreen;
use crate::online::transport::Transport;
use crate::online::{Link, OnlineCmd, OnlineSettings, OnlineState, start_host};
use crate::platform::{GamePlatformPlugins, WallClock};
use crate::session::{MatchSetup, SessionPlugin};
use crate::{Config, Stats};

/// Saturday 19 December 2026, 15:00 UTC (a weekend: the event line shows).
pub const TOUR_CLOCK_MS: i64 = 1_797_692_400_000;

pub fn run(cfg: Config) -> AppExit {
    let mut app = App::new();
    let offscreen = cfg.out.is_some();
    let asset = AssetPlugin { file_path: cfg.asset_root.clone(), ..default() };
    if offscreen {
        app.add_plugins(
            DefaultPlugins
                .set(asset)
                .set(WindowPlugin { primary_window: None, exit_condition: ExitCondition::DontExit, ..default() })
                .disable::<bevy::winit::WinitPlugin>()
                .disable::<bevy::audio::AudioPlugin>(),
        )
        .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO));
    } else {
        app.add_plugins(
            DefaultPlugins
                .set(asset)
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Ringer 3D screens".into(),
                        canvas: Some("#bevy".into()),
                        fit_canvas_to_parent: true,
                        prevent_default_event_handling: true,
                        resolution: (cfg.width, cfg.height).into(),
                        ..default()
                    }),
                    ..default()
                })
                .disable::<bevy::audio::AudioPlugin>(),
        );
    }
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
        .insert_resource(WallClock { fixed: Some(TOUR_CLOCK_MS) })
        .insert_resource(Stats::default())
        .add_plugins(SessionPlugin { setup: MatchSetup::default() })
        .add_plugins(crate::skin::SkinPlugin)
        .add_plugins(GamePlatformPlugins { shell: false })
        .insert_resource(crate::controls::ActiveActionSet::new(crate::controls::ActionSetKind::Menu))
        .add_plugins(crate::controls::ControlsPlugin)
        .insert_non_send(Ghost::default())
        .init_resource::<TourState>()
        .add_systems(Startup, camera)
        .add_systems(Update, ghost)
        .add_systems(Last, drive)
        .insert_resource(cfg);
    crate::outcome::finish(app.run())
}

fn camera(mut commands: Commands, cfg: Res<Config>, mut images: ResMut<Assets<Image>>, mut stats: ResMut<Stats>) {
    let mut cam = commands.spawn((Camera2d, IsDefaultUiCamera, Camera { clear_color: ClearColorConfig::Custom(Color::srgb_u8(0x2a, 0x1f, 0x3d)), ..default() }));
    crate::attach_offscreen_target(&mut cam, &cfg, &mut images, &mut stats);
}

/// The in-process guest.
#[derive(Default)]
struct Ghost {
    net: Option<(NetSession, MemLink)>,
    readied: bool,
}

fn ghost(mut g: NonSendMut<Ghost>, time: Res<Time>) {
    // The same clock the online layer pumps with.
    let now = (time.elapsed_secs_f64() * 1000.0) as u64;
    let g = &mut *g;
    let Some((net, link)) = &mut g.net else { return };
    let _ = ringer_net::pump(net, link, now);
    if !g.readied && net.roster().len() >= 2 {
        net.set_ready(true);
        g.readied = true;
    }
}

/// Where the walk is: scene `scene`, in `stage`, until frame `next_at`.
#[derive(Resource, Default)]
struct TourState {
    scene: usize,
    stage: Stage,
    frame: u64,
    next_at: u64,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Stage {
    /// Set the scene up, then let it settle (layout, animation).
    #[default]
    Setup,
    /// Log the moment (the web page script screenshots on it) / save the frame, and freeze the
    /// clock so what the page captures is what was logged.
    Shoot,
    /// Unfreeze, on to the next scene.
    Release,
}

/// Frames a scene is held still after its moment (the web screenshot lands in it).
const HOLD: u64 = 90;

/// A seeded wallet: coins, a spread of marbles, Book sets part-done, quests part-done.
fn seed(world: &mut World) {
    let day = TOUR_CLOCK_MS.div_euclid(86_400_000);
    let mut eco = world.resource_mut::<Economy>();
    let w = &mut eco.wallet;
    w.coins = 4_280;
    w.streak = 4;
    w.last_daily = day - 1;
    w.bags_opened = 37;
    w.aura = Some(2_350);
    w.named = Some(vec!["golden-taw".into()]);
    let tiers = [Tier::Common, Tier::Common, Tier::Common, Tier::Common, Tier::Common, Tier::Common, Tier::Rare, Tier::Rare, Tier::Rare, Tier::Epic, Tier::Epic, Tier::Legendary, Tier::Mythic];
    for i in 0..36u32 {
        let t = tiers[i as usize % tiers.len()];
        let c = mint_collectible(&local_uid(0x7012, i + 1), Some(t));
        w.owned.push(Owned { id: c.id, tier: t, at: (TOUR_CLOCK_MS - 86_400_000 + i as i64 * 60_000) as f64, tally: (i % 4 == 0).then_some(i as u64 * 3) });
    }
    let mut q = prog::quests_for(None, day, 11, &QUEST_PARTS);
    let goals: Vec<u32> = q.list.iter().map(|e| prog::quest_def(&e.id).map(|d| d.goal).unwrap_or(1)).collect();
    q.list[0].progress = goals[0];
    q.list[0].claimed = true;
    q.list[1].progress = goals[1];
    q.list[2].progress = goals[2] / 2;
    w.quests = Some(q);
    w.quest_seed = Some(11);
    eco.version += 1;
}

fn shot(world: &mut World, name: &str) {
    info!("ringer: moment {name}");
    let (out, target) = {
        let cfg = world.resource::<Config>();
        (cfg.out.clone(), world.resource::<Stats>().target.clone())
    };
    if let (Some(out), Some(target)) = (out, target) {
        world.spawn(Screenshot::image(target)).observe(save_to_disk(format!("{out}/{name}-native.png")));
    }
}

/// A synthetic click at a logical position: what the mouse would send.
fn click(world: &mut World, at: Vec2) {
    let window = Entity::PLACEHOLDER;
    world.write_message(CursorMoved { window, position: at, delta: None });
    world.write_message(MouseButtonInput { button: MouseButton::Left, state: ButtonState::Pressed, window });
    world.write_message(MouseButtonInput { button: MouseButton::Left, state: ButtonState::Released, window });
}

fn set_tab(world: &mut World, tab: Tab, selected: Vec<String>) {
    let mut s = world.resource_mut::<CollectionScreen>();
    s.open = true;
    s.tab = tab;
    s.selected = selected;
}

/// Show a reveal of `tier`, `into` seconds after the marble came out.
fn reveal(world: &mut World, tier: Tier, n: u32, into: f64) {
    let into = shake_end() + 0.26 + into;
    let c = mint_collectible(&local_uid(0x7e5e, n), Some(tier));
    let now = world.resource::<Time>().elapsed_secs_f64();
    *world.resource_mut::<Reveal>() = Reveal { id: Some(c.id), start: now - into, skipped: false, ..default() };
}

/// The scenes: a name, what to do first, and how many frames to let it run before the shot.
type Scene = (&'static str, fn(&mut World), u64);

fn scenes() -> Vec<Scene> {
    vec![
        ("online-join", |w| {
            seed(w);
            let mut o = w.resource_mut::<OnlineScreen>();
            o.open = true;
            o.code = "QRT".into();
        }, 30),
        ("lobby", host_with_ghost, 90),
        ("bag", |w| {
            w.resource_mut::<OnlineScreen>().open = false;
            w.write_message(OnlineCmd::Leave);
            w.non_send_mut::<Ghost>().net = None;
            set_tab(w, Tab::Bag, vec![]);
        }, 30),
        // Open one through the button, as a tap; shot ~0.6 s into the shake.
        ("bag-shake", |w| match find_act(w, &UiAct::Eco(EcoAction::OpenBag)) {
            Some(at) => click(w, at),
            None => warn!("ringer: tour could not find the Open button"),
        }, 38),
        ("bag-opened", |w| {
            let coins = w.resource::<Economy>().wallet.coins;
            info!("ringer: tour opened a bag by tap, coins now {coins}");
        }, (shake_end() * 60.0) as u64 + 40),
        ("reveal-common", |w| reveal(w, Tier::Common, 1, 1.2), 12),
        ("reveal-rare", |w| reveal(w, Tier::Rare, 2, 1.2), 12),
        // Epic and up a little earlier: confetti in flight.
        ("reveal-epic", |w| reveal(w, Tier::Epic, 3, 0.75), 12),
        ("reveal-legendary", |w| reveal(w, Tier::Legendary, 4, 0.75), 12),
        ("reveal-mythic", |w| reveal(w, Tier::Mythic, 5, 0.75), 12),
        ("collection", |w| {
            w.resource_mut::<Reveal>().id = None;
            let first = w.resource::<Economy>().wallet.owned.iter().rev().nth(1).map(|o| o.id.clone()).unwrap_or_default();
            set_tab(w, Tab::Marbles, vec![first]);
        }, 30),
        ("trade-up", |w| {
            let commons: Vec<String> = w.resource::<Economy>().wallet.owned.iter().filter(|o| o.tier == Tier::Common).take(5).map(|o| o.id.clone()).collect();
            set_tab(w, Tab::Marbles, commons);
        }, 30),
        ("book", |w| set_tab(w, Tab::Book, vec![]), 30),
        ("shop", |w| set_tab(w, Tab::Shop, vec![]), 30),
        ("daily", |w| set_tab(w, Tab::Daily, vec![]), 30),
        ("wheel-spinning", |w| {
            w.write_message(EcoAction::Spin);
        }, 70),
        ("wheel-landed", |_| {}, (super::ui::SPIN_SECS * 60.0) as u64),
        ("quests", |w| {
            w.resource_mut::<Reveal>().id = None;
            set_tab(w, Tab::Quests, vec![]);
        }, 30),
    ]
}

/// Host a room on MemNet; the ghost joins it and gets ready.
fn host_with_ghost(world: &mut World) {
    let net = MemNet::new();
    let host_link = net.endpoint("host");
    let guest_link = net.endpoint("guest");
    net.connect("host", "You", "guest", "Mika");
    let now = (world.resource::<Time>().elapsed_secs_f64() * 1000.0) as u64;
    let set = world.resource::<OnlineSettings>().clone();
    let mut st = std::mem::take(&mut *world.resource_mut::<OnlineState>());
    st.code = Some("QRTX".into());
    {
        let mut link = world.non_send_mut::<Link>();
        start_host(&mut link, &mut st, &set, Transport::Mem(host_link), "host", 0x5eed, now);
    }
    *world.resource_mut::<OnlineState>() = st;
    let guest = NetSession::guest(SessionConfig::new("guest", "Mika", "opal"), "host", now);
    world.non_send_mut::<Ghost>().net = Some((guest, guest_link));
}

fn set_clock(world: &mut World, running: bool) {
    let step = if running { Duration::from_secs_f64(1.0 / 60.0) } else { Duration::ZERO };
    world.insert_resource(TimeUpdateStrategy::ManualDuration(step));
}

fn drive(world: &mut World) {
    let (scene, stage, frame, next_at) = {
        let mut t = world.resource_mut::<TourState>();
        t.frame += 1;
        (t.scene, t.stage, t.frame, t.next_at)
    };
    if frame < next_at || world.get_resource::<crate::collection::kit::Kit>().is_none() {
        return;
    }
    let list = scenes();
    let Some(&(name, setup, settle)) = list.get(scene) else {
        if scene == list.len() {
            info!("ringer: tour done");
            if world.resource::<Config>().out.is_some() {
                world.write_message(AppExit::Success);
            }
            world.resource_mut::<TourState>().scene += 1;
        }
        return;
    };
    let (next_stage, wait, next_scene) = match stage {
        Stage::Setup => {
            setup(world);
            (Stage::Shoot, settle, scene)
        }
        Stage::Shoot => {
            set_clock(world, false);
            shot(world, name);
            (Stage::Release, HOLD, scene)
        }
        Stage::Release => {
            set_clock(world, true);
            (Stage::Setup, 1, scene + 1)
        }
    };
    let mut t = world.resource_mut::<TourState>();
    t.stage = next_stage;
    t.scene = next_scene;
    t.next_at = frame + wait;
}
