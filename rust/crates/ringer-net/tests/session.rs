//! Peers play whole matches through the session state machine over in-memory links, each
//! simulating every shot with its own `ringer_core::Match`.

use std::f64::consts::PI;

use ringer_core::bot::{BotContext, bot_profile, bot_rng, plan_bot_shot};
use ringer_core::{Match, MatchSnapshot, Phase, Shot};
use ringer_net::game::build_match;
use ringer_net::session::reasons;
use ringer_net::transport::MemLink;
use ringer_net::{Controller, MemNet, NetEvent, PROTOCOL_VERSION, PeerMsg, Session, SessionConfig, Stage, pump};

const HOST: &str = "host-1";
const GUEST: &str = "guest-2";

/// A deterministic shot for move `n` by `seat` (aimed roughly through the middle).
fn scripted_shot(m: &Match, seat: usize) -> Shot {
    let n = m.shots_taken as f64;
    let place = m.seat_angle(seat) + ((n * 37.0) % 11.0) * 0.031 - 0.15;
    let aim = if m.first_shot_of_turn {
        place + PI + (((n * 53.0) % 7.0) - 3.0) * 0.0417
    } else {
        let s = m.layout.shooter.as_ref().unwrap();
        let t = &m.layout.targets[(m.shots_taken as usize) % m.layout.targets.len().max(1)];
        (t.z - s.z).atan2(t.x - s.x)
    };
    Shot { place_angle: place, aim_angle: aim, power: 0.6 + ((n * 29.0) % 9.0) * 0.04, spin: 0.0 }
}

struct Player {
    s: Session,
    link: MemLink,
    m: Option<Match>,
    pending_sync: Option<MatchSnapshot>,
    log: Vec<NetEvent>,
    /// Use ringer-core's bot planner for bot seats (slow in debug builds: first shots only).
    planner_shots: u32,
    /// Corrupt our match once, right after shot `n` settles.
    corrupt_at: Option<u32>,
}

impl Player {
    fn new(s: Session, net: &MemNet) -> Self {
        let link = net.endpoint(s.my_id());
        Player { s, link, m: None, pending_sync: None, log: Vec::new(), planner_shots: 0, corrupt_at: None }
    }

    /// One frame: network in and out, then the game reacts.
    fn frame(&mut self, now: u64) {
        let evs = pump(&mut self.s, &mut self.link, now);
        for e in evs {
            match &e {
                NetEvent::Started { config, .. } => {
                    let mut m = build_match(config);
                    m.start();
                    m.drain_events();
                    self.s.observe(&m);
                    self.m = Some(m);
                    self.pending_sync = None;
                }
                NetEvent::ApplySnapshot { snapshot } => self.pending_sync = Some(snapshot.clone()),
                _ => {}
            }
            self.log.push(e);
        }
        self.play();
    }

    fn play(&mut self) {
        let Some(m) = self.m.as_mut() else { return };
        if m.phase == Phase::Rolling {
            m.finish_shot();
            m.drain_events();
            if self.corrupt_at == Some(m.shots_taken) {
                self.corrupt_at = None;
                m.layout.targets[0].x += 0.25;
            }
            self.s.observe(m);
        }
        if let Some(snap) = self.pending_sync.take() {
            m.restore(&snap);
            self.s.observe(m);
        }
        if m.phase != Phase::Aim || !matches!(self.s.stage(), Stage::Playing) {
            return;
        }
        let seat = m.current as u32;
        match self.s.controller_for(seat) {
            Controller::Local | Controller::Bot => {
                if !self.s.can_shoot(seat) {
                    return;
                }
                let bot = self.s.controller_for(seat) == Controller::Bot;
                let shot = if bot && self.planner_shots > 0 {
                    self.planner_shots -= 1;
                    let profile = bot_profile(&self.s.bot_profile_for(seat)).unwrap();
                    let ctx = BotContext { layout: m.layout.clone(), first_shot_of_turn: m.first_shot_of_turn, seat_angle: m.seat_angle(seat as usize), surface: m.config.surface.clone(), pieces: m.config.pieces.clone() };
                    plan_bot_shot(ctx, profile, bot_rng(m.config.seed, m.shots_taken, seat as usize))
                } else {
                    scripted_shot(m, seat as usize)
                };
                assert!(self.s.submit_shot(seat, shot));
                assert!(m.shoot(&shot));
            }
            Controller::Remote => {
                if let Some((s, shot)) = self.s.take_shot(m.shots_taken) {
                    assert_eq!(s, seat);
                    assert!(m.shoot(&shot));
                }
            }
        }
    }

