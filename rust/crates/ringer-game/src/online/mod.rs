//! Online matches over ringer-net. The sans-io `ringer_net::Session` decides everything (roster,
//! seats, start, whose shot, desync and resync, lost seats); this module carries its bytes over
//! a transport (`transport.rs`: Steam P2P through the platform, the lobby relay, or in-memory
//! links) and plays its match through the game's own session (`session::Session`): every shot,
//! local, remote or bot, goes in as a `ShotIntent`, the same road the offline match uses.
//!
//! - Remote shots: `take_shot(n)` when the match is at `n`, then a `ShotIntent`.
//! - Bot seats (bots in the roster, and seats whose player left: "a bot takes over") are played
//!   on the host with ringer-core's planner, a slice per frame, sent with `submit_shot`.
//! - Local shots: whatever produces the local seat's `ShotIntent` (the pointer for seat 0, the
//!   pad, `guest_input` for a guest's seat, a test) is submitted with `submit_shot` once the game
//!   has taken it; the session refuses a shot that isn't ours (`online_post`).
//! - `observe` after the start, after every shot settles and after a snapshot is restored.
//! - The stock offline bot (it plays seat 1) is parked while online.
//! - "Play again" on the result card becomes a rematch vote.
//!
//! Time is Bevy's `Time` in ms, so pings and silence detection are deterministic headless.

pub mod guest_input;
pub mod lobby_ui;
pub mod transport;

use bevy::prelude::*;
use ringer_core::arenas::arena_id;
use ringer_core::bot::{BotPlanner, bot_profile};
use ringer_core::maps::{MapDef, MapSpec};
use ringer_core::{MatchSnapshot, Phase, Shot};
use ringer_net::lobby::{LobbyClientMsg, RelayEvent};
use ringer_net::{Controller, NetEvent, OnlineMatchConfig, PROTOCOL_VERSION, PeerTransport, RosterEntry, Session as NetSession, SessionConfig, Stage, pump};
use ringer_steam::lobby::{self as slobby, LobbyMeta, LobbyMode};
use ringer_steam::{LobbyKind, PlatformEvent, PlatformKind};

use crate::platform::{PlatformMsg, PlatformRes, PlayContext, PresenceState, WallClock};
use crate::session::{BOT, BotThink, Restart, Session, SessionSet, ShotIntent, new_planner};
use transport::{PlatformLink, Transport};

/// How to reach other players.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Backend {
    /// Steam lobbies when Steam is running, else the lobby relay.
    #[default]
    Auto,
    /// Lobbies and P2P through the platform (Steam, or NullPlatform on a NullHub).
    Platform,
    /// The lobby relay at `lobby_url`.
    Relay,
}

#[derive(Resource, Clone, Debug)]
pub struct OnlineSettings {
    pub backend: Backend,
    /// The relay (`Settings::lobby_url` in the save).
    pub lobby_url: String,
    pub name: String,
    pub marble: String,
    pub arena: String,
    /// Rooms hold two: the match HUD draws two seats.
    pub max_players: usize,
    pub reconnect_grace_ms: u64,
    pub silence_ms: u64,
    /// The host bot's minimum think time (s) and per-frame budget (ms).
    pub bot_min_think: f64,
    pub bot_budget_ms: f64,
    /// The versus tag the others see (`ringer_core::profile::Tag::encode`; hooks keeps it).
    pub tag: Option<String>,
}

