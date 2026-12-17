//! A Rust player on the real lobby relay, with the WebSocket left to whoever runs it: relay
//! frames come in on stdin and go out on stdout, one per line. Used to prove the Rust session
//! plays TS clients through server/index.mjs (a node script owns the socket and pipes frames).
//!
//!   relay_peer host <name>          create a room, print `CODE <code>` on stderr, start when ready
//!   relay_peer guest <name> <code>  join the room
//!
//! Plays scripted shots, prints `DONE <shots> <hash>` on stderr at game over, then exits.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    native::run();
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::f64::consts::PI;
    use std::io::{BufRead, Write};
    use std::sync::mpsc::{Receiver, TryRecvError, channel};
    use std::time::{Duration, Instant};

    use ringer_core::{Match, MatchSnapshot, Phase, Shot};
    use ringer_net::game::build_match;
    use ringer_net::lobby::{LobbyClientMsg, RelayEvent};
    use ringer_net::relay::{RelayTransport, SocketEvent, TextSocket};
    use ringer_net::{Controller, NetEvent, PeerTransport, Session, SessionConfig, Stage, pump};

    struct Stdio {
        rx: Receiver<String>,
        opened: bool,
    }

    impl TextSocket for Stdio {
        fn send_text(&mut self, text: &str) {
            let mut o = std::io::stdout().lock();
            let _ = writeln!(o, "{text}");
            let _ = o.flush();
        }
        fn poll(&mut self, out: &mut Vec<SocketEvent>) {
            if !self.opened {
                self.opened = true;
                out.push(SocketEvent::Open);
            }
            loop {
                match self.rx.try_recv() {
                    Ok(t) => out.push(SocketEvent::Text(t)),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        out.push(SocketEvent::Closed);
                        break;
                    }
                }
            }
        }
        fn close(&mut self) {}
    }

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

    pub fn run() {
        let args: Vec<String> = std::env::args().collect();
        let role = args.get(1).map(String::as_str).unwrap_or("host").to_string();
        let name = args.get(2).cloned().unwrap_or_else(|| "Rusty".into());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(l) = line else { break };
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
        let mut t = RelayTransport::new(Stdio { rx, opened: false });
        let t0 = Instant::now();
        let now = || t0.elapsed().as_millis() as u64;
        let deadline = Duration::from_secs(120);

        // Lobby: welcome, then create or join.
        let mut session: Option<Session> = None;
        let mut early = Vec::new();
        while session.is_none() {
            if t0.elapsed() > deadline {
                eprintln!("FAIL lobby timeout");
                std::process::exit(2);
            }
            t.poll(&mut early);
            for e in t.take_lobby_events() {
                match e {
                    RelayEvent::Welcome { peer_id } => {
                        eprintln!("WELCOME {peer_id}");
                        if role == "host" {
                            t.request(&LobbyClientMsg::create("Interop ring", &name, "desk", 2, false));
                        } else {
                            t.request(&LobbyClientMsg::join_code(&args[3], &name));
                        }
                    }
                    RelayEvent::Created(room) => {
                        eprintln!("CODE {}", room.code);
                        let mut cfg = SessionConfig::new(t.client.peer_id.as_deref().unwrap(), &name, "volt");
                        cfg.secret = 0x1234_5678;
                        session = Some(Session::host(cfg, "desk", now()));
                    }
                    RelayEvent::Joined { host_id, .. } => {
                        eprintln!("JOINED host {host_id}");
                        let cfg = SessionConfig::new(t.client.peer_id.as_deref().unwrap(), &name, "volt");
                        session = Some(Session::guest(cfg, &host_id, now()));
                    }
                    RelayEvent::Error { message } => {
                        eprintln!("FAIL relay error: {message}");
                        std::process::exit(2);
                    }
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut s = session.unwrap();
        // Membership seen before the session existed (none expected, but don't lose it).
        for e in early {
            if let ringer_net::LinkEvent::Up { peer, name } = e {
                s.peer_joined(&peer, &name, now());
            }
        }

        let mut m: Option<Match> = None;
        let mut sync: Option<MatchSnapshot> = None;
        let mut ready_sent = false;
        let mut desyncs = 0;
        let mut syncs = 0;
        let mut done_at: Option<Instant> = None;
        loop {
            if t0.elapsed() > deadline {
                eprintln!("FAIL match timeout at {:?}", m.as_ref().map(|m| m.shots_taken));
                std::process::exit(3);
            }
            let evs = pump(&mut s, &mut t, now());
            t.apply(&evs);
            for e in evs {
                match e {
                    NetEvent::RosterChanged => {
                        if s.is_host() && s.can_start() {
                            let c = s.start(424_242).unwrap();
                            eprintln!("START seed {} players {}", c.seed, c.players.len());
                        } else if !s.is_host() && !ready_sent {
                            ready_sent = true;
                            s.set_ready(true);
                        }
                    }
                    NetEvent::Started { config, my_seat, .. } => {
                        eprintln!("STARTED seed {} seat {my_seat:?}", config.seed);
                        let mut nm = build_match(&config);
                        nm.start();
                        nm.drain_events();
                        s.observe(&nm);
                        m = Some(nm);
                    }
                    NetEvent::ApplySnapshot { snapshot } => {
                        syncs += 1;
                        sync = Some(snapshot);
                    }
                    NetEvent::Desync { seat, n } => {
                        desyncs += 1;
                        eprintln!("DESYNC seat {seat} n {n}");
                    }
                    NetEvent::Refused { from, why } => eprintln!("REFUSED {from}: {why}"),
                    NetEvent::Kicked { reason } | NetEvent::HostLost { reason } => {
                        eprintln!("FAIL {reason}");
                        std::process::exit(4);
                    }
                    NetEvent::SeatLost { seat } => eprintln!("SEATLOST {seat}"),
                    _ => {}
                }
            }
            if let Some(m) = m.as_mut() {
                if m.phase == Phase::Rolling {
                    m.finish_shot();
                    m.drain_events();
                    s.observe(m);
                }
                if let Some(snap) = sync.take() {
                    m.restore(&snap);
                    s.observe(m);
                }
                if m.phase == Phase::Aim && s.stage() == Stage::Playing {
                    let seat = m.current as u32;
                    match s.controller_for(seat) {
                        Controller::Local | Controller::Bot => {
                            if s.can_shoot(seat) {
                                let shot = scripted_shot(m, seat as usize);
                                s.submit_shot(seat, shot);
                                m.shoot(&shot);
                            }
                        }
                        Controller::Remote => {
                            if let Some((_, shot)) = s.take_shot(m.shots_taken) {
                                m.shoot(&shot);
                            }
                        }
                    }
                }
                if m.phase == Phase::GameOver && done_at.is_none() {
                    done_at = Some(Instant::now());
                    eprintln!("DONE {} {} desyncs {desyncs} syncs {syncs} refused {}", m.shots_taken, m.hash(), s.refused());
                }
            }
            // Linger so the last hash / shot reaches the other side.
            if done_at.is_some_and(|d| d.elapsed() > Duration::from_millis(1500)) {
                t.request(&LobbyClientMsg::Leave);
                std::process::exit(0);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