    fn hash(&self) -> String {
        self.m.as_ref().unwrap().hash()
    }

    fn saw(&self, f: impl Fn(&NetEvent) -> bool) -> bool {
        self.log.iter().any(f)
    }
}

struct World {
    net: MemNet,
    ps: Vec<Player>,
    now: u64,
}

impl World {
    fn frames(&mut self, n: usize, dt: u64) {
        for _ in 0..n {
            self.now += dt;
            for p in &mut self.ps {
                p.frame(self.now);
            }
        }
    }

    /// Run until every player's match is over (or give up).
    fn play_out(&mut self, max_frames: usize) {
        for _ in 0..max_frames {
            self.frames(1, 16);
            if self.ps.iter().all(|p| p.m.as_ref().is_some_and(|m| m.phase == Phase::GameOver)) {
                self.frames(3, 16);
                return;
            }
        }
        panic!("match didn't finish: {:?}", self.ps.iter().map(|p| p.m.as_ref().map(|m| (m.shots_taken, m.phase))).collect::<Vec<_>>());
    }

    fn until(&mut self, max_frames: usize, f: impl Fn(&World) -> bool) {
        for _ in 0..max_frames {
            if f(self) {
                return;
            }
            self.frames(1, 16);
        }
        panic!("condition never held");
    }
}

/// Host + one guest in a room, guest ready, (optionally a bot), match started.
fn lobby(bot: bool) -> World {
    let net = MemNet::new();
    let mut hc = SessionConfig::new(HOST, "Hosty", "ember");
    hc.secret = 0x5eed;
    let host = Player::new(Session::host(hc, "desk", 0), &net);
    let mut w = World { net: net.clone(), ps: vec![host], now: 0 };
    w.ps[0].s.set_level(ringer_core::maps::Difficulty::Medium, 3);
    net.connect(HOST, "Hosty", GUEST, "Gus");
    // The relay tells the host first; the guest learns the host id from `joined`.
    w.frames(1, 16);
    let guest = Player::new(Session::guest(SessionConfig::new(GUEST, "Gus", "ember"), HOST, w.now), &net);
    w.ps.push(guest);
    w.frames(3, 16);
    if bot {
        assert!(w.ps[0].s.add_bot("casual", "Robo", "ember"));
        w.frames(2, 16);
    }
    assert_eq!(w.ps[1].s.roster().len(), if bot { 3 } else { 2 });
    assert!(!w.ps[0].s.can_start());
    w.ps[1].s.set_ready(true);
    w.frames(3, 16);
    assert!(w.ps[0].s.can_start());
    let config = w.ps[0].s.start(777_001).unwrap();
    // Duplicate marbles get the next free shooter.
    assert_eq!(config.players[1].marble, "tide");
    w.frames(2, 16);
    assert_eq!(w.ps[1].s.my_seat(), Some(1));
    assert_eq!(w.ps[1].s.stage(), Stage::Playing);
    w
}