impl Default for OnlineSettings {
    fn default() -> Self {
        OnlineSettings {
            backend: Backend::Auto,
            lobby_url: ringer_core::save::Settings::default().lobby_url,
            name: "Player".into(),
            marble: "ember".into(),
            arena: "desk".into(),
            max_players: 2,
            reconnect_grace_ms: 20_000,
            silence_ms: 10_000,
            bot_min_think: 0.8,
            bot_budget_ms: 5.0,
            tag: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OnlinePhase {
    #[default]
    Off,
    Connecting,
    Lobby,
    Playing,
    Over,
    /// The room is gone (`reason` says why).
    Closed,
}

/// What the screens and tests read.
#[derive(Resource, Default, Debug)]
pub struct OnlineState {
    pub phase: OnlinePhase,
    pub is_host: bool,
    pub my_id: String,
    pub my_seat: Option<u32>,
    pub roster: Vec<RosterEntry>,
    pub can_start: bool,
    pub ready: bool,
    /// The relay's room code.
    pub code: Option<String>,
    /// The Steam lobby.
    pub lobby: Option<u64>,
    pub arena: String,
    pub reason: Option<String>,
    /// Short lines for the screen: (text, until (s)).
    pub notices: Vec<(String, f64)>,
    /// Everything the session reported, in order.
    pub log: Vec<NetEvent>,
    pub resyncs: u32,
    pub lost_seats: Vec<u32>,
    pub rematch_votes: Vec<u32>,
    pub matches: u32,
}

impl OnlineState {
    pub fn notice(&mut self, text: impl Into<String>, now: f64) {
        self.notices.retain(|(_, until)| *until > now);
        self.notices.push((text.into(), now + 3.5));
    }
    pub fn name_of(&self, seat: u32) -> String {
        self.roster.get(seat as usize).map(|r| r.name.clone()).unwrap_or_else(|| format!("Player {}", seat + 1))
    }
}

/// What the lobby screen (or a test) asks for.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum OnlineCmd {
    Host,
    /// A relay room code (or an invite link).
    Join(String),
    /// A Steam lobby (invite accepted, "Join game", the lobby list).
    JoinLobby(u64),
    Ready(bool),
    Start,
    AddBot,
    Leave,
    Rematch,
    Forfeit,
    Invite,
}

struct OnlineBot {
    key: (u32, u32),
    planner: BotPlanner,
    shot: Option<Shot>,
    started: f64,
}

#[derive(Clone, Debug, PartialEq)]
enum RelayStage {
    Idle,
    Host,
    Join(String),
}

/// The live connection (non-send: the transport may be `Rc` or hold JS closures).
pub struct Link {
    pub net: Option<NetSession>,
    pub transport: Transport,
    pending_snapshot: Option<MatchSnapshot>,
    seen_shots: usize,
    last_observed: Option<(u32, Phase)>,
    bot: Option<OnlineBot>,
    relay: RelayStage,
    /// The installed match's generation (the game session's).
    generation: Option<u32>,
}

impl Default for Link {
    fn default() -> Self {
        Link { net: None, transport: Transport::None, pending_snapshot: None, seen_shots: 0, last_observed: None, bot: None, relay: RelayStage::Idle, generation: None }
    }
}

fn net_config(set: &OnlineSettings, my_id: &str, secret: u64) -> SessionConfig {
    let mut c = SessionConfig::new(my_id, &set.name, &set.marble);
    c.max_players = set.max_players;
    c.reconnect_grace_ms = set.reconnect_grace_ms;
    c.silence_ms = set.silence_ms;
    c.secret = secret;
    c.tag = set.tag.clone();
    c
}

/// Who we are online follows the player: the profile's name (Steam name, else the settings'
/// name), the marble played and the versus tag. Only while no room is open.
fn sync_identity(profile: Option<Res<crate::hooks::ProfileNow>>, st: Res<OnlineState>, mut set: ResMut<OnlineSettings>) {
    let Some(p) = profile.filter(|p| p.is_changed()) else { return };
    if !matches!(st.phase, OnlinePhase::Off | OnlinePhase::Closed) {
        return;
    }
    let name = p.card.name.trim();
    if !name.is_empty() && set.name != name {
        set.name = name.to_string();
    }
    if !p.equipped.is_empty() && set.marble != p.equipped {
        set.marble = p.equipped.clone();
    }
    let tag = Some(p.card.tag().encode());
    if set.tag != tag {
        set.tag = tag;
    }
}

/// Host a room over `transport` (the matchmaker has created it; `my_id` is our peer id there).
pub fn start_host(link: &mut Link, st: &mut OnlineState, set: &OnlineSettings, transport: Transport, my_id: &str, secret: u64, now: u64) {
    let mut net = NetSession::host(net_config(set, my_id, secret), &set.arena, now);
    net.set_level(ringer_core::maps::Difficulty::Medium, (secret as u32) | 1);
    *link = Link { net: Some(net), transport, ..Link::default() };
    *st = OnlineState { phase: OnlinePhase::Lobby, is_host: true, my_id: my_id.into(), arena: set.arena.clone(), code: st.code.take(), lobby: st.lobby, ..default() };
}

/// Join the room whose host is `host_id`.
pub fn start_guest(link: &mut Link, st: &mut OnlineState, set: &OnlineSettings, transport: Transport, my_id: &str, host_id: &str, now: u64) {
    let net = NetSession::guest(net_config(set, my_id, 0), host_id, now);
    *link = Link { net: Some(net), transport, ..Link::default() };
    *st = OnlineState { phase: OnlinePhase::Lobby, is_host: false, my_id: my_id.into(), code: st.code.take(), lobby: st.lobby, ..default() };
}

pub struct OnlinePlugin;

impl Plugin for OnlinePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OnlineSettings>()
            .init_resource::<OnlineState>()
            .insert_non_send(Link::default())
            .add_message::<OnlineCmd>()
            .add_systems(Startup, join_from_url)
            .add_systems(Update, (online_cmds, online_pre).chain().before(SessionSet))
            .add_systems(Update, (online_post, own_result_card).after(SessionSet))
            .add_systems(Update, sync_identity.before(online_cmds))
            .add_plugins(guest_input::GuestInputPlugin);
    }
}

