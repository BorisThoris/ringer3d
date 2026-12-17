//! The online session: a sans-io state machine that speaks the TS game's peer protocol.
//!
//! Topology is the TS one, a star: guests talk only to the host; the host validates, relays and
//! is the authority on desyncs (it sends its own settled match to a guest whose hash differs).
//! Every peer simulates every shot itself with `ringer_core::Match`; only raw shots travel.
//!
//! Input: received bytes, link up/down notices and the time (ms, any monotonic origin), plus
//! calls from the game (`observe` after the match settles, `submit_shot`, lobby actions).
//! Output: `drain_outgoing` (bytes for a peer id) and `drain_events` (what the game should do).
//! No sockets, no clock, no randomness: the caller supplies seeds and the host secret.
//!
//! What it adds to the TS behaviour (all in `NetEvent`s and Rust-only messages a TS peer never
//! receives): a reconnect grace period before a seat is handed to a bot, seat resume with a
//! token, shot acks, forfeits, rematches, ping-based silence detection, and validation of
//! shots that arrive before the host has caught up (held until the host settles there).

use std::collections::{BTreeMap, BTreeSet};

use ringer_core::maps::Difficulty;
use ringer_core::rng::hash_string;
use ringer_core::{Match, MatchSnapshot, Phase, PlayerInfo, PlayerKind, Shot};

use crate::game::wire_map;
use crate::wire::{AimPreview, EXT_VERSION, OnlineMatchConfig, PROTOCOL_VERSION, PeerMsg, Resume, RosterEntry, Seats};

pub type PeerId = String;

/// The TS client's texts, so a TS player sees the same reasons from a Rust host.
pub mod reasons {
    pub const VERSION: &str = "Your game version is different from the host's. Update and try again.";
    pub const STARTED: &str = "That match already started.";
    pub const FULL: &str = "That room is full.";
    pub const REMOVED: &str = "The host removed you from the room.";
    pub const HOST_LEFT: &str = "The host left the match.";
    pub const ROOM_CLOSED: &str = "The host closed the room.";
}

/// Seats a room can hold (room.ts MAX_PLAYERS).
pub const MAX_PLAYERS: usize = 4;
/// Distinct shooters handed out when two players picked the same marble (room.ts SHOOTER_POOL).
pub const SHOOTER_POOL: [&str; 8] = ["ember", "tide", "jade", "volt", "rime", "nova", "ironside", "pip"];
/// The profile of the bot that takes a lost seat (room.ts dropPeer).
pub const LOST_SEAT_BOT: &str = "skilled";
/// Remote aim previews go out at most this often (session.ts sendAim).
pub const AIM_INTERVAL_MS: u64 = 90;
/// Guest of a TS host (no acks): resend our unconfirmed shots this often. A TS host drops a
/// shot that arrives while it is still rolling the previous one, and ignores duplicates.
pub const RESEND_MS: u64 = 600;
const HASH_KEEP: usize = 256;
const HOLD_MAX: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Host,
    Guest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Lobby,
    Playing,
    /// The match ended (game over or forfeit); a rematch can start it again.
    Over,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controller {
    /// This device's player.
    Local,
    /// This device runs a bot for it (host only: bot seats and lost seats).
    Bot,
    /// Shots arrive over the network.
    Remote,
}

#[derive(Clone, Debug)]
pub struct SessionConfig {
    pub my_id: PeerId,
    pub name: String,
    pub marble: String,
    /// Host: seats in the room, 2..=4.
    pub max_players: usize,
    /// How long a dropped player keeps their seat before the host's bot takes it.
    pub reconnect_grace_ms: u64,
    /// No traffic for this long from a peer that pings (Rust peers, and any host): treat as dropped.
    pub silence_ms: u64,
    pub ping_every_ms: u64,
    /// Someone who joins a running match has this long to present a resume token.
    pub resume_wait_ms: u64,
    /// Host: secret that resume tokens are derived from (supply something random).
    pub secret: u64,
    /// This player's versus tag (`ringer_core::profile::Tag::encode`), shown to the others.
    pub tag: Option<String>,
}

/// A versus tag as the host passes it on: only one that decodes (anything else is dropped).
pub fn valid_tag(t: Option<&str>) -> Option<String> {
    t.filter(|t| ringer_core::profile::Tag::decode(t).is_some()).map(str::to_string)
}

