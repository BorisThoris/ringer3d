//! Online play through the game's own systems, headless: two Bevy apps (a host and a guest),
//! each with the session, the platform layer (NullPlatform) and online play, joined by
//! ringer-net's in-memory links (`MemNet`) or by Steam-style lobbies on a `NullHub`. Each side
//! shoots only for its own seat (a scripted person sending `ShotIntent`s, as the pointer does);
//! the other seat's shots arrive over the link. Both must end on the same match, bit for bit.

use std::time::Duration;

use bevy::{prelude::*, time::TimeUpdateStrategy};
use ringer_core::Phase;
use ringer_game::online::transport::Transport;
use ringer_game::online::{Backend, Link, OnlineCmd, OnlinePhase, OnlinePlugin, OnlineSettings, OnlineState, start_guest, start_host};
use ringer_game::platform::{PlatformPlugin, PlatformRes, PlayContext, WallClock};
use ringer_game::session::{MatchSetup, Session, SessionPlugin, SessionSet, ShotIntent, autopilot_shot};
use ringer_net::transport::MemNet;
use ringer_steam::{NullHub, NullPlatform};

/// The scripted person: plays its own seat once per chance to aim.
fn scripted_person(s: Res<Session>, ctx: Res<PlayContext>, st: Res<OnlineState>, mut sent: Local<Option<(u32, u32)>>, mut out: MessageWriter<ShotIntent>) {
    if st.phase != OnlinePhase::Playing || s.m.phase != Phase::Aim || s.m.current != ctx.local_seat || s.paused {
        return;
    }
    let key = (s.generation, s.m.shots_taken);
    if *sent == Some(key) {
        return;
    }
    *sent = Some(key);
    out.write(ShotIntent { seat: ctx.local_seat, shot: autopilot_shot(&s.m) });
}

fn app(platform: Option<NullPlatform>, settings: OnlineSettings) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
        .insert_resource(WallClock { fixed: Some(1_797_692_400_000) })
        .insert_resource(settings);
    if let Some(p) = platform {
        app.insert_resource(PlatformRes(Box::new(p)));
    }
    app.add_plugins(SessionPlugin { setup: MatchSetup::default() })
        .add_plugins(PlatformPlugin)
        .add_plugins(OnlinePlugin)
        .add_systems(Update, scripted_person.before(SessionSet));
    {
        let mut s = app.world_mut().resource_mut::<Session>();
        s.steps_per_tick = 2000;
        s.bot_budget_ms = 0.0;
        s.bot_min_think = 0.0;
    }
    app
}

fn settings() -> OnlineSettings {
    OnlineSettings { bot_budget_ms: 0.0, bot_min_think: 0.0, ..default() }
}

fn now(app: &App) -> u64 {
    (app.world().resource::<Time>().elapsed_secs_f64() * 1000.0) as u64
}

/// Host and guest over MemNet, in their lobby.
fn mem_pair(guest_settings: OnlineSettings, host_settings: OnlineSettings) -> (App, App) {
    let mut host = app(None, host_settings);
    let mut guest = app(None, guest_settings);
    host.update();
    guest.update();
    let net = MemNet::new();
    let (h, g) = (net.endpoint("host"), net.endpoint("guest"));
    // The relay's part: both ends learn the other is there.
    net.connect("host", "Host", "guest", "Guest");
    for (a, t, me) in [(&mut host, Transport::Mem(h), "host"), (&mut guest, Transport::Mem(g), "guest")] {
        let set = a.world().resource::<OnlineSettings>().clone();
        let n = now(a);
        let mut st = std::mem::take(&mut *a.world_mut().resource_mut::<OnlineState>());
        {
            let mut link = a.world_mut().non_send_mut::<Link>();
            if me == "host" {
                start_host(&mut link, &mut st, &set, t, me, 0x5eed_0001, n);
            } else {
                start_guest(&mut link, &mut st, &set, t, me, "host", n);
            }
        }
        *a.world_mut().resource_mut::<OnlineState>() = st;
    }
    (host, guest)
}

fn phase(a: &App) -> OnlinePhase {
    a.world().resource::<OnlineState>().phase
}

/// Lobby -> ready -> start, then until `done` (or a frame limit).
fn play(host: &mut App, guest: &mut App, mut each: impl FnMut(u64, &mut App, &mut App), done: impl Fn(&App, &App) -> bool) -> u64 {
    let mut readied = false;
    let mut started = false;
    let mut frames = 0u64;
    while !done(host, guest) {
        if !readied && guest.world().resource::<OnlineState>().roster.len() >= 2 {
            guest.world_mut().write_message(OnlineCmd::Ready(true));
            readied = true;
        }
        if !started && host.world().resource::<OnlineState>().can_start {
            host.world_mut().write_message(OnlineCmd::Start);
            started = true;
        }
        host.update();
        guest.update();
        each(frames, host, guest);
        frames += 1;
        if frames >= 60_000 {
            for (name, a) in [("host", &mut *host), ("guest", &mut *guest)] {
                let shots = a.world().resource::<Session>().shots.clone();
                let n = a.world().resource::<Session>().m.shots_taken;
                let link = a.world_mut().non_send_mut::<Link>();
                let net = link.net.as_ref().unwrap();
                eprintln!("{name}: shots {:?} has_shot(n={n}) {} has_shot(n-1) {} stage {:?} can_shoot0 {} can_shoot1 {}", shots.iter().map(|x| x.0).collect::<Vec<_>>(), net.has_shot(n), net.has_shot(n.saturating_sub(1)), net.stage(), net.can_shoot(0), net.can_shoot(1));
            }
            let (hs, gs) = (host.world().resource::<Session>(), guest.world().resource::<Session>());
            let (hl, gl) = (&host.world().resource::<OnlineState>().log, &guest.world().resource::<OnlineState>().log);
            panic!(
                "the online match never finished: host {:?} shots {} phase {:?} current {}, guest {:?} shots {} phase {:?} current {}\nhost log tail {:?}\nguest log tail {:?}",
                phase(host), hs.m.shots_taken, hs.m.phase, hs.m.current, phase(guest), gs.m.shots_taken, gs.m.phase, gs.m.current,
                hl.iter().rev().take(6).collect::<Vec<_>>(), gl.iter().rev().take(6).collect::<Vec<_>>()
            );
        }
    }
    frames
}