/// During an online match the HUD's own result card (and its "Play again", which would start
/// an offline match) stays hidden: the lobby overlay offers Rematch / Leave instead. Uses the
/// HUD's `ShellResult` switch; the screen shell sets it for good, so only ours is taken away.
fn own_result_card(mut commands: Commands, st: Res<OnlineState>, shell: Option<Res<crate::hud::ShellResult>>, mut ours: Local<bool>) {
    let online = matches!(st.phase, OnlinePhase::Playing | OnlinePhase::Over);
    if online && shell.is_none() {
        commands.insert_resource(crate::hud::ShellResult);
        *ours = true;
    } else if !online && *ours {
        commands.remove_resource::<crate::hud::ShellResult>();
        *ours = false;
    }
}

fn now_ms(time: &Time) -> u64 {
    (time.elapsed_secs_f64() * 1000.0) as u64
}

/// Web: `?room=ABCD` (an invite link) joins that room.
fn join_from_url(mut cmds: MessageWriter<OnlineCmd>) {
    #[cfg(target_arch = "wasm32")]
    if let Some(href) = web_sys::window().and_then(|w| w.location().href().ok()) {
        if let Some(code) = ringer_net::invite::code_from_url(&href) {
            cmds.write(OnlineCmd::Join(code));
        }
    }
    let _ = &mut cmds;
}

pub fn backend(set: &OnlineSettings, p: &PlatformRes) -> Backend {
    match set.backend {
        Backend::Auto if p.get().kind() == PlatformKind::Steam => Backend::Platform,
        Backend::Auto => Backend::Relay,
        b => b,
    }
}

