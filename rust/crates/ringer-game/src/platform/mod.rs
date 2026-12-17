//! The store platform inside the game: one `Box<dyn Platform>` (ringer-steam) as a resource.
//! `SteamPlatform` when built with the `steam` feature on native and Steam is running, else
//! `NullPlatform` (always on wasm32). A test or tool can insert its own [`PlatformRes`] (say a
//! `NullHub` player) before adding the plugin; the plugin connects only when there is none.
//!
//! This plugin is the only caller of `Platform::poll()`: every answer is fanned out as a
//! [`PlatformMsg`] for the rest of the game (lobbies and P2P go to `online`). Steam callbacks
//! never start Steam calls; follow-ups happen here, in systems, after the poll.
//!
//! What it routes, all through one `AwardTracker` (repeats never reach Steam):
//! - the match (read from `session::Session`): Timeline markers for the start, captures and the
//!   end, the match-end achievements, and [`ShotResolved`] / [`MatchFinished`] for the economy;
//! - [`WalletChanged`], [`ProgressChanged`], [`TradedUp`] (sent by `collection`) and
//!   [`RaceFinished`] (sent by `race_mode`) to achievements, stats and leaderboards;
//! - rich presence from [`PresenceState`] (screens set it; scores fill in during a match);
//! - Steam Cloud: keep-newest sync of the three saves at start, write-through after changes
//!   (2.5 s debounce, as the TS did) and a final push on exit;
//! - Steam Input: the `ring` action set drives aim/power/shoot, the `menu` set becomes [`MenuNav`];
//! - Steam Deck: `UiScale(DECK_UI_SCALE)`; the overlay's invite dialog on [`InviteFriends`].

pub mod pad;
pub mod store;

use bevy::prelude::*;
use ringer_core::race::RunResult;
use ringer_core::{MatchEvent, Phase};
use ringer_steam::awards::{self, Award, AwardTracker, MatchEnd};
use ringer_steam::moments::{self, Moment};
use ringer_steam::presence::{self, Presence};
use ringer_steam::{DEV_APP_ID, NullPlatform, Platform, PlatformEvent, PlatformKind, catalog, cloud};

use crate::session::{Session, SessionSet};
pub use store::{MemStore, SaveStore, Saved, Saves};

/// The platform. `Send + Sync` (the trait requires it), so an ordinary resource.
#[derive(Resource)]
pub struct PlatformRes(pub Box<dyn Platform>);

impl PlatformRes {
    pub fn null() -> Self {
        PlatformRes(Box::new(NullPlatform::default()))
    }
    pub fn get(&self) -> &dyn Platform {
        &*self.0
    }
}

/// Every event `Platform::poll` returned this frame, in order.
#[derive(Message, Clone, Debug)]
pub struct PlatformMsg(pub PlatformEvent);

/// Who this device plays in the current match and whether it is online (the online module sets
/// it; offline matches are seat 0).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayContext {
    pub local_seat: usize,
    pub online: bool,
}

/// Milliseconds since the Unix epoch, for saves, days and the daily wheel. `fixed` pins it
/// (tests, screenshots).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct WallClock {
    pub fixed: Option<i64>,
}

impl WallClock {
    pub fn now_ms(&self) -> i64 {
        if let Some(t) = self.fixed {
            return t;
        }
        #[cfg(target_arch = "wasm32")]
        {
            js_sys::Date::now() as i64
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
        }
    }
    /// UTC day number.
    pub fn day(&self) -> i64 {
        self.now_ms().div_euclid(86_400_000)
    }
    pub fn now_s(&self) -> i64 {
        self.now_ms().div_euclid(1000)
    }
}

// ---- Game events in (other modules send these) ------------------------------------------

/// The wallet changed (bag, melt, trade-up, claims, rewards). `held` = collectibles held outside
/// the wallet (Steam items), for the collection board.
#[derive(Message, Clone, Debug)]
pub struct WalletChanged {
    pub wallet: ringer_core::economy::Wallet,
    pub held: Vec<ringer_core::forge::Collectible>,
}