fn over(a: &App) -> bool {
    a.world().resource::<Session>().m.phase == Phase::GameOver
}

fn summary(a: &App) -> (String, usize, u32) {
    let s = a.world().resource::<Session>();
    (s.m.hash(), s.shots.len(), s.m.shots_taken)
}

#[test]
fn two_peers_play_a_full_match_to_the_same_hash() {
    let (mut host, mut guest) = mem_pair(settings(), settings());
    let frames = play(&mut host, &mut guest, |_, _, _| {}, |h, g| over(h) && over(g));
    let (hh, hn, ht) = summary(&host);
    let (gh, gn, gt) = summary(&guest);
    println!("online match: {ht} shots in {frames} frames, host hash {hh}, guest hash {gh}");
    assert_eq!(hh, gh, "the two peers ended on different matches");
    assert_eq!((hn, ht), (gn, gt));
    assert!(ht >= 2, "a match is more than one shot");
    // Each side played its own seat.
    assert_eq!(host.world().resource::<PlayContext>().local_seat, 0);
    assert_eq!(guest.world().resource::<PlayContext>().local_seat, 1);
    let hs = host.world().resource::<OnlineState>();
    assert_eq!(hs.resyncs, 0);
    assert!(hs.lost_seats.is_empty());
}

#[test]
fn a_corrupted_guest_is_resynced_to_the_host() {
    let (mut host, mut guest) = mem_pair(settings(), settings());
    let mut corrupted = false;
    play(
        &mut host,
        &mut guest,
        |_, _, g| {
            // After the first shot has settled, nudge a marble on the guest only.
            let mut s = g.world_mut().resource_mut::<Session>();
            if !corrupted && s.m.shots_taken >= 1 && s.m.phase == Phase::Aim {
                if let Some(mb) = s.m.layout.targets.first_mut() {
                    mb.x += 0.37;
                    corrupted = true;
                }
            }
        },
        |h, g| over(h) && over(g),
    );
    assert!(corrupted);
    let resyncs = guest.world().resource::<OnlineState>().resyncs;
    println!("guest resyncs: {resyncs}");
    assert!(resyncs >= 1, "the guest never resynced");
    assert_eq!(summary(&host).0, summary(&guest).0, "still apart after the resync");
}

#[test]
fn the_host_bot_finishes_when_the_guest_leaves() {
    let quick = OnlineSettings { reconnect_grace_ms: 400, silence_ms: 300, ..settings() };
    let (mut host, mut guest) = mem_pair(quick.clone(), quick);
    let cut = std::cell::Cell::new(false);
    play(
        &mut host,
        &mut guest,
        |_, _, g| {
            // The guest goes away mid-match (its app stops; the link goes quiet).
            if !cut.get() && g.world().resource::<Session>().m.shots_taken >= 2 {
                g.world_mut().write_message(OnlineCmd::Leave);
                g.update();
                cut.set(true);
            }
        },
        |h, _| cut.get() && over(h),
    );
    let st = host.world().resource::<OnlineState>();
    println!("host log tail: {:?}", st.log.iter().rev().take(4).collect::<Vec<_>>());
    assert!(st.lost_seats.contains(&1), "the host never lost seat 1: {:?}", st.lost_seats);
    assert!(over(&host));
}

#[test]
fn steam_style_lobbies_on_a_null_hub() {
    // Two NullPlatforms on one hub: lobby create / join and P2P through the Platform trait.
    let hub = NullHub::new();
    let plat = OnlineSettings { backend: Backend::Platform, ..settings() };
    let mut host = app(Some(hub.player(1001, "Ada")), plat.clone());
    let mut guest = app(Some(hub.player(1002, "Bo")), plat);
    host.update();
    guest.update();
    host.world_mut().write_message(OnlineCmd::Host);
    let mut lobby = None;
    for _ in 0..200 {
        host.update();
        guest.update();
        if let Some(l) = host.world().resource::<OnlineState>().lobby {
            lobby = Some(l);
            break;
        }
    }
    let lobby = lobby.expect("no lobby was created");
    guest.world_mut().write_message(OnlineCmd::JoinLobby(lobby));
    let frames = play(&mut host, &mut guest, |_, _, _| {}, |h, g| over(h) && over(g));
    println!("lobby {lobby}: match over in {frames} frames");
    assert_eq!(summary(&host).0, summary(&guest).0);
}