/// Lobby requests from the screen, and the platform's lobby answers.
#[allow(clippy::too_many_arguments)]
fn online_cmds(
    mut link: NonSendMut<Link>,
    mut st: ResMut<OnlineState>,
    set: Res<OnlineSettings>,
    p: Res<PlatformRes>,
    clock: Res<WallClock>,
    time: Res<Time>,
    mut cmds: MessageReader<OnlineCmd>,
    mut pmsgs: MessageReader<PlatformMsg>,
    mut presence: ResMut<PresenceState>,
    mut restart: MessageWriter<Restart>,
    mut ctx: ResMut<PlayContext>,
) {
    let now = now_ms(&time);
    let t = time.elapsed_secs_f64();
    let pl = p.get();
    let link = &mut *link;
    for c in cmds.read() {
        match c {
            OnlineCmd::Host | OnlineCmd::Join(_) | OnlineCmd::JoinLobby(_) if link.net.is_some() => st.notice("Leave this room first.", t),
            OnlineCmd::Host => match backend(&set, &p) {
                Backend::Platform => {
                    pl.lobby_create(LobbyKind::FriendsOnly, set.max_players as u32);
                    st.phase = OnlinePhase::Connecting;
                    st.reason = None;
                }
                _ => relay_connect(link, &mut st, &set, RelayStage::Host),
            },
            OnlineCmd::Join(code) => {
                let code = ringer_net::invite::code_from_url(code).unwrap_or_else(|| code.trim().to_uppercase());
                st.code = Some(code.clone());
                relay_connect(link, &mut st, &set, RelayStage::Join(code));
            }
            OnlineCmd::JoinLobby(lobby) => {
                pl.lobby_join(*lobby);
                st.phase = OnlinePhase::Connecting;
                st.reason = None;
            }
            OnlineCmd::Ready(r) => {
                if let Some(n) = link.net.as_mut() {
                    n.set_ready(*r);
                    st.ready = *r;
                }
            }
            OnlineCmd::Start => {
                let seed = (clock.now_ms() as u32) & 0x7fff_ffff;
                if let Some(n) = link.net.as_mut() {
                    if n.start(seed).is_none() {
                        st.notice("Waiting for everyone to be ready", t);
                    }
                }
            }
            OnlineCmd::AddBot => {
                if let Some(n) = link.net.as_mut() {
                    n.add_bot("casual", "Casual Bot", "nova");
                }
            }
            OnlineCmd::Rematch => {
                let seed = (clock.now_ms() as u32 ^ 0x5bd1_e995) & 0x7fff_ffff;
                if let Some(n) = link.net.as_mut() {
                    n.vote_rematch(true);
                    if n.is_host() && n.rematch_ready() {
                        n.start_rematch(seed);
                    }
                }
            }
            OnlineCmd::Forfeit => {
                if let Some(n) = link.net.as_mut() {
                    n.forfeit();
                }
            }
            OnlineCmd::Invite => {
                if let Some(lobby) = st.lobby {
                    pl.lobby_invite_dialog(lobby);
                } else if let Some(code) = st.code.clone() {
                    st.notice(format!("Invite link: {}", ringer_net::invite::invite_link(&code)), t);
                }
            }
            OnlineCmd::Leave => {
                if let Some(lobby) = st.lobby {
                    pl.lobby_leave(lobby);
                }
                if let Transport::Relay(r) = &mut link.transport {
                    r.request(&LobbyClientMsg::Leave);
                }
                let was_playing = matches!(st.phase, OnlinePhase::Playing | OnlinePhase::Over);
                *link = Link::default();
                *st = OnlineState::default();
                presence.group = None;
                presence.set(ringer_steam::presence::Presence::Menu);
                *ctx = PlayContext::default();
                if was_playing {
                    restart.write(Restart);
                }
            }
        }
    }

    // The platform's lobby answers (Steam, or a NullHub).
    for m in pmsgs.read() {
        match &m.0 {
            PlatformEvent::LobbyCreated { result: Ok(lobby), .. } if st.phase == OnlinePhase::Connecting && link.net.is_none() => {
                let me = pl.user().map(|u| u.id).unwrap_or(0);
                let meta = LobbyMeta { mode: LobbyMode::Ring, arena: set.arena.clone(), version: PROTOCOL_VERSION, name: format!("{}'s room", set.name), host: set.name.clone(), started: false };
                slobby::publish(pl, *lobby, &meta);
                st.lobby = Some(*lobby);
                start_host(link, &mut st, &set, Transport::Platform(PlatformLink::new(*lobby, me, None)), &me.to_string(), clock.now_ms() as u64 ^ me, now);
                presence.group = Some((*lobby, 1));
            }
            PlatformEvent::LobbyJoined { result: Ok(lobby), .. } if st.phase == OnlinePhase::Connecting && link.net.is_none() => {
                let me = pl.user().map(|u| u.id).unwrap_or(0);
                let owner = pl.lobby_owner(*lobby);
                let mut t = PlatformLink::new(*lobby, me, Some(owner));
                t.member_up(owner, &owner.to_string());
                st.lobby = Some(*lobby);
                start_guest(link, &mut st, &set, Transport::Platform(t), &me.to_string(), &owner.to_string(), now);
                presence.group = Some((*lobby, pl.lobby_members(*lobby).len()));
            }
            PlatformEvent::LobbyCreated { result: Err(e), .. } | PlatformEvent::LobbyJoined { result: Err(e), .. } if st.phase == OnlinePhase::Connecting => {
                st.phase = OnlinePhase::Closed;
                st.reason = Some(format!("Couldn't open the room: {e}"));
            }
            PlatformEvent::JoinLobbyRequested { lobby, .. } => {
                if link.net.is_none() {
                    pl.lobby_join(*lobby);
                    st.phase = OnlinePhase::Connecting;
                }
            }
            e => {
                if let Transport::Platform(t) = &mut link.transport {
                    t.feed(e);
                }
            }
        }
    }

    // The relay's lobby answers, before a session exists.
    if link.net.is_none() {
        let Transport::Relay(r) = &mut link.transport else { return };
        let mut evs = Vec::new();
        r.poll(&mut evs);
        if evs.iter().any(|e| matches!(e, ringer_net::LinkEvent::Lost)) {
            st.phase = OnlinePhase::Closed;
            st.reason = Some("Lost the lobby server.".into());
        }
        let lobby_evs = r.take_lobby_events();
        let me = r.client.peer_id.clone().unwrap_or_default();
        for e in lobby_evs {
            match e {
                RelayEvent::Welcome { .. } => {
                    if let Transport::Relay(r) = &mut link.transport {
                        match link.relay.clone() {
                            RelayStage::Host => r.request(&LobbyClientMsg::create(&format!("{}'s room", set.name), &set.name, &set.arena, set.max_players as u32, true)),
                            RelayStage::Join(code) => r.request(&LobbyClientMsg::join_code(&code, &set.name)),
                            RelayStage::Idle => {}
                        }
                    }
                }
                RelayEvent::Created(room) => {
                    st.code = Some(room.code.clone());
                    let t = std::mem::replace(&mut link.transport, Transport::None);
                    start_host(link, &mut st, &set, t, &me, clock.now_ms() as u64, now);
                    break;
                }
                RelayEvent::Joined { room, host_id } => {
                    st.code = Some(room.code.clone());
                    let t = std::mem::replace(&mut link.transport, Transport::None);
                    start_guest(link, &mut st, &set, t, &me, &host_id, now);
                    break;
                }
                RelayEvent::Error { message } => {
                    st.phase = OnlinePhase::Closed;
                    st.reason = Some(message);
                }
                _ => {}
            }
        }
    }
}