/// The progress save changed (stats after a match, Tower).
#[derive(Message, Clone, Debug)]
pub struct ProgressChanged(pub ringer_core::save::Progress);

/// A trade-up went through.
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct TradedUp;

/// A verified Marble Mountain finish (sent by `race_mode`). The platform keeps the counters
/// awards need (finishes, best time, most stars); the economy credits `result.coins` and counts
/// the race quests, so the race module must not pay them again.
#[derive(Message, Clone, Debug)]
pub struct RaceFinished {
    pub result: RunResult,
    /// The course's version (leaderboard details carry it through `RaceDetails`).
    pub course_version: u32,
    /// The verified input log, as the race module stores it (kept for replays; not uploaded).
    pub log: String,
    /// Beat the ghost / rival this run (aura).
    pub beat_rival: bool,
}

/// Open the platform's invite dialog for the current lobby (Steam overlay), if any.
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct InviteFriends;

/// Menu navigation from a controller (Steam Input `menu` set), for any screen to read.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuNav {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    PrevTab,
    NextTab,
}

// ---- Game events out (for the economy) --------------------------------------------------

/// One shot of the match has resolved. `took` = marbles it knocked out.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShotResolved {
    pub seat: usize,
    pub took: u32,
    pub shooter_out: bool,
}

/// The match just ended, seen from the local seat.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct MatchFinished {
    pub won: bool,
    pub mine: u32,
    pub theirs: u32,
    /// The most the local seat trailed by during the match.
    pub behind_by: u32,
    pub online: bool,
    /// Against at least one other person.
    pub vs_player: bool,
    pub arena: String,
}

/// What friends see. Screens set `state`; during `Match`/`Online` the scores are filled in from
/// the session every frame. `group` = (lobby, members) while in a lobby.
#[derive(Resource, Clone, Debug)]
pub struct PresenceState {
    pub state: Presence,
    pub group: Option<(u64, usize)>,
    sent: Option<(Presence, Option<(u64, usize)>)>,
}

impl Default for PresenceState {
    fn default() -> Self {
        PresenceState { state: Presence::Menu, group: None, sent: None }
    }
}

impl PresenceState {
    pub fn set(&mut self, state: Presence) {
        self.state = state;
    }
}

/// The platform's award pipeline: one tracker for the whole run.
#[derive(Resource, Default)]
pub struct Awards {
    pub tracker: AwardTracker,
    /// Everything sent so far, in order (tests and the log read it).
    pub sent: Vec<Award>,
}

impl Awards {
    pub fn send(&mut self, p: &dyn Platform, list: Vec<Award>) {
        let list = self.tracker.filter(list);
        if list.is_empty() {
            return;
        }
        awards::apply(p, &list);
        self.sent.extend(list);
    }
}

/// Race counters the awards need (the race module's records live in its own store).
#[derive(Resource, Default, Clone, Debug)]
pub struct RaceRecord {
    pub finishes: u32,
    pub best_time: Option<f64>,
    pub best_stars: u32,
}

/// What the match watcher has seen of the current match.
#[derive(Resource, Default)]
struct MatchWatch {
    generation: Option<u32>,
    shot_by: Option<usize>,
    took: u32,
    out: bool,
    behind_by: u32,
    over: bool,
}

/// The platform's per-frame work after the match systems (the economy runs after it).
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct PlatformSet;

pub struct PlatformPlugin;