impl SessionConfig {
    pub fn new(my_id: &str, name: &str, marble: &str) -> Self {
        SessionConfig {
            my_id: my_id.into(),
            name: name.into(),
            marble: marble.into(),
            max_players: MAX_PLAYERS,
            reconnect_grace_ms: 20_000,
            silence_ms: 10_000,
            ping_every_ms: 2_000,
            resume_wait_ms: 3_000,
            secret: 0,
            tag: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum NetEvent {
    /// The roster or the level changed (read `roster()`, `arena()`, `level()`).
    RosterChanged,
    /// Host: tell the matchmaker (relay `update`, Steam lobby data).
    RoomUpdate { players: u32, started: bool, arena: String },
    /// Build a `Match` from `config` (`game::build_match`), call `start()` on it and `observe` it.
    /// `resumed`: we came back into a running match; a snapshot follows.
    Started { config: OnlineMatchConfig, seats: Seats, my_seat: Option<u32>, resumed: bool },
    /// A remote shot for `n` is waiting: `take_shot(n)` when the match has `shots_taken == n`.
    RemoteShot { n: u32, seat: u32 },
    Aim { seat: u32, aim: AimPreview },
    Emote { seat: u32, id: String },
    /// Guest: restore this snapshot once the match isn't rolling, then `observe` it.
    ApplySnapshot { snapshot: MatchSnapshot },
    /// Host: a guest's hash differed; it is being resynced.
    Desync { seat: u32, n: u32 },
    /// A link went quiet or dropped; the grace period runs.
    PeerStalled { peer: PeerId, seat: Option<u32> },
    /// The link is back before the grace ran out.
    PeerRecovered { peer: PeerId, seat: Option<u32> },
    /// The player is gone: the host's bot plays the seat from now on.
    SeatLost { seat: u32 },
    /// A lost seat's player came back.
    SeatBack { seat: u32 },
    Forfeit { seat: u32 },
    /// Ended by forfeits (a normal game over comes from the `Match` itself).
    MatchOver { winners: Vec<u32> },
    /// Rematch votes so far (seats).
    Rematch { votes: Vec<u32> },
    /// The host removed us (or refused us).
    Kicked { reason: String },
    /// Guest: the host is gone; the match is over for us.
    HostLost { reason: String },
    /// The transport should close this link (after flushing what is queued for it).
    ClosePeer { peer: PeerId },
    /// A message was refused (malformed, wrong version, wrong sender, illegal).
    Refused { from: PeerId, why: String },
    /// The host accepted our shot `n`.
    ShotAcked { n: u32 },
    Rtt { ms: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Outgoing {
    pub to: PeerId,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
struct Peer {
    /// Speaks the Rust extensions.
    ext: bool,
    up: bool,
    /// Down because it went quiet (its state is intact), not because the link dropped.
    quiet: bool,
    last_heard: u64,
    down_since: Option<u64>,
    joined_at: u64,
    hello: bool,
    /// When the host last sent this peer the whole match (to skip a duplicate on its hello).
    resumed_at: Option<u64>,
}

impl Peer {
    fn new(now: u64) -> Self {
        Peer { ext: false, up: true, quiet: false, last_heard: now, down_since: None, joined_at: now, hello: false, resumed_at: None }
    }
}

#[derive(Clone, Debug)]
struct Settled {
    n: u32,
    current: u32,
    phase: Phase,
    snapshot: MatchSnapshot,
}

pub struct Session {
    role: Role,
    cfg: SessionConfig,
    stage: Stage,
    host_id: Option<PeerId>,
    host_ext: bool,
    peers: BTreeMap<PeerId, Peer>,
    roster: Vec<RosterEntry>,
    arena: String,
    difficulty: Difficulty,
    map_seed: u32,
    config: Option<OnlineMatchConfig>,
    seats: Seats,
    my_seat: Option<u32>,
    settled: Option<Settled>,
    rolling: bool,
    hashes: BTreeMap<u32, String>,
    pending_hashes: Vec<(u32, u32, String)>,
    needs_sync: BTreeSet<u32>,
    incoming: BTreeMap<u32, (u32, Shot)>,
    held: BTreeMap<u32, (u32, Shot)>,
    history: BTreeMap<u32, (u32, Shot)>,
    lost: BTreeSet<u32>,
    forfeited: BTreeSet<u32>,
    votes: BTreeSet<u32>,
    unacked: Option<u32>,
    /// Guest: our shots the host hasn't visibly taken yet (n, seat, shot).
    unconfirmed: Vec<(u32, u32, Shot)>,
    last_resend: u64,
    my_token: Option<Resume>,
    resuming: bool,
    bot_counter: u32,
    last_ping: u64,
    last_aim: Option<u64>,
    now: u64,
    refused: u32,
    out: Vec<Outgoing>,
    events: Vec<NetEvent>,
}

impl Session {
    fn blank(role: Role, cfg: SessionConfig, arena: &str, now: u64) -> Self {
        Session {
            role,
            cfg,
            stage: Stage::Lobby,
            host_id: None,
            host_ext: false,
            peers: BTreeMap::new(),
            roster: Vec::new(),
            arena: arena.into(),
            difficulty: Difficulty::Medium,
            map_seed: 1,
            config: None,
            seats: Seats::default(),
            my_seat: None,
            settled: None,
            rolling: false,
            hashes: BTreeMap::new(),
            pending_hashes: Vec::new(),
            needs_sync: BTreeSet::new(),
            incoming: BTreeMap::new(),
            held: BTreeMap::new(),
            history: BTreeMap::new(),
            lost: BTreeSet::new(),
            forfeited: BTreeSet::new(),
            votes: BTreeSet::new(),
            unacked: None,
            unconfirmed: Vec::new(),
            last_resend: now,
            my_token: None,
            resuming: false,
            bot_counter: 0,
            last_ping: now,
            last_aim: None,
            now,
            refused: 0,
            out: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Host a room (after the matchmaker created it).
    pub fn host(cfg: SessionConfig, arena: &str, now: u64) -> Self {
        let mut s = Session::blank(Role::Host, cfg, arena, now);
        s.cfg.max_players = s.cfg.max_players.clamp(2, MAX_PLAYERS);
        s.roster.push(RosterEntry { peer_id: s.cfg.my_id.clone(), name: s.cfg.name.clone(), marble: s.cfg.marble.clone(), ready: true, is_host: true, is_bot: false, bot_profile: None, tag: valid_tag(s.cfg.tag.as_deref()) });
        s
    }

    /// Join a room whose host is `host_id` (after the matchmaker joined it). Sends `hello`.
    pub fn guest(cfg: SessionConfig, host_id: &str, now: u64) -> Self {
        let mut s = Session::blank(Role::Guest, cfg, "culdesac", now);
        s.host_id = Some(host_id.into());
        s.peers.insert(host_id.into(), Peer::new(now));
        s.send_hello(None);
        s
    }

    // ---- Accessors ---------------------------------------------------------------------
    pub fn role(&self) -> Role {
        self.role
    }
    pub fn is_host(&self) -> bool {
        self.role == Role::Host
    }
    pub fn stage(&self) -> Stage {
        self.stage
    }
    pub fn my_id(&self) -> &str {
        &self.cfg.my_id
    }
    pub fn my_seat(&self) -> Option<u32> {
        self.my_seat
    }
    pub fn roster(&self) -> &[RosterEntry] {
        &self.roster
    }
    pub fn arena(&self) -> &str {
        &self.arena
    }
    pub fn level(&self) -> (Difficulty, u32) {
        (self.difficulty, self.map_seed)
    }
    pub fn config(&self) -> Option<&OnlineMatchConfig> {
        self.config.as_ref()
    }
    pub fn seats(&self) -> &Seats {
        &self.seats
    }
    pub fn lost_seats(&self) -> &BTreeSet<u32> {
        &self.lost
    }
    pub fn forfeited(&self) -> &BTreeSet<u32> {
        &self.forfeited
    }
    pub fn rematch_votes(&self) -> &BTreeSet<u32> {
        &self.votes
    }
    /// Guest: the token that takes our seat back after a reconnect (Rust hosts send one).
    pub fn resume_token(&self) -> Option<&Resume> {
        self.my_token.as_ref()
    }
    /// Messages refused so far.
    pub fn refused(&self) -> u32 {
        self.refused
    }
    pub fn peer_up(&self, peer: &str) -> bool {
        self.peers.get(peer).is_some_and(|p| p.up)
    }

    pub fn drain_outgoing(&mut self) -> Vec<Outgoing> {
        std::mem::take(&mut self.out)
    }
    pub fn drain_events(&mut self) -> Vec<NetEvent> {
        std::mem::take(&mut self.events)
    }

    /// Who plays `seat` on this device (session.ts controllerFor).
    pub fn controller_for(&self, seat: u32) -> Controller {
        if self.my_seat == Some(seat) {
            return Controller::Local;
        }
        let bot = self.config.as_ref().and_then(|c| c.players.get(seat as usize)).is_some_and(|p| p.kind == PlayerKind::Bot);
        if self.is_host() && (bot || self.lost.contains(&seat)) { Controller::Bot } else { Controller::Remote }
    }

    /// The bot profile for a seat this device plays as a bot (session.ts botProfileFor).
    pub fn bot_profile_for(&self, seat: u32) -> String {
        let p = self.config.as_ref().and_then(|c| c.players.get(seat as usize));
        match p.and_then(|p| p.bot_profile.clone()) {
            Some(b) => b,
            None if self.lost.contains(&seat) => LOST_SEAT_BOT.into(),
            None => "casual".into(),
        }
    }

    // ---- Sending -----------------------------------------------------------------------
    fn send_to(&mut self, to: &str, msg: &PeerMsg) {
        let ext = self.peers.get(to).is_some_and(|p| p.ext) || (Some(to) == self.host_id.as_deref() && self.host_ext);
        if !msg.is_core() && !ext {
            return;
        }
        self.out.push(Outgoing { to: to.into(), bytes: msg.encode() });
    }

    /// Host: to every connected peer except the one in `except` seat.
    fn broadcast(&mut self, msg: &PeerMsg, except: Option<u32>) {
        let to: Vec<PeerId> = self.peers.iter().filter(|(_, p)| p.up).map(|(id, _)| id.clone()).collect();
        let bytes = msg.encode();
        for id in to {
            if except.is_some() && self.seats.get(&id) == except {
                continue;
            }
            if !msg.is_core() && !self.peers[&id].ext {
                continue;
            }
            self.out.push(Outgoing { to: id, bytes: bytes.clone() });
        }
    }

    fn to_host(&mut self, msg: &PeerMsg) {
        if let Some(h) = self.host_id.clone() {
            self.send_to(&h, msg);
        }
    }

    fn refuse(&mut self, from: &str, why: impl Into<String>) {
        self.refused += 1;
        self.events.push(NetEvent::Refused { from: from.into(), why: why.into() });
    }

    fn kick(&mut self, peer: &str, reason: &str) {
        let msg = PeerMsg::Kick { reason: reason.into() };
        self.out.push(Outgoing { to: peer.into(), bytes: msg.encode() });
        self.events.push(NetEvent::ClosePeer { peer: peer.into() });
        self.peers.remove(peer);
        if self.stage == Stage::Lobby && self.roster.iter().any(|r| r.peer_id == peer) {
            self.roster.retain(|r| r.peer_id != peer);
            self.push_roster();
        }
    }

    /// Host: a shot is in flight or about to be fired, so the settled snapshot is about to change.
    fn busy(&self) -> bool {
        self.rolling || self.settled.as_ref().is_some_and(|s| self.incoming.contains_key(&s.n))
    }

    fn send_hello(&mut self, resume: Option<Resume>) {
        let msg = PeerMsg::Hello { name: self.cfg.name.clone(), marble: self.cfg.marble.clone(), version: PROTOCOL_VERSION, ext: Some(EXT_VERSION), resume, tag: self.cfg.tag.clone() };
        // hello is core: always goes out.
        self.to_host(&msg);
    }

    fn token_for(&self, seat: u32) -> String {
        let seed = self.config.as_ref().map(|c| c.seed).unwrap_or(0);
        format!("{:08x}{:08x}", hash_string(&format!("{}:{seat}:{seed}", self.cfg.secret)), hash_string(&format!("{seed}:{seat}:{}", self.cfg.secret)))
    }

    // ---- Links ---------------------------------------------------------------------------
    /// A peer joined the room or its link came up (relay `peer-joined`, Steam lobby enter).
    pub fn peer_joined(&mut self, peer: &str, _name: &str, now: u64) {
        self.now = now;
        if peer == self.cfg.my_id || self.stage == Stage::Closed {
            return;
        }
        match self.role {
            Role::Host => {
                if let Some(seat) = self.seats.get(peer).filter(|_| self.stage != Stage::Lobby) {
                    let p = self.peers.entry(peer.into()).or_insert_with(|| Peer::new(now));
                    p.up = true;
                    p.last_heard = now;
                    self.resume_seat(peer, seat, true);
                    return;
                }
                if self.stage != Stage::Lobby {
                    // Wait for a hello with a resume token (tick() kicks if none comes).
                    self.peers.insert(peer.into(), Peer::new(now));
                    return;
                }
                if self.roster.len() >= self.cfg.max_players {
                    self.peers.insert(peer.into(), Peer::new(now));
                    self.kick(peer, reasons::FULL);
                    return;
                }
                self.peers.insert(peer.into(), Peer::new(now));
                self.roster.push(RosterEntry { peer_id: peer.into(), name: _name.into(), marble: "tide".into(), ready: false, is_host: false, is_bot: false, bot_profile: None, tag: None });
                self.push_roster();
            }
            Role::Guest => {
                if Some(peer) != self.host_id.as_deref() {
                    return;
                }
                let was_down = self.peers.get(peer).is_some_and(|p| !p.up);
                let p = self.peers.entry(peer.into()).or_insert_with(|| Peer::new(now));
                p.up = true;
                p.quiet = false;
                p.down_since = None;
                p.last_heard = now;
                if was_down {
                    // A new link: introduce ourselves again and claim our seat back.
                    self.resuming = self.stage != Stage::Lobby;
                    let resume = self.my_token.clone().or_else(|| self.my_seat.map(|seat| Resume { seat, token: String::new() }));
                    self.send_hello(if self.resuming { resume } else { None });
                    self.events.push(NetEvent::PeerRecovered { peer: peer.into(), seat: None });
                }
            }
        }
    }

    /// A peer left the room or its link dropped (relay `peer-left`, Steam lobby leave).
    pub fn peer_left(&mut self, peer: &str, now: u64) {
        self.now = now;
        match self.role {
            Role::Host => {
                if self.stage == Stage::Lobby || self.seats.get(peer).is_none() {
                    // room.ts dropPeer before the start: off the roster.
                    if self.peers.remove(peer).is_some() || self.roster.iter().any(|r| r.peer_id == peer) {
                        self.roster.retain(|r| r.peer_id != peer);
                        if self.stage == Stage::Lobby {
                            self.push_roster();
                        }
                    }
                    return;
                }
                self.mark_down(peer, now, false);
            }
            Role::Guest => {
                if Some(peer) == self.host_id.as_deref() {
                    self.mark_down(peer, now, false);
                }
            }
        }
    }

    /// The relay closed the room (the host left it).
    pub fn room_closed(&mut self) {
        if self.role == Role::Guest && self.stage != Stage::Closed {
            self.stage = Stage::Closed;
            self.events.push(NetEvent::HostLost { reason: reasons::ROOM_CLOSED.into() });
        }
    }

    /// The whole transport went away (relay socket closed): every link is down.
    pub fn transport_lost(&mut self, now: u64) {
        let ids: Vec<PeerId> = self.peers.keys().cloned().collect();
        for id in ids {
            self.peer_left(&id, now);
        }
    }

    /// Guest: back on a new connection with a new peer id (e.g. a new relay socket): claim the
    /// seat with the resume token. The host must be reachable at `host_id` again.
    pub fn rejoin(&mut self, new_my_id: &str, host_id: &str, now: u64) {
        if self.role != Role::Guest {
            return;
        }
        self.cfg.my_id = new_my_id.into();
        self.host_id = Some(host_id.into());
        if self.stage == Stage::Closed {
            self.stage = if self.config.is_some() { Stage::Playing } else { Stage::Lobby };
        }
        let mut p = Peer::new(now);
        p.ext = self.host_ext;
        self.peers.clear();
        self.peers.insert(host_id.into(), p);
        self.resuming = self.stage != Stage::Lobby;
        let resume = if self.resuming { self.my_token.clone() } else { None };
        self.send_hello(resume);
    }

    fn mark_down(&mut self, peer: &str, now: u64, quiet: bool) {
        let Some(p) = self.peers.get_mut(peer) else { return };
        if !p.up {
            return;
        }
        p.up = false;
        p.quiet = quiet;
        p.down_since = Some(now);
        let seat = self.seats.get(peer);
        self.events.push(NetEvent::PeerStalled { peer: peer.into(), seat });
    }

    fn lose_seat(&mut self, seat: u32) {
        if !self.lost.insert(seat) {
            return;
        }
        self.held.retain(|_, (s, _)| *s != seat);
        self.broadcast(&PeerMsg::SeatLost { seat, bot_profile: LOST_SEAT_BOT.into() }, None);
        self.events.push(NetEvent::SeatLost { seat });
    }

    /// Host: `peer` holds `seat` again. `fresh`: a new link (the client may have restarted), so
    /// it gets the whole match (`start` + snapshot); otherwise only a resync.
    fn resume_seat(&mut self, peer: &str, seat: u32, fresh: bool) {
        if let Some(p) = self.peers.get_mut(peer) {
            p.up = true;
            p.quiet = false;
            p.down_since = None;
            p.hello = true;
        }
        if self.lost.contains(&seat) && !self.forfeited.contains(&seat) {
            self.lost.remove(&seat);
            self.broadcast(&PeerMsg::SeatBack { seat }, None);
            self.events.push(NetEvent::SeatBack { seat });
        } else {
            self.events.push(NetEvent::PeerRecovered { peer: peer.into(), seat: Some(seat) });
        }
        if fresh {
            if let Some(p) = self.peers.get_mut(peer) {
                p.resumed_at = Some(self.now);
            }
        }
        if fresh && let Some(config) = self.config.clone() {
            let seats = self.seats.clone();
            self.send_to(peer, &PeerMsg::Start { config, seats });
            let token = self.token_for(seat);
            self.send_to(peer, &PeerMsg::ResumeToken { seat, token });
            for s in self.lost.clone() {
                self.send_to(peer, &PeerMsg::SeatLost { seat: s, bot_profile: LOST_SEAT_BOT.into() });
            }
        }
        if self.busy() || self.settled.is_none() {
            self.needs_sync.insert(seat);
        } else {
            self.send_sync(seat);
        }
    }

    // ---- Lobby (host) --------------------------------------------------------------------
    fn push_roster(&mut self) {
        let msg = PeerMsg::Roster { roster: self.roster.clone(), arena: self.arena.clone(), difficulty: Some(self.difficulty), map_seed: Some(self.map_seed), ext: Some(EXT_VERSION) };
        self.broadcast(&msg, None);
        self.room_update();
        self.events.push(NetEvent::RosterChanged);
    }

    fn room_update(&mut self) {
        self.events.push(NetEvent::RoomUpdate { players: self.roster.len() as u32, started: self.stage != Stage::Lobby, arena: self.arena.clone() });
    }

    pub fn add_bot(&mut self, profile: &str, name: &str, marble: &str) -> bool {
        if !self.is_host() || self.stage != Stage::Lobby || self.roster.len() >= self.cfg.max_players {
            return false;
        }
        self.bot_counter += 1;
        self.roster.push(RosterEntry { peer_id: format!("bot-{}", self.bot_counter), name: name.into(), marble: marble.into(), ready: true, is_host: false, is_bot: true, bot_profile: Some(profile.into()), tag: None });
        self.push_roster();
        true
    }

    pub fn remove_entry(&mut self, peer: &str) {
        if !self.is_host() || self.stage != Stage::Lobby || peer == self.cfg.my_id {
            return;
        }
        if !peer.starts_with("bot-") && self.peers.contains_key(peer) {
            self.kick(peer, reasons::REMOVED);
        }
        self.roster.retain(|r| r.peer_id != peer);
        self.push_roster();
    }

    pub fn set_arena(&mut self, arena: &str) {
        if self.is_host() && self.stage == Stage::Lobby {
            self.arena = arena.into();
            self.push_roster();
        }
    }

    pub fn set_level(&mut self, difficulty: Difficulty, map_seed: u32) {
        if self.is_host() && self.stage == Stage::Lobby {
            self.difficulty = difficulty;
            self.map_seed = map_seed;
            self.push_roster();
        }
    }

    /// Guest: tell the host we're ready (or not).
    pub fn set_ready(&mut self, ready: bool) {
        if self.role == Role::Guest && self.stage == Stage::Lobby {
            self.to_host(&PeerMsg::Ready { ready });
        }
    }

    pub fn can_start(&self) -> bool {
        self.is_host() && self.stage == Stage::Lobby && self.roster.len() >= 2 && self.roster.iter().all(|r| r.ready)
    }

    /// Host: lock the roster and start the match for everyone (room.ts start). `seed` is the
    /// match seed (TS: `(Math.random() * 2 ** 31) | 0`).
    pub fn start(&mut self, seed: u32) -> Option<OnlineMatchConfig> {
        if !self.can_start() {
            return None;
        }
        let mut seats = Seats::default();
        let mut used = BTreeSet::new();
        let players: Vec<PlayerInfo> = self
            .roster
            .iter()
            .enumerate()
            .map(|(i, r)| {
                seats.insert(&r.peer_id, i as u32);
                let mut marble = r.marble.clone();
                if used.contains(&marble) {
                    marble = SHOOTER_POOL.iter().find(|m| !used.contains(**m)).map(|m| m.to_string()).unwrap_or(marble);
                }
                used.insert(marble.clone());
                PlayerInfo { id: r.peer_id.clone(), name: r.name.clone(), marble, kind: if r.is_bot { PlayerKind::Bot } else { PlayerKind::Human }, bot_profile: r.bot_profile.clone() }
            })
            .collect();
        let map = wire_map(&self.arena, self.difficulty, self.map_seed);
        let config = OnlineMatchConfig { seed: seed as i64, arena: self.arena.clone(), players, map: Some(map) };
        self.seats = seats;
        self.my_seat = self.seats.get(&self.cfg.my_id);
        self.begin(config.clone(), false);
        Some(config)
    }

    /// Host, after a match: every human still here wants another (bots always do).
    pub fn rematch_ready(&self) -> bool {
        if !self.is_host() || self.stage != Stage::Over {
            return false;
        }
        let Some(c) = &self.config else { return false };
        (0..c.players.len() as u32).all(|seat| self.votes.contains(&seat) || self.controller_for(seat) == Controller::Bot || self.seats.peer_of(seat).is_some_and(|p| !self.peer_up(p) && p != self.cfg.my_id))
    }

    /// Host: same seats, same map, a new seed.
    pub fn start_rematch(&mut self, seed: u32) -> Option<OnlineMatchConfig> {
        if !self.rematch_ready() {
            return None;
        }
        let mut config = self.config.clone()?;
        config.seed = seed as i64;
        // Players who forfeited or dropped but are connected again play their own seat.
        let back: Vec<u32> = self.lost.iter().copied().filter(|s| self.seats.peer_of(*s).is_some_and(|p| self.peer_up(p))).collect();
        for seat in back {
            self.lost.remove(&seat);
        }
        self.begin(config.clone(), false);
        Some(config)
    }

    fn begin(&mut self, config: OnlineMatchConfig, resumed: bool) {
        self.reset_match();
        self.config = Some(config.clone());
        self.stage = Stage::Playing;
        if self.is_host() {
            let seats = self.seats.clone();
            self.broadcast(&PeerMsg::Start { config: config.clone(), seats }, None);
            let guests: Vec<(PeerId, u32)> = self.seats.0.iter().filter(|(p, _)| *p != self.cfg.my_id && self.peers.contains_key(p)).cloned().collect();
            for (peer, seat) in guests {
                let token = self.token_for(seat);
                self.send_to(&peer, &PeerMsg::ResumeToken { seat, token });
            }
            for seat in self.lost.clone() {
                self.broadcast(&PeerMsg::SeatLost { seat, bot_profile: LOST_SEAT_BOT.into() }, None);
            }
            self.room_update();
        }
        self.events.push(NetEvent::Started { config, seats: self.seats.clone(), my_seat: self.my_seat, resumed });
    }

    fn reset_match(&mut self) {
        self.settled = None;
        self.rolling = false;
        self.hashes.clear();
        self.pending_hashes.clear();
        self.needs_sync.clear();
        self.incoming.clear();
        self.held.clear();
        self.history.clear();
        self.forfeited.clear();
        self.votes.clear();
        self.unacked = None;
        self.unconfirmed.clear();
    }

    /// Guest: the host is visibly at `n` or later, so our shots before `n` arrived.
    fn confirmed_before(&mut self, n: u32) {
        self.unconfirmed.retain(|(k, _, _)| *k >= n);
    }

    // ---- Play ----------------------------------------------------------------------------
    /// Call whenever the match has settled: after `start()`, after every shot resolves, after
    /// restoring a snapshot. Records the hash; a guest reports it to the host; the host checks
    /// waiting hashes, releases held shots and sends owed resyncs.
    pub fn observe(&mut self, m: &Match) {
        if self.stage != Stage::Playing && self.stage != Stage::Over {
            return;
        }
        if m.phase == Phase::Rolling {
            self.rolling = true;
            return;
        }
        let n = m.shots_taken;
        let hash = m.hash();
        self.settled = Some(Settled { n, current: m.current as u32, phase: m.phase, snapshot: m.snapshot() });
        self.rolling = false;
        self.hashes.insert(n, hash.clone());
        while self.hashes.len() > HASH_KEEP {
            let first = *self.hashes.keys().next().unwrap();
            self.hashes.remove(&first);
        }
        self.history.retain(|k, _| *k + HASH_KEEP as u32 > n);
        if m.phase == Phase::GameOver && self.stage == Stage::Playing {
            self.stage = Stage::Over;
            if self.is_host() {
                self.room_update();
            }
        }
        match self.role {
            Role::Guest => {
                if n > 0 {
                    self.to_host(&PeerMsg::Hash { n, hash });
                }
                self.incoming.retain(|k, _| *k >= n);
            }
            Role::Host => {
                let pending = std::mem::take(&mut self.pending_hashes);
                for (seat, hn, h) in pending {
                    if self.hashes.contains_key(&hn) {
                        self.check_hash(seat, hn, &h);
                    } else if hn > n {
                        self.pending_hashes.push((seat, hn, h));
                    }
                }
                self.held.retain(|k, _| *k >= n);
                if let Some((seat, shot)) = self.held.remove(&n) {
                    self.consider_shot(seat, n, shot);
                }
                for seat in std::mem::take(&mut self.needs_sync) {
                    self.send_sync(seat);
                }
            }
        }
    }

    /// The match is at `n` and it's `seat`'s turn: may this device shoot for it now?
    pub fn can_shoot(&self, seat: u32) -> bool {
        let Some(s) = &self.settled else { return false };
        self.stage == Stage::Playing && !self.rolling && s.phase == Phase::Aim && s.current == seat && matches!(self.controller_for(seat), Controller::Local | Controller::Bot) && !self.incoming.contains_key(&s.n)
    }

    /// This device shoots for `seat` (its player, or the host's bot). Sends the raw shot; the
    /// game then calls `Match::shoot` with the same value. False if it isn't this device's shot.
    pub fn submit_shot(&mut self, seat: u32, shot: Shot) -> bool {
        if !self.can_shoot(seat) {
            return false;
        }
        let n = self.settled.as_ref().unwrap().n;
        let msg = PeerMsg::Shot { seat, n, shot };
        self.rolling = true;
        if self.is_host() {
            self.history.insert(n, (seat, shot));
            self.broadcast(&msg, None);
        } else {
            self.unacked = Some(n);
            if self.unconfirmed.len() >= 16 {
                self.unconfirmed.remove(0);
            }
            self.unconfirmed.push((n, seat, shot));
            self.last_resend = self.now;
            self.to_host(&msg);
        }
        true
    }

    /// The remote shot for `n`, if it has arrived. The game fires it (`Match::shoot`).
    pub fn take_shot(&mut self, n: u32) -> Option<(u32, Shot)> {
        let s = self.settled.as_ref()?;
        if self.rolling || s.n != n || s.phase != Phase::Aim {
            return None;
        }
        let (seat, shot) = self.incoming.remove(&n)?;
        self.rolling = true;
        Some((seat, shot))
    }

    /// Is a remote shot waiting for `n` (the TS session fast-forwards when it is behind)?
    pub fn has_shot(&self, n: u32) -> bool {
        self.incoming.contains_key(&n)
    }

    /// Share the local player's aim (throttled like the TS client).
    pub fn send_aim(&mut self, aim: AimPreview, now: u64) {
        let Some(seat) = self.my_seat else { return };
        if self.settled.as_ref().is_none_or(|s| s.current != seat) || self.stage != Stage::Playing {
            return;
        }
        if self.last_aim.is_some_and(|t| now < t + AIM_INTERVAL_MS) {
            return;
        }
        self.last_aim = Some(now);
        let msg = PeerMsg::Aim { seat, aim };
        if self.is_host() { self.broadcast(&msg, None) } else { self.to_host(&msg) }
    }

    pub fn emote(&mut self, id: &str) {
        let Some(seat) = self.my_seat else { return };
        let msg = PeerMsg::Emote { seat, id: id.into() };
        if self.is_host() { self.broadcast(&msg, None) } else { self.to_host(&msg) }
    }

    /// Give up our seat. A guest needs a Rust host for this (a TS host only sees us leave).
    pub fn forfeit(&mut self) -> bool {
        let Some(seat) = self.my_seat else { return false };
        if self.stage != Stage::Playing {
            return false;
        }
        if self.is_host() {
            self.apply_forfeit(seat);
            true
        } else if self.host_ext {
            self.to_host(&PeerMsg::Forfeit { seat });
            true
        } else {
            false
        }
    }

    /// After a match: we want another one.
    pub fn vote_rematch(&mut self, ready: bool) -> bool {
        let Some(seat) = self.my_seat else { return false };
        if self.stage != Stage::Over {
            return false;
        }
        if self.is_host() {
            if ready { self.votes.insert(seat) } else { self.votes.remove(&seat) };
            self.broadcast(&PeerMsg::Rematch { seat, ready }, None);
            let votes = self.votes.iter().copied().collect();
            self.events.push(NetEvent::Rematch { votes });
            true
        } else if self.host_ext {
            self.to_host(&PeerMsg::Rematch { seat, ready });
            true
        } else {
            false
        }
    }

    fn apply_forfeit(&mut self, seat: u32) {
        if !self.forfeited.insert(seat) {
            return;
        }
        self.events.push(NetEvent::Forfeit { seat });
        if self.is_host() {
            self.broadcast(&PeerMsg::Forfeit { seat }, None);
            // TS guests only know seatLost: the bot plays the seat out for them.
            self.lose_seat(seat);
        } else {
            self.lost.insert(seat);
        }
        let n = self.config.as_ref().map_or(0, |c| c.players.len() as u32);
        let left: Vec<u32> = (0..n).filter(|s| !self.forfeited.contains(s)).collect();
        if left.len() <= 1 && self.stage == Stage::Playing {
            self.stage = Stage::Over;
            self.events.push(NetEvent::MatchOver { winners: left });
            if self.is_host() {
                self.room_update();
            }
        }
    }

    fn send_sync(&mut self, seat: u32) {
        let Some(s) = &self.settled else { return };
        let (n, snapshot) = (s.n, s.snapshot.clone());
        let Some(peer) = self.seats.peer_of(seat).map(str::to_string) else { return };
        if !self.peer_up(&peer) {
            return;
        }
        self.send_to(&peer, &PeerMsg::Sync { n, snapshot });
        // Shots the host already has past this point (the guest's queue was reset).
        let later: Vec<(u32, (u32, Shot))> = self.history.range(n..).map(|(k, v)| (*k, *v)).collect();
        for (k, (s, shot)) in later {
            if s != seat {
                self.send_to(&peer, &PeerMsg::Shot { seat: s, n: k, shot });
            }
        }
    }

    fn check_hash(&mut self, seat: u32, n: u32, hash: &str) {
        let Some(mine) = self.hashes.get(&n) else {
            if self.settled.as_ref().is_none_or(|s| n > s.n) || self.rolling {
                self.pending_hashes.push((seat, n, hash.into()));
            }
            return;
        };
        if mine == hash {
            return;
        }
        self.events.push(NetEvent::Desync { seat, n });
        if self.busy() {
            self.needs_sync.insert(seat);
        } else {
            self.send_sync(seat);
        }
    }

    /// Host: a guest's shot for the moment the host is at now.
    fn consider_shot(&mut self, seat: u32, n: u32, shot: Shot) {
        let ok = self.stage == Stage::Playing && self.settled.as_ref().is_some_and(|s| s.n == n && s.current == seat && s.phase == Phase::Aim) && !self.rolling && !self.lost.contains(&seat) && !self.incoming.contains_key(&n);
        let from = self.seats.peer_of(seat).map(str::to_string).unwrap_or_default();
        if !ok {
            self.refuse(&from, format!("shot {n} from seat {seat} is not legal now"));
            if self.rolling { self.needs_sync.insert(seat); } else { self.send_sync(seat); }
            return;
        }
        self.incoming.insert(n, (seat, shot));
        self.history.insert(n, (seat, shot));
        self.broadcast(&PeerMsg::Shot { seat, n, shot }, Some(seat));
        self.send_to(&from, &PeerMsg::Ack { n });
        self.events.push(NetEvent::RemoteShot { n, seat });
    }

    // ---- Receiving -------------------------------------------------------------------------
    /// Bytes from `from` (one complete message).
    pub fn receive(&mut self, from: &str, bytes: &[u8], now: u64) {
        self.now = now;
        let msg = match PeerMsg::decode(bytes) {
            Ok(m) => m,
            Err(e) => return self.refuse(from, e.to_string()),
        };
        if msg == PeerMsg::Unknown {
            return;
        }
        let known = match self.role {
            Role::Host => self.peers.contains_key(from),
            Role::Guest => Some(from) == self.host_id.as_deref(),
        };
        if !known || self.stage == Stage::Closed {
            return self.refuse(from, format!("`{}` from someone outside the room", msg.tag()));
        }
        let quiet_back = {
            let p = self.peers.get_mut(from).unwrap();
            p.last_heard = now;
            let back = !p.up && p.quiet;
            if back {
                p.up = true;
                p.quiet = false;
                p.down_since = None;
            }
            back
        };
        if quiet_back {
            match self.role {
                Role::Host => {
                    if let Some(seat) = self.seats.get(from) {
                        self.resume_seat(from, seat, false);
                    }
                }
                Role::Guest => self.events.push(NetEvent::PeerRecovered { peer: from.into(), seat: None }),
            }
        }
        match self.role {
            Role::Host => self.host_handle(from, msg),
            Role::Guest => self.guest_handle(from, msg),
        }
    }

    fn host_handle(&mut self, from: &str, msg: PeerMsg) {
        let my_seat = self.seats.get(from);
        match msg {
            PeerMsg::Hello { name, marble, version, ext, resume, tag } => {
                if version != PROTOCOL_VERSION {
                    self.refuse(from, format!("protocol version {version}, this is {PROTOCOL_VERSION}"));
                    self.kick(from, reasons::VERSION);
                    return;
                }
                if let Some(p) = self.peers.get_mut(from) {
                    p.ext = ext.is_some();
                    p.hello = true;
                }
                if self.stage == Stage::Lobby {
                    for r in self.roster.iter_mut().filter(|r| r.peer_id == from) {
                        r.name = name.clone();
                        r.marble = marble.clone();
                        r.tag = valid_tag(tag.as_deref());
                    }
                    self.push_roster();
                    return;
                }
                if let Some(seat) = my_seat {
                    // The same peer id introducing itself again (its link or client restarted),
                    // unless we just sent it everything when its link came back.
                    let recent = self.peers.get(from).and_then(|p| p.resumed_at).is_some_and(|t| self.now < t + self.cfg.resume_wait_ms);
                    if !recent {
                        self.resume_seat(from, seat, true);
                    }
                    return;
                }
                match resume {
                    Some(r) if self.can_resume(&r) => {
                        let old = self.seats.peer_of(r.seat).map(str::to_string);
                        if let Some(old) = old {
                            self.peers.remove(&old);
                            for e in self.roster.iter_mut().filter(|e| e.peer_id == old) {
                                e.peer_id = from.into();
                            }
                        }
                        // The seat's PlayerInfo id stays as it was: it's part of the match
                        // everyone built. Only the link moves.
                        self.seats.rebind(r.seat, from);
                        self.resume_seat(from, r.seat, true);
                    }
                    _ => {
                        self.refuse(from, "joined a running match without a valid resume token");
                        self.kick(from, reasons::STARTED);
                    }
                }
            }
            PeerMsg::Ready { ready } => {
                if self.stage != Stage::Lobby {
                    return;
                }
                for r in self.roster.iter_mut().filter(|r| r.peer_id == from) {
                    r.ready = ready;
                }
                self.push_roster();
            }
            PeerMsg::Ping { ts } => self.send_to(from, &PeerMsg::Pong { ts }),
            PeerMsg::Pong { ts } => self.events.push(NetEvent::Rtt { ms: self.now as f64 - ts }),
            PeerMsg::Aim { seat, aim } => {
                if my_seat != Some(seat) {
                    return self.refuse(from, "aim for another seat");
                }
                self.broadcast(&PeerMsg::Aim { seat, aim }, Some(seat));
                self.events.push(NetEvent::Aim { seat, aim });
            }
            PeerMsg::Emote { seat, id } => {
                if my_seat != Some(seat) {
                    return self.refuse(from, "emote for another seat");
                }
                self.broadcast(&PeerMsg::Emote { seat, id: id.clone() }, Some(seat));
                self.events.push(NetEvent::Emote { seat, id });
            }
            PeerMsg::Shot { seat, n, shot } => {
                if my_seat != Some(seat) {
                    return self.refuse(from, "shot for another seat");
                }
                if self.stage != Stage::Playing {
                    return self.refuse(from, "shot outside a match");
                }
                let at = self.settled.as_ref().map(|s| s.n);
                match at {
                    Some(at) if n < at || (n == at && self.rolling) => {
                        self.refuse(from, format!("stale shot {n} (host is at {at})"));
                        if self.rolling { self.needs_sync.insert(seat); } else { self.send_sync(seat); }
                    }
                    Some(at) if n == at => self.consider_shot(seat, n, shot),
                    _ => {
                        // Ahead of us: validate when we get there.
                        if self.held.len() < HOLD_MAX {
                            self.held.insert(n, (seat, shot));
                        } else {
                            self.refuse(from, "too many shots ahead of the host");
                        }
                    }
                }
            }
            PeerMsg::Hash { n, hash } => {
                if let Some(seat) = my_seat {
                    self.check_hash(seat, n, &hash);
                }
            }
            PeerMsg::Forfeit { seat } => {
                if my_seat != Some(seat) || self.stage != Stage::Playing {
                    return self.refuse(from, "forfeit for another seat");
                }
                self.apply_forfeit(seat);
            }
            PeerMsg::Rematch { seat, ready } => {
                if my_seat != Some(seat) || self.stage != Stage::Over {
                    return self.refuse(from, "rematch vote out of place");
                }
                if ready { self.votes.insert(seat) } else { self.votes.remove(&seat) };
                self.broadcast(&PeerMsg::Rematch { seat, ready }, None);
                let votes = self.votes.iter().copied().collect();
                self.events.push(NetEvent::Rematch { votes });
            }
            other => self.refuse(from, format!("`{}` is a host-only message", other.tag())),
        }
    }

    fn can_resume(&self, r: &Resume) -> bool {
        let Some(c) = &self.config else { return false };
        if r.seat as usize >= c.players.len() || r.token != self.token_for(r.seat) || self.forfeited.contains(&r.seat) {
            return false;
        }
        // Only a seat whose current link is down (or a bot took it).
        match self.seats.peer_of(r.seat) {
            Some(p) => p != self.cfg.my_id && !self.peer_up(p),
            None => false,
        }
    }

    fn guest_handle(&mut self, from: &str, msg: PeerMsg) {
        match msg {
            PeerMsg::Roster { roster, arena, difficulty, map_seed, ext } => {
                self.roster = roster;
                self.arena = arena;
                if let Some(d) = difficulty {
                    self.difficulty = d;
                }
                if let Some(s) = map_seed {
                    self.map_seed = s;
                }
                self.host_ext = ext.is_some();
                if let Some(p) = self.peers.get_mut(from) {
                    p.ext = self.host_ext;
                }
                self.events.push(NetEvent::RosterChanged);
            }
            PeerMsg::Kick { reason } => {
                self.stage = Stage::Closed;
                self.events.push(NetEvent::Kicked { reason });
            }
            PeerMsg::Start { config, seats } => {
                let resumed = self.resuming || self.stage == Stage::Playing;
                self.resuming = false;
                self.my_seat = seats.get(&self.cfg.my_id);
                self.seats = seats;
                self.arena = config.arena.clone();
                if !resumed {
                    self.lost.clear();
                }
                self.begin(config, resumed);
            }
            PeerMsg::SeatLost { seat, .. } => {
                if self.lost.insert(seat) {
                    self.events.push(NetEvent::SeatLost { seat });
                }
            }
            PeerMsg::SeatBack { seat } => {
                if self.lost.remove(&seat) {
                    self.events.push(NetEvent::SeatBack { seat });
                }
            }
            PeerMsg::Shot { seat, n, shot } => {
                if self.stage != Stage::Playing || self.settled.as_ref().is_some_and(|s| n < s.n) {
                    return;
                }
                if self.unacked.is_some_and(|u| u < n) {
                    self.unacked = None;
                }
                self.confirmed_before(n);
                self.incoming.insert(n, (seat, shot));
                self.events.push(NetEvent::RemoteShot { n, seat });
            }
            PeerMsg::Aim { seat, aim } => self.events.push(NetEvent::Aim { seat, aim }),
            PeerMsg::Emote { seat, id } => self.events.push(NetEvent::Emote { seat, id }),
            PeerMsg::Sync { snapshot, .. } => {
                let at = snapshot.shots_taken;
                self.incoming.retain(|k, _| *k >= at);
                if self.unacked.is_some_and(|u| u < at + 1) {
                    self.unacked = None;
                }
                // The host's state wins: anything of ours it didn't take is void.
                self.unconfirmed.clear();
                self.events.push(NetEvent::ApplySnapshot { snapshot });
            }
            PeerMsg::Ping { ts } => self.send_to(from, &PeerMsg::Pong { ts }),
            PeerMsg::Pong { ts } => self.events.push(NetEvent::Rtt { ms: self.now as f64 - ts }),
            PeerMsg::Ack { n } => {
                if self.unacked == Some(n) {
                    self.unacked = None;
                }
                self.confirmed_before(n + 1);
                self.events.push(NetEvent::ShotAcked { n });
            }
            PeerMsg::ResumeToken { seat, token } => self.my_token = Some(Resume { seat, token }),
            PeerMsg::Forfeit { seat } => self.apply_forfeit(seat),
            PeerMsg::Rematch { seat, ready } => {
                if ready { self.votes.insert(seat) } else { self.votes.remove(&seat) };
                let votes = self.votes.iter().copied().collect();
                self.events.push(NetEvent::Rematch { votes });
            }
            other => self.refuse(from, format!("`{}` is not a host message", other.tag())),
        }
    }

    // ---- Time ------------------------------------------------------------------------------
    /// Advance the clock: pings, silence detection, grace periods, resume waits.
    pub fn tick(&mut self, now: u64) {
        self.now = now;
        if self.stage == Stage::Closed {
            return;
        }
        if now >= self.last_ping + self.cfg.ping_every_ms {
            self.last_ping = now;
            let ping = PeerMsg::Ping { ts: now as f64 };
            match self.role {
                // Quiet peers keep being probed: a ping is how traffic (and the link) comes back.
                Role::Guest => {
                    if self.host_id.as_ref().and_then(|h| self.peers.get(h)).is_some_and(|p| p.up || p.quiet) {
                        self.to_host(&ping);
                    }
                }
                Role::Host => {
                    let ext: Vec<PeerId> = self.peers.iter().filter(|(_, p)| (p.up || p.quiet) && p.ext).map(|(k, _)| k.clone()).collect();
                    for p in ext {
                        self.send_to(&p, &ping);
                    }
                }
            }
        }
        // A TS host never acks: keep offering our unconfirmed shots, in order, until it moves on.
        let host_up = self.host_id.as_deref().is_some_and(|h| self.peer_up(h));
        if self.role == Role::Guest && host_up && !self.host_ext && self.stage == Stage::Playing && !self.unconfirmed.is_empty() && now >= self.last_resend + RESEND_MS {
            self.last_resend = now;
            for (n, seat, shot) in self.unconfirmed.clone() {
                self.to_host(&PeerMsg::Shot { seat, n, shot });
            }
        }
        // Silence: only peers that ping us (any host answers pings; Rust guests ping).
        let quiet: Vec<PeerId> = self
            .peers
            .iter()
            .filter(|(id, p)| p.up && now > p.last_heard + self.cfg.silence_ms && (p.ext || Some(id.as_str()) == self.host_id.as_deref()))
            .map(|(k, _)| k.clone())
            .collect();
        for p in quiet {
            self.mark_down(&p, now, true);
        }
        match self.role {
            Role::Host => {
                let expired: Vec<PeerId> = self.peers.iter().filter(|(_, p)| !p.up && p.down_since.is_some_and(|d| now >= d + self.cfg.reconnect_grace_ms)).map(|(k, _)| k.clone()).collect();
                for peer in expired {
                    if let Some(seat) = self.seats.get(&peer) {
                        if self.stage == Stage::Playing && !self.lost.contains(&seat) {
                            self.lose_seat(seat);
                        }
                        if let Some(p) = self.peers.get_mut(&peer) {
                            p.down_since = None;
                        }
                    }
                }
                if self.stage != Stage::Lobby {
                    let late: Vec<PeerId> = self.peers.iter().filter(|(id, p)| !p.hello && self.seats.get(id).is_none() && now >= p.joined_at + self.cfg.resume_wait_ms).map(|(k, _)| k.clone()).collect();
                    for peer in late {
                        self.kick(&peer, reasons::STARTED);
                    }
                }
            }
            Role::Guest => {
                let gone = self.host_id.as_ref().and_then(|h| self.peers.get(h)).is_some_and(|p| !p.up && p.down_since.is_some_and(|d| now >= d + self.cfg.reconnect_grace_ms));
                if gone {
                    self.stage = Stage::Closed;
                    self.events.push(NetEvent::HostLost { reason: reasons::HOST_LEFT.into() });
                }
            }
        }
    }
}