fn relay_connect(link: &mut Link, st: &mut OnlineState, set: &OnlineSettings, stage: RelayStage) {
    match transport::connect_relay(&set.lobby_url) {
        Ok(t) => {
            *link = Link { transport: Transport::Relay(t), relay: stage, ..Link::default() };
            st.phase = OnlinePhase::Connecting;
            st.reason = None;
        }
        Err(e) => {
            st.phase = OnlinePhase::Closed;
            st.reason = Some(e);
        }
    }
}

/// Put the session's match into the game: same field, same seed, same seats on every peer.
pub fn install_match(s: &mut Session, config: &OnlineMatchConfig) {
    let mut m = ringer_net::game::build_match(config);
    m.start();
    let arena = arena_id(Some(&config.arena));
    let (difficulty, map_seed, name) = match &config.map {
        Some(w) => (w.difficulty, w.seed, w.name.clone()),
        None => (ringer_core::maps::Difficulty::Medium, ringer_net::game::match_seed(config), String::new()),
    };
    s.map = MapDef { spec: MapSpec { arena, difficulty, seed: map_seed }, name, pieces: m.config.pieces.clone() };
    s.setup.arena = arena;
    s.setup.seed = ringer_net::game::match_seed(config);
    if let Some(p) = config.players.first() {
        s.setup.human_marble = p.marble.clone();
    }
    if let Some(p) = config.players.get(1) {
        s.setup.bot_marble = p.marble.clone();
    }
    s.place_angle = m.seat_angle(m.current);
    s.m = m;
    s.bot = None;
    s.paused = false;
    s.events.clear();
    s.shots.clear();
    s.generation += 1;
}