impl Plugin for PlatformPlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<PlatformRes>() {
            let p = match ringer_steam::connect(DEV_APP_ID) {
                Ok(p) => p,
                Err((_, ringer_steam::ConnectError::RelaunchingThroughSteam)) => {
                    // Steam is starting the game itself: this copy must quit at once.
                    warn!("ringer: Steam is relaunching the game");
                    std::process::exit(0)
                }
                Err((p, e)) => {
                    info!("ringer: platform {:?} ({e:?})", p.kind());
                    p
                }
            };
            app.insert_resource(PlatformRes(p));
        }
        if !app.world().contains_resource::<Saves>() {
            app.insert_resource(Saves::new(Box::new(MemStore::default())));
        }
        app.init_resource::<PlayContext>()
            .init_resource::<WallClock>()
            .init_resource::<PresenceState>()
            .init_resource::<Awards>()
            .init_resource::<RaceRecord>()
            .init_resource::<MatchWatch>()
            .init_resource::<pad::PadState>()
            .add_message::<PlatformMsg>()
            .add_message::<WalletChanged>()
            .add_message::<ProgressChanged>()
            .add_message::<TradedUp>()
            .add_message::<RaceFinished>()
            .add_message::<InviteFriends>()
            .add_message::<MenuNav>()
            .add_message::<ShotResolved>()
            .add_message::<MatchFinished>()
            .add_systems(PreStartup, (cloud_pull, deck_scale, log_platform))
            .add_systems(First, poll)
            .add_systems(Update, pad::pad_input.before(SessionSet))
            .add_systems(Update, race_bridge.run_if(resource_exists::<Messages<crate::race_mode::RaceFinished>>).before(PlatformSet))
            .add_systems(Update, (watch_match, game_events, presence_sync, invite).chain().in_set(PlatformSet).after(SessionSet))
            .add_systems(Last, cloud_push);
    }
}

fn log_platform(p: Res<PlatformRes>) {
    let u = p.get().user();
    info!("ringer: platform {:?}, user {:?}", p.get().kind(), u.map(|u| u.name));
}

/// The only `poll()`: everything goes out as messages for the frame.
fn poll(p: Res<PlatformRes>, mut out: MessageWriter<PlatformMsg>) {
    for e in p.get().poll() {
        out.write(PlatformMsg(e));
    }
}

fn deck_scale(p: Res<PlatformRes>, mut commands: Commands) {
    if p.get().on_steam_deck() {
        commands.insert_resource(UiScale(catalog::DECK_UI_SCALE));
    }
}

/// Launch-time keep-newest sync of the three saves (before anything loads them).
pub fn cloud_pull(p: Res<PlatformRes>, mut saves: ResMut<Saves>) {
    for (key, file) in catalog::CLOUD_FILES {
        let local = saves.read(key);
        match cloud::sync(p.get(), file, local.as_ref()) {
            cloud::Synced::Downloaded(s) => {
                info!("ringer: cloud save {file} is newer ({}), using it", s.at);
                saves.store.write(key, s);
            }
            cloud::Synced::Uploaded(ok) => info!("ringer: cloud save {file} uploaded ({ok})"),
            cloud::Synced::Unchanged => {}
        }
    }
}

/// Write-through after changes (2.5 s quiet), and everything on exit.
fn cloud_push(p: Res<PlatformRes>, mut saves: ResMut<Saves>, time: Res<Time<Real>>, mut exit: MessageReader<AppExit>) {
    let now = time.elapsed_secs_f64();
    let exiting = exit.read().last().is_some();
    if saves.dirty.is_empty() || !(exiting || now - saves.dirty_since(now) >= 2.5) {
        return;
    }
    for key in std::mem::take(&mut saves.dirty) {
        if let (Some(file), Some(s)) = (cloud::file_for_key(&key), saves.read(&key)) {
            cloud::save(p.get(), file, s.at, &s.data);
        }
    }
    saves.sent();
}