fn no_desync(w: &World) {
    for p in &w.ps {
        assert!(!p.saw(|e| matches!(e, NetEvent::Desync { .. } | NetEvent::ApplySnapshot { .. } | NetEvent::Refused { .. })), "{:?}", p.log.iter().filter(|e| matches!(e, NetEvent::Desync { .. } | NetEvent::Refused { .. })).collect::<Vec<_>>());
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn full_match_ends_with_equal_hashes() {
    let mut w = lobby(true);
    // The host's bot plans its first two shots with ringer-core's planner, then scripted.
    w.ps[0].planner_shots = 2;
    w.play_out(20_000);
    let (h, g) = (&w.ps[0], &w.ps[1]);
    assert_eq!(h.hash(), g.hash());
    assert_eq!(h.m.as_ref().unwrap().snapshot(), g.m.as_ref().unwrap().snapshot());
    assert_eq!(h.s.stage(), Stage::Over);
    assert_eq!(g.s.stage(), Stage::Over);
    let shots = h.m.as_ref().unwrap().shots_taken;
    assert!(shots >= 3, "only {shots} shots");
    // The guest acked-and-hashed its way through: the host heard every hash, no resync needed.
    no_desync(&w);
    assert!(g.saw(|e| matches!(e, NetEvent::ShotAcked { .. })));
    // Every seat shot at least once (bot and remote shots crossed the wire).
    let log = &h.m.as_ref().unwrap().shot_log;
    for seat in 0..3 {
        assert!(log.iter().any(|e| e.player == seat), "seat {seat} never shot");
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn desync_is_detected_and_resynced() {
    let mut w = lobby(false);
    w.ps[1].corrupt_at = Some(2);
    w.play_out(20_000);
    let (h, g) = (&w.ps[0], &w.ps[1]);
    assert!(h.saw(|e| matches!(e, NetEvent::Desync { seat: 1, n: 2 })), "host never noticed");
    assert!(g.saw(|e| matches!(e, NetEvent::ApplySnapshot { .. })), "guest never resynced");
    assert_eq!(h.hash(), g.hash());
    assert_eq!(h.m.as_ref().unwrap().snapshot(), g.m.as_ref().unwrap().snapshot());
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn reconnect_within_grace_resumes_the_seat() {
    let mut w = lobby(false);
    w.until(5_000, |w| w.ps[0].m.as_ref().unwrap().shots_taken >= 3);
    w.net.cut(HOST, GUEST);
    w.frames(40, 100); // 4 s: inside the 20 s grace
    assert!(w.ps[0].saw(|e| matches!(e, NetEvent::PeerStalled { seat: Some(1), .. })));
    assert!(!w.ps[0].saw(|e| matches!(e, NetEvent::SeatLost { .. })));
    w.net.heal(HOST, "Hosty", GUEST, "Gus");
    w.frames(5, 16);
    assert!(w.ps[1].saw(|e| matches!(e, NetEvent::Started { resumed: true, .. })), "guest didn't get the match back");
    assert_eq!(w.ps[1].s.my_seat(), Some(1));
    w.play_out(20_000);
    assert_eq!(w.ps[0].hash(), w.ps[1].hash());
    assert_eq!(w.ps[0].m.as_ref().unwrap().snapshot(), w.ps[1].m.as_ref().unwrap().snapshot());
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn lost_seat_goes_to_the_bot_and_comes_back_with_a_token() {
    let mut w = lobby(false);
    w.until(5_000, |w| w.ps[0].m.as_ref().unwrap().shots_taken >= 2);
    let token = w.ps[1].s.resume_token().cloned().expect("a Rust host hands out resume tokens");
    w.net.cut(HOST, GUEST);
    w.frames(25, 1_000); // past the grace: the host's bot takes seat 1
    assert!(w.ps[0].saw(|e| matches!(e, NetEvent::SeatLost { seat: 1 })));
    assert_eq!(w.ps[0].s.controller_for(1), Controller::Bot);
    // The bot keeps the match going on the host meanwhile.
    let before = w.ps[0].m.as_ref().unwrap().shots_taken;
    w.frames(200, 16);
    assert!(w.ps[0].m.as_ref().unwrap().shots_taken > before || w.ps[0].m.as_ref().unwrap().phase == Phase::GameOver);
    // The guest gave up on the host too; it comes back on a new connection with a new id.
    assert!(w.ps[1].saw(|e| matches!(e, NetEvent::HostLost { .. })));
    w.ps[1].s.rejoin("guest-2b", HOST, w.now);
    w.ps[1].link = w.net.endpoint("guest-2b");
    w.net.connect(HOST, "Hosty", "guest-2b", "Gus");
    w.frames(6, 16);
    assert!(w.ps[0].saw(|e| matches!(e, NetEvent::SeatBack { seat: 1 })), "{:?}", w.ps[0].log.iter().rev().take(6).collect::<Vec<_>>());
    assert_eq!(w.ps[0].s.seats().peer_of(1), Some("guest-2b"));
    assert_eq!(w.ps[0].s.controller_for(1), Controller::Remote);
    assert_eq!(w.ps[1].s.my_seat(), Some(1));
    assert_eq!(token.seat, 1);
    if w.ps[0].m.as_ref().unwrap().phase != Phase::GameOver {
        w.play_out(20_000);
    } else {
        w.frames(10, 16);
    }
    assert_eq!(w.ps[0].hash(), w.ps[1].hash());
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn wrong_token_cannot_take_a_seat() {
    let mut w = lobby(false);
    w.until(5_000, |w| w.ps[0].m.as_ref().unwrap().shots_taken >= 1);
    w.net.cut(HOST, GUEST);
    w.frames(3, 16);
    w.net.connect(HOST, "Hosty", "thief", "Thief");
    let hello = PeerMsg::Hello { name: "Thief".into(), marble: "x".into(), version: PROTOCOL_VERSION, ext: Some(1), resume: Some(ringer_net::wire::Resume { seat: 1, token: "00000000deadbeef".into() }), tag: None };
    w.net.inject("thief", HOST, &hello.encode());
    w.frames(2, 16);
    assert_eq!(w.ps[0].s.seats().peer_of(1), Some(GUEST));
    assert!(w.ps[0].saw(|e| matches!(e, NetEvent::ClosePeer { peer } if peer == "thief")));
    let kicked = w.net.log().iter().any(|(f, t, b)| f == HOST && t == "thief" && PeerMsg::decode(b).unwrap() == PeerMsg::Kick { reason: reasons::STARTED.into() });
    assert!(kicked);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn silence_is_a_disconnect_and_traffic_recovers_it() {
    let mut w = lobby(false);
    w.net.blackhole(HOST, GUEST);
    w.frames(12, 1_000);
    assert!(w.ps[0].saw(|e| matches!(e, NetEvent::PeerStalled { seat: Some(1), .. })));
    assert!(w.ps[1].saw(|e| matches!(e, NetEvent::PeerStalled { .. })));
    w.net.unblackhole(HOST, GUEST);
    w.frames(4, 1_000);
    assert!(w.ps[0].saw(|e| matches!(e, NetEvent::PeerRecovered { seat: Some(1), .. })));
    assert!(w.ps[1].saw(|e| matches!(e, NetEvent::PeerRecovered { .. })));
    assert!(!w.ps[0].saw(|e| matches!(e, NetEvent::SeatLost { .. })));
    w.play_out(20_000);
    assert_eq!(w.ps[0].hash(), w.ps[1].hash());
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn forfeit_ends_a_duel_and_a_rematch_starts_another() {
    let mut w = lobby(false);
    w.until(5_000, |w| w.ps[0].m.as_ref().unwrap().shots_taken >= 2);
    assert!(w.ps[1].s.forfeit());
    w.frames(3, 16);
    for p in &w.ps {
        assert!(p.saw(|e| matches!(e, NetEvent::MatchOver { winners } if winners == &vec![0])), "{:?}", p.log);
        assert_eq!(p.s.stage(), Stage::Over);
    }
    // Rematch: the forfeited guest is still here and votes; the host votes; a new match.
    assert!(!w.ps[0].s.rematch_ready());
    assert!(w.ps[1].s.vote_rematch(true));
    w.frames(2, 16);
    assert!(w.ps[0].s.vote_rematch(true));
    assert!(w.ps[0].s.rematch_ready());
    let first_seed = w.ps[0].s.config().unwrap().seed;
    let c = w.ps[0].s.start_rematch(4242).unwrap();
    assert_ne!(c.seed, first_seed);
    w.frames(2, 16);
    assert_eq!(w.ps[1].s.config().unwrap().seed, 4242);
    assert_eq!(w.ps[1].s.stage(), Stage::Playing);
    assert!(w.ps[1].s.forfeited().is_empty());
    w.play_out(20_000);
    assert_eq!(w.ps[0].hash(), w.ps[1].hash());
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn bad_messages_are_refused_without_harm() {
    let mut w = lobby(false);
    w.until(5_000, |w| w.ps[0].m.as_ref().unwrap().shots_taken >= 1);
    let refused = w.ps[0].s.refused();
    // Garbage, a shot for someone else's seat, a stale shot, a host-only message.
    w.net.inject(GUEST, HOST, b"\x00\xffnot json");
    w.net.inject(GUEST, HOST, br#"{"t":"shot","seat":0,"n":0,"shot":{"placeAngle":0,"aimAngle":0,"power":1,"spin":0}}"#);
    w.net.inject(GUEST, HOST, br#"{"t":"shot","seat":1,"n":0,"shot":{"placeAngle":0,"aimAngle":0,"power":1,"spin":0}}"#);
    w.net.inject(GUEST, HOST, &PeerMsg::Kick { reason: "mutiny".into() }.encode());
    // A stranger outside the room.
    w.net.inject("stranger", HOST, &PeerMsg::Ready { ready: true }.encode());
    // From a newer build: ignored, not refused.
    w.net.inject(GUEST, HOST, br#"{"t":"hologram","seat":1}"#);
    w.frames(2, 16);
    assert_eq!(w.ps[0].s.refused(), refused + 5, "{:?}", w.ps[0].log.iter().filter(|e| matches!(e, NetEvent::Refused { .. })).collect::<Vec<_>>());
    // And the guest refuses peer messages that don't come from the host.
    w.net.inject("stranger", GUEST, &PeerMsg::Shot { seat: 0, n: 99, shot: Shot::default() }.encode());
    w.frames(1, 16);
    assert!(w.ps[1].s.refused() >= 1);
    assert!(!w.ps[1].s.has_shot(99));
    w.play_out(20_000);
    assert_eq!(w.ps[0].hash(), w.ps[1].hash());
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn old_version_and_full_rooms_are_kicked() {
    let net = MemNet::new();
    let mut cfg = SessionConfig::new(HOST, "Hosty", "ember");
    cfg.max_players = 2;
    let mut host = Player::new(Session::host(cfg, "sand", 0), &net);
    net.connect(HOST, "Hosty", "old", "Old");
    host.frame(1);
    net.inject("old", HOST, br#"{"t":"hello","name":"Old","marble":"tide","version":1}"#);
    host.frame(2);
    assert!(host.saw(|e| matches!(e, NetEvent::Refused { from, .. } if from == "old")));
    assert!(host.saw(|e| matches!(e, NetEvent::ClosePeer { peer } if peer == "old")));
    let kick = net.log().into_iter().find(|(f, t, _)| f == HOST && t == "old").map(|(_, _, b)| PeerMsg::decode(&b).unwrap());
    // The roster went out first (TS acceptPeer), then the version kick.
    let kicks: Vec<_> = net.log().into_iter().filter(|(_, t, _)| t == "old").map(|(_, _, b)| PeerMsg::decode(&b).unwrap()).collect();
    assert!(kicks.contains(&PeerMsg::Kick { reason: reasons::VERSION.into() }), "{kick:?} {kicks:?}");
    host.s.peer_left("old", 3);
    // Two seats: a second guest fits, a third is turned away.
    net.connect(HOST, "Hosty", "a", "A");
    net.connect(HOST, "Hosty", "b", "B");
    host.frame(4);
    assert_eq!(host.s.roster().len(), 2);
    assert!(net.log().iter().any(|(_, t, b)| t == "b" && PeerMsg::decode(b).unwrap() == PeerMsg::Kick { reason: reasons::FULL.into() }));
}

/// A TS guest (no `ext`) only ever receives TS protocol messages from a Rust host.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn ts_peers_never_see_extensions() {
    let net = MemNet::new();
    let mut host = Player::new(Session::host(SessionConfig::new(HOST, "Hosty", "ember"), "desk", 0), &net);
    net.connect(HOST, "Hosty", "ts", "TS");
    host.frame(1);
    // Exactly what TS OnlineRoom.join sends.
    net.inject("ts", HOST, br#"{"t":"hello","name":"Tess","marble":"jade","version":2}"#);
    net.inject("ts", HOST, br#"{"t":"ready","ready":true}"#);
    host.frame(2);
    host.s.start(99).unwrap();
    host.frame(3);
    // The TS guest's shots and hashes, as session.ts sends them.
    for i in 0..400u64 {
        let now = 4 + i * 50;
        let (n, cur) = {
            let m = host.m.as_ref().unwrap();
            (m.shots_taken, m.current)
        };
        if cur == 1 && host.m.as_ref().unwrap().phase == Phase::Aim && !host.s.has_shot(n) {
            let shot = scripted_shot(host.m.as_ref().unwrap(), 1);
            net.inject("ts", HOST, &PeerMsg::Shot { seat: 1, n, shot }.encode());
        }
        host.frame(now);
        if host.m.as_ref().unwrap().phase == Phase::GameOver {
            break;
        }
    }
    assert!(host.m.as_ref().unwrap().shots_taken > 2);
    let to_ts: Vec<PeerMsg> = net.log().into_iter().filter(|(_, t, _)| t == "ts").map(|(_, _, b)| PeerMsg::decode(&b).unwrap()).collect();
    assert!(to_ts.iter().any(|m| matches!(m, PeerMsg::Start { .. })));
    assert!(to_ts.iter().any(|m| matches!(m, PeerMsg::Shot { seat: 0, .. })));
    assert!(!to_ts.iter().any(|m| matches!(m, PeerMsg::Shot { seat: 1, .. })), "a guest's own shot is not echoed");
    for m in &to_ts {
        assert!(m.is_core(), "sent {m:?} to a TS peer");
    }
}

/// A TS host never acks and drops a shot that arrives while it is still rolling the previous
/// one: a Rust guest keeps offering its shot until the host visibly moves past it.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn guest_of_a_ts_host_resends_until_the_host_moves_on() {
    use ringer_core::{PlayerInfo, PlayerKind};
    use ringer_net::{OnlineMatchConfig, Seats, RosterEntry};
    let net = MemNet::new();
    let ts = "ts-host";
    let mut g = Player::new(Session::guest(SessionConfig::new(GUEST, "Gus", "ember"), ts, 0), &net);
    let roster = vec![
        RosterEntry { peer_id: ts.into(), name: "Tess".into(), marble: "jade".into(), ready: true, is_host: true, is_bot: false, bot_profile: None, tag: None },
        RosterEntry { peer_id: GUEST.into(), name: "Gus".into(), marble: "ember".into(), ready: false, is_host: false, is_bot: false, bot_profile: None, tag: None },
    ];
    // What a TS host sends: roster without `ext`, then start.
    net.inject(ts, GUEST, &PeerMsg::Roster { roster, arena: "desk".into(), difficulty: None, map_seed: None, ext: None }.encode());
    let players = vec![
        PlayerInfo { id: ts.into(), name: "Tess".into(), marble: "jade".into(), kind: PlayerKind::Human, bot_profile: None },
        PlayerInfo { id: GUEST.into(), name: "Gus".into(), marble: "ember".into(), kind: PlayerKind::Human, bot_profile: None },
    ];
    // A seed where the guest (seat 1) shoots first.
    let config = (1..100)
        .map(|seed| OnlineMatchConfig { seed, arena: "desk".into(), players: players.clone(), map: Some(ringer_net::game::wire_map("desk", ringer_core::maps::Difficulty::Easy, 1)) })
        .find(|c| build_match(c).current == 1)
        .unwrap();
    net.inject(ts, GUEST, &PeerMsg::Start { config, seats: Seats(vec![(ts.into(), 0), (GUEST.into(), 1)]) }.encode());
    g.frame(10);
    g.frame(20); // shoots n=0
    let sent = |net: &MemNet| net.log().iter().filter(|(f, t, b)| f == GUEST && t == ts && matches!(PeerMsg::decode(b).unwrap(), PeerMsg::Shot { n: 0, .. })).count();
    assert_eq!(sent(&net), 1);
    g.frame(300);
    assert_eq!(sent(&net), 1, "no resend before RESEND_MS");
    g.frame(700);
    assert_eq!(sent(&net), 2, "resent to a host that never acks");
    // Only TS protocol went to the TS host.
    assert!(net.log().iter().filter(|(f, t, _)| f == GUEST && t == ts).all(|(_, _, b)| PeerMsg::decode(b).unwrap().is_core()));
    // The host shoots n=1 (or later): our n=0 got there. No more resends.
    let m = g.m.as_ref().unwrap();
    let n = m.shots_taken;
    net.inject(ts, GUEST, &PeerMsg::Shot { seat: m.current as u32, n, shot: scripted_shot(m, m.current) }.encode());
    g.frame(1400);
    g.frame(2100);
    assert_eq!(sent(&net), 2);
}

/// The versus tag rides in Hello (guest -> host) and the roster (host -> everyone); a tag that
/// does not decode is dropped by the host.
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn versus_tags_reach_both_sides_and_junk_is_dropped() {
    let tag = |level: u32| ringer_core::profile::Tag { level, aura: 1200, best: None, supporter: false }.encode();
    for (guest_tag, want) in [(Some(tag(7)), Some(tag(7))), (Some("not a tag".to_string()), None)] {
        let net = MemNet::new();
        let mut hc = SessionConfig::new(HOST, "Hosty", "ember");
        hc.tag = Some(tag(12));
        let host = Player::new(Session::host(hc, "desk", 0), &net);
        let mut w = World { net: net.clone(), ps: vec![host], now: 0 };
        net.connect(HOST, "Hosty", GUEST, "Gus");
        w.frames(1, 16);
        let mut gc = SessionConfig::new(GUEST, "Gus", "ember");
        gc.tag = guest_tag;
        w.ps.push(Player::new(Session::guest(gc, HOST, w.now), &net));
        w.frames(4, 16);
        for p in &w.ps {
            let r = p.s.roster();
            assert_eq!(r.len(), 2);
            assert_eq!(r[0].tag, Some(tag(12)), "host's tag as {} sees it", p.s.my_id());
            assert_eq!(r[1].tag, want, "guest's tag as {} sees it", p.s.my_id());
        }
    }
}