/// Network in, the session's decisions into the game, remote and bot shots out as intents.
#[allow(clippy::too_many_arguments)]
fn online_pre(
    mut link: NonSendMut<Link>,
    mut st: ResMut<OnlineState>,
    set: Res<OnlineSettings>,
    s: Option<ResMut<Session>>,
    p: Res<PlatformRes>,
    time: Res<Time>,
    mut ctx: ResMut<PlayContext>,
    mut presence: ResMut<PresenceState>,
    mut shots: MessageWriter<ShotIntent>,
) {
    let link = &mut *link;
    let Some(net) = link.net.as_mut() else { return };
    let now = now_ms(&time);
    let t = time.elapsed_secs_f64();
    let events = pump(net, &mut link.transport, now);
    if let Transport::Relay(r) = &mut link.transport {
        r.apply(&events);
    }
    if let Transport::Platform(pt) = &mut link.transport {
        for (to, bytes) in pt.outbox.drain(..) {
            p.get().send(to, transport::CHANNEL, &bytes, true);
        }
    }
    let mut s = s;
    for e in events {
        match &e {
            NetEvent::RosterChanged => {
                st.roster = net.roster().to_vec();
                st.arena = net.arena().to_string();
                if let Some((lobby, _)) = presence.group {
                    presence.group = Some((lobby, st.roster.len()));
                }
            }
            NetEvent::RoomUpdate { started, .. } => {
                if let Some(lobby) = st.lobby.filter(|_| net.is_host()) {
                    let pl = p.get();
                    pl.lobby_set_data(lobby, ringer_steam::catalog::lobby_keys::STARTED, if *started { "1" } else { "0" });
                    pl.lobby_set_joinable(lobby, !*started);
                }
            }
            NetEvent::Started { config, my_seat, resumed, .. } => {
                st.my_seat = *my_seat;
                st.phase = OnlinePhase::Playing;
                st.matches += 1;
                st.rematch_votes.clear();
                st.roster = net.roster().to_vec();
                ctx.local_seat = my_seat.unwrap_or(0) as usize;
                ctx.online = true;
                presence.set(ringer_steam::presence::Presence::Online { arena: arena_id(Some(&config.arena)), mine: 0, theirs: 0 });
                if let Some(s) = s.as_deref_mut() {
                    install_match(s, config);
                    link.generation = Some(s.generation);
                    link.seen_shots = 0;
                    link.last_observed = None;
                    link.bot = None;
                    link.pending_snapshot = None;
                    net.observe(&s.m);
                    link.last_observed = Some((s.m.shots_taken, s.m.phase));
                }
                if *resumed {
                    st.notice("Back in the match", t);
                }
            }
            NetEvent::ApplySnapshot { snapshot } => link.pending_snapshot = Some(snapshot.clone()),
            NetEvent::Desync { seat, .. } => {
                let name = st.name_of(*seat);
                st.notice(format!("Resyncing {name}"), t);
            }
            NetEvent::PeerStalled { seat: Some(seat), .. } => {
                let name = st.name_of(*seat);
                st.notice(format!("Waiting for {name}..."), t);
            }
            NetEvent::PeerRecovered { seat: Some(seat), .. } => {
                let name = st.name_of(*seat);
                st.notice(format!("{name} is back"), t);
            }
            NetEvent::SeatLost { seat } => {
                st.lost_seats.push(*seat);
                let name = st.name_of(*seat);
                st.notice(format!("{name} left: a bot takes over"), t);
            }
            NetEvent::SeatBack { seat } => {
                st.lost_seats.retain(|x| x != seat);
                let name = st.name_of(*seat);
                st.notice(format!("{name} is back in their seat"), t);
            }
            NetEvent::Forfeit { seat } => {
                let name = st.name_of(*seat);
                st.notice(format!("{name} gave up"), t);
            }
            NetEvent::MatchOver { .. } => st.phase = OnlinePhase::Over,
            NetEvent::Rematch { votes } => st.rematch_votes = votes.clone(),
            NetEvent::Kicked { reason } | NetEvent::HostLost { reason } => {
                st.phase = OnlinePhase::Closed;
                st.reason = Some(reason.clone());
            }
            _ => {}
        }
        st.log.push(e);
    }
    st.can_start = net.can_start();
    if net.stage() == Stage::Closed && st.phase != OnlinePhase::Closed {
        st.phase = OnlinePhase::Closed;
    }

    let Some(mut s) = s else { return };
    if link.generation != Some(s.generation) || !matches!(net.stage(), Stage::Playing | Stage::Over) {
        return;
    }
    // A shot that settled in the fixed-step sim since our last look: tell the session before
    // anyone shoots this frame (else a quick next shot would meet a session still "rolling").
    let key = (s.m.shots_taken, s.m.phase);
    if link.last_observed != Some(key) {
        net.observe(&s.m);
        link.last_observed = Some(key);
    }
    // A resync: restore the host's match once ours isn't rolling.
    if s.m.phase != Phase::Rolling {
        if let Some(snap) = link.pending_snapshot.take() {
            s.m.restore(&snap);
            s.m.drain_events();
            s.place_angle = s.m.seat_angle(s.m.current);
            st.resyncs += 1;
            net.observe(&s.m);
            link.last_observed = Some((s.m.shots_taken, s.m.phase));
            link.seen_shots = s.shots.len();
        }
    }
    // Park the stock offline bot (it would shoot for seat 1): a planned shot that never fires,
    // whose spot is wherever seat 1 is placed now.
    if s.m.phase == Phase::Aim && s.m.current == BOT {
        let place = s.place_angle;
        let shot = Shot { place_angle: place, aim_angle: 0.0, power: 0.0, spin: 0.0 };
        match s.bot.as_mut() {
            Some(b) => {
                b.shot = Some(shot);
                b.started = f64::INFINITY;
            }
            None => {
                let planner = new_planner(&s.m, s.setup.profile());
                s.bot = Some(BotThink { planner, started: f64::INFINITY, shot: Some(shot), imagined: 0, worst_ms: 0.0 });
            }
        }
    }
    if s.m.phase != Phase::Aim || net.stage() != Stage::Playing {
        return;
    }
    let seat = s.m.current as u32;
    let n = s.m.shots_taken;
    match net.controller_for(seat) {
        Controller::Remote => {
            if let Some((seat, shot)) = net.take_shot(n) {
                shots.write(ShotIntent { seat: seat as usize, shot });
            }
        }
        Controller::Bot => {
            if link.bot.as_ref().is_none_or(|b| b.key != (n, seat)) {
                let profile = bot_profile(&net.bot_profile_for(seat)).or_else(|| bot_profile("casual")).expect("bot profile");
                link.bot = Some(OnlineBot { key: (n, seat), planner: new_planner(&s.m, profile), shot: None, started: t });
            }
            let b = link.bot.as_mut().unwrap();
            if b.shot.is_none() {
                let t0 = crate::now_ms();
                loop {
                    if let Some(shot) = b.planner.think(1) {
                        b.shot = Some(shot);
                        break;
                    }
                    if crate::now_ms() - t0 >= set.bot_budget_ms {
                        break;
                    }
                }
            }
            if let Some(shot) = b.shot {
                if s.m.first_shot_of_turn {
                    s.place_angle = shot.place_angle;
                }
                if t - b.started >= set.bot_min_think && net.submit_shot(seat, shot) {
                    shots.write(ShotIntent { seat: seat as usize, shot });
                    link.bot = None;
                }
            }
        }
        Controller::Local => {}
    }
}