/// Timeline, match-end achievements and the economy's shot/match messages, from the session.
#[allow(clippy::too_many_arguments)]
fn watch_match(
    s: Option<Res<Session>>,
    ctx: Res<PlayContext>,
    p: Res<PlatformRes>,
    mut w: ResMut<MatchWatch>,
    mut awards_res: ResMut<Awards>,
    mut shots: MessageWriter<ShotResolved>,
    mut finished: MessageWriter<MatchFinished>,
) {
    let Some(s) = s else { return };
    let p = p.get();
    let me = ctx.local_seat;
    if w.generation != Some(s.generation) {
        *w = MatchWatch { generation: Some(s.generation), ..default() };
        moments::record(p, &Moment::MatchStart { arena: s.setup.arena, online: ctx.online });
    }
    let mut flush = |w: &mut MatchWatch| {
        if let Some(seat) = w.shot_by.take() {
            shots.write(ShotResolved { seat, took: w.took, shooter_out: w.out });
            if seat == me && w.took > 0 {
                moments::record(p, &Moment::Capture { took: w.took });
            }
        }
        w.took = 0;
        w.out = false;
    };
    for e in &s.events {
        match e {
            MatchEvent::Shot { player, .. } => {
                flush(&mut w);
                w.shot_by = Some(*player);
            }
            MatchEvent::Capture { player, .. } if Some(*player) == w.shot_by => w.took += 1,
            MatchEvent::ShooterOut { player } if Some(*player) == w.shot_by => w.out = true,
            MatchEvent::TurnStart { .. } | MatchEvent::ShootAgain { .. } => flush(&mut w),
            MatchEvent::GameOver { .. } => flush(&mut w),
            _ => {}
        }
    }
    let m = &s.m;
    if m.scores.len() > me {
        let mine = m.scores[me];
        let theirs = m.scores.iter().enumerate().filter(|(i, _)| *i != me).map(|(_, v)| *v).max().unwrap_or(0);
        w.behind_by = w.behind_by.max(theirs.saturating_sub(mine));
        if !s.events.is_empty() {
            p.timeline_state(&format!("{}, {mine} to {theirs}", ringer_core::arenas::arena(s.setup.arena).name));
        }
    }
    if m.phase == Phase::GameOver && !w.over {
        w.over = true;
        let end = MatchEnd::from_match(m, me, ctx.online);
        let theirs = end.others.iter().copied().max().unwrap_or(0);
        moments::record(p, &Moment::MatchEnd { won: end.won, mine: end.mine, theirs });
        awards_res.send(p, awards::match_ended(&end));
        let vs_player = m.config.players.iter().enumerate().any(|(i, pl)| i != me && pl.kind == ringer_core::PlayerKind::Human);
        finished.write(MatchFinished { won: end.won, mine: end.mine, theirs, behind_by: w.behind_by, online: ctx.online, vs_player, arena: s.setup.arena.id().into() });
    }
}

/// Wallet, progress, trade-up and race events to achievements, stats and boards.
#[allow(clippy::too_many_arguments)]
fn game_events(
    p: Res<PlatformRes>,
    mut aw: ResMut<Awards>,
    mut race: ResMut<RaceRecord>,
    mut wallet: MessageReader<WalletChanged>,
    mut progress: MessageReader<ProgressChanged>,
    mut traded: MessageReader<TradedUp>,
    mut races: MessageReader<RaceFinished>,
    mut events: MessageReader<PlatformMsg>,
    mut last_wallet: Local<Option<ringer_core::economy::Wallet>>,
) {
    let p = p.get();
    if traded.read().count() > 0 {
        aw.send(p, awards::traded_up());
    }
    if let Some(w) = wallet.read().last() {
        aw.send(p, awards::wallet_changed(&w.wallet, &w.held));
        // Earned marbles the wallet holds and the Steam inventory doesn't: ask Steam for the
        // inventory, then claim them (Steam grants only if the matching achievement is unlocked).
        let earned_changed = last_wallet.as_ref().is_none_or(|l| l.named != w.wallet.named);
        if p.kind() == PlatformKind::Steam && earned_changed {
            p.inventory_all();
        }
        *last_wallet = Some(w.wallet.clone());
    }
    for e in events.read() {
        if let (PlatformEvent::Inventory { result: Ok(items), .. }, Some(w)) = (&e.0, last_wallet.as_ref()) {
            for def in awards::items_to_claim(w, items) {
                p.inventory_grant(def);
            }
        }
    }
    if let Some(pr) = progress.read().last() {
        aw.send(p, awards::progress_changed(&pr.0));
    }
    for r in races.read() {
        race.finishes += 1;
        race.best_time = Some(race.best_time.map_or(r.result.time, |b| b.min(r.result.time)));
        race.best_stars = race.best_stars.max(r.result.stars);
        aw.send(p, awards::race_finished(&r.result, race.finishes, race.best_time.unwrap_or(r.result.time), race.best_stars));
        moments::record(p, &Moment::RaceFinish(&r.result));
    }
}