/// After the game took this frame's shots: submit the local seat's, observe settled tables, and
/// turn "Play again" into a rematch vote.
pub fn online_post(
    mut link: NonSendMut<Link>,
    mut st: ResMut<OnlineState>,
    s: Option<Res<Session>>,
    mut restart: ResMut<Messages<Restart>>,
    mut cmds: MessageWriter<OnlineCmd>,
) {
    let link = &mut *link;
    let Some(net) = link.net.as_mut() else { return };
    if matches!(st.phase, OnlinePhase::Playing | OnlinePhase::Over) && restart.drain().count() > 0 {
        cmds.write(OnlineCmd::Rematch);
    }
    let Some(s) = s else { return };
    if link.generation != Some(s.generation) {
        return;
    }
    for (seat, shot) in s.shots.iter().skip(link.seen_shots) {
        if net.controller_for(*seat as u32) == Controller::Local && !net.submit_shot(*seat as u32, *shot) {
            warn!("ringer: online: the session refused our shot for seat {seat}");
        }
    }
    link.seen_shots = s.shots.len();
    let key = (s.m.shots_taken, s.m.phase);
    if link.last_observed != Some(key) {
        net.observe(&s.m);
        link.last_observed = Some(key);
    }
    if s.m.phase == Phase::GameOver && st.phase == OnlinePhase::Playing {
        st.phase = OnlinePhase::Over;
    }
}