/// Push rich presence when it changes; match scores fill in live.
fn presence_sync(p: Res<PlatformRes>, s: Option<Res<Session>>, ctx: Res<PlayContext>, mut st: ResMut<PresenceState>) {
    let mut want = st.state.clone();
    if let (Some(s), Presence::Match { .. } | Presence::Online { .. }) = (&s, &want) {
        let me = ctx.local_seat;
        let mine = s.m.scores.get(me).copied().unwrap_or(0);
        let theirs = s.m.scores.iter().enumerate().filter(|(i, _)| *i != me).map(|(_, v)| *v).max().unwrap_or(0);
        let arena = s.setup.arena;
        want = if ctx.online { Presence::Online { arena, mine, theirs } } else { Presence::Match { arena, mine, theirs } };
    }
    let key = (want.clone(), st.group);
    if st.sent.as_ref() != Some(&key) {
        presence::set(p.get(), &want, st.group);
        st.sent = Some(key);
    }
}

/// The overlay's invite dialog for the lobby we are in (Steam), from `InviteFriends`.
fn invite(p: Res<PlatformRes>, st: Res<PresenceState>, mut msgs: MessageReader<InviteFriends>) {
    if msgs.read().count() == 0 {
        return;
    }
    if let Some((lobby, _)) = st.group {
        p.get().lobby_invite_dialog(lobby);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wall_clock_days() {
        let c = WallClock { fixed: Some(86_400_000 * 3 + 5) };
        assert_eq!((c.day(), c.now_s()), (3, 259_200));
    }
}

/// Marble Mountain's finish (race_mode) as the platform's [`RaceFinished`]: Steam stats and
/// achievements, leaderboard details, the economy's race pay and aura.
fn race_bridge(mut from: MessageReader<crate::race_mode::RaceFinished>, mut to: MessageWriter<RaceFinished>) {
    for r in from.read() {
        let result = RunResult {
            time: r.time,
            finish_tick: r.finish_tick,
            medal: ringer_core::race::MEDALS.iter().find(|m| Some(m.name) == r.medal),
            coins: r.coins,
            reduced: r.reduced,
            respawns: r.respawns,
            stars: r.stars,
            star_total: r.star_total,
        };
        let log = serde_json::to_string(&*r.log).unwrap_or_default();
        to.write(RaceFinished { result, course_version: r.course_version, log, beat_rival: false });
    }
}

/// Everything this layer adds to a game app: the platform, the economy and its screens, online
/// play and its lobby, and (with the screen shell) their places in the menus.
pub struct GamePlatformPlugins {
    /// The screen shell (screens::ShellPlugin) runs: register the screens with it.
    pub shell: bool,
}

impl Plugin for GamePlatformPlugins {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            PlatformPlugin,
            crate::collection::CollectionPlugin,
            crate::collection::ui::CollectionUiPlugin,
            crate::online::OnlinePlugin,
            crate::online::lobby_ui::LobbyUiPlugin,
        ));
        if self.shell {
            app.add_plugins(crate::collection::shell::ShellBridgePlugin);
        }
    }
}
