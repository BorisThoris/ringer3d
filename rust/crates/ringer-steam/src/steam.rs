//! `SteamPlatform`: the `steamworks` crate (0.13.1, SDK 1.64) plus its raw `sys` bindings for what
//! the safe crate lacks (ISteamInventory, IndicateAchievementProgress, InviteUserToLobby).
//! Lobby lists, leaderboard reads and inventory answers are all read back in `poll`.
//!
//! Two traps in steamworks 0.13.1 shape this file:
//! - Call-result closures run while the crate holds its call-result lock, so starting another
//!   Steam call from inside one deadlocks. Follow-up calls (find board -> upload) are queued in
//!   `deferred` and issued by `poll` after `run_callbacks` returns.
//! - Call results nobody registered are dropped by its dispatcher, so a raw `SteamAPICall_t`
//!   (e.g. ISteamInventory::StartPurchase) can't be awaited. Inventory uses result handles and
//!   `GetResultStatus` polling instead, which needs no call result.

use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, c_char};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use steamworks::{
    AppId, CallbackHandle, ChatMemberStateChange, Client, FriendFlags, FriendState, GameLobbyJoinRequested,
    GameOverlayActivated, GameRichPresenceJoinRequested, Leaderboard, LeaderboardDataRequest,
    LeaderboardDisplayType, LeaderboardSortMethod, LobbyChatUpdate, LobbyDataUpdate, LobbyId, LobbyType,
    LobbyKey, OverlayToStoreFlag, SteamId, StringFilter, StringFilterKind, TimelineEventClipPriority,
    TimelineGameMode, UploadScoreMethod,
    networking_types::{NetworkingIdentity, SendFlags},
    sys,
};

use crate::*;

const BATCH: usize = 64;
const RESULT_OK: i32 = 1;
const RESULT_PENDING: i32 = 22;
const INVENTORY_TIMEOUT: Duration = Duration::from_secs(30);
/// k_cLeaderboardDetailsMax.
const MAX_DETAILS: usize = 64;

type Events = Arc<Mutex<Vec<PlatformEvent>>>;

enum Deferred {
    Upload { request: RequestId, board: Leaderboard, score: i32, keep_best: bool, details: Vec<i32> },
    Download { request: RequestId, board: Leaderboard, scope: BoardScope, start: i32, end: i32 },
    /// Lobby ids from RequestLobbyList; their data is read here, outside the call-result lock.
    LobbyList { request: RequestId, ids: Vec<u64>, query: LobbyQuery },
}

/// Steam Input handles, looked up once per action set after `Input::init`.
#[derive(Default)]
struct InputState {
    ready: bool,
    sets: HashMap<&'static str, (sys::InputActionSetHandle_t, Vec<(&'static str, catalog::ActionKind, u64)>)>,
}

struct PendingInventory {
    request: RequestId,
    handle: sys::SteamInventoryResult_t,
    started: Instant,
}

pub struct SteamPlatform {
    client: Client,
    next: AtomicU64,
    events: Events,
    deferred: Arc<Mutex<Vec<Deferred>>>,
    boards: Arc<Mutex<HashMap<String, Leaderboard>>>,
    lobbies: Arc<Mutex<HashSet<u64>>>,
    /// Members of our lobbies: the peers whose P2P sessions we accept.
    peers: Arc<Mutex<HashSet<u64>>>,
    inventory: Mutex<Vec<PendingInventory>>,
    input: Mutex<InputState>,
    _callbacks: Vec<CallbackHandle>,
}

impl SteamPlatform {
    pub fn init(app_id: u32) -> Result<Self, ConnectError> {
        // Valve's rule: a released build started outside Steam relaunches through it. Skipped for
        // the test app and when steam_appid.txt sits next to the exe (development).
        let beside_exe = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|d| d.join("steam_appid.txt")))
            .is_some_and(|p| p.exists())
            || Path::new("steam_appid.txt").exists();
        if app_id != DEV_APP_ID && !beside_exe && steamworks::restart_app_if_necessary(AppId(app_id)) {
            return Err(ConnectError::RelaunchingThroughSteam);
        }
        let client = Client::init_app(AppId(app_id)).map_err(|e| ConnectError::Init(e.to_string()))?;

        let events: Events = Arc::default();
        let peers: Arc<Mutex<HashSet<u64>>> = Arc::default();
        let mut callbacks = Vec::new();
        let ev = events.clone();
        callbacks.push(client.register_callback(move |j: GameLobbyJoinRequested| {
            push(&ev, PlatformEvent::JoinLobbyRequested { lobby: j.lobby_steam_id.raw(), friend: j.friend_steam_id.raw() })
        }));
        let ev = events.clone();
        callbacks.push(client.register_callback(move |j: GameRichPresenceJoinRequested| {
            push(&ev, PlatformEvent::JoinRequested { friend: j.friend_steam_id.raw(), connect: j.connect })
        }));
        let (ev, joined) = (events.clone(), peers.clone());
        callbacks.push(client.register_callback(move |u: LobbyChatUpdate| {
            let change = match u.member_state_change {
                ChatMemberStateChange::Entered => LobbyChange::Entered,
                _ => LobbyChange::Left,
            };
            // Before `poll` refreshes `peers`: their session request may arrive this same frame.
            if change == LobbyChange::Entered {
                joined.lock().unwrap().insert(u.user_changed.raw());
            }
            push(&ev, PlatformEvent::LobbyMember { lobby: u.lobby.raw(), user: u.user_changed.raw(), change })
        }));
        let ev = events.clone();
        callbacks.push(client.register_callback(move |u: LobbyDataUpdate| {
            if u.success {
                push(&ev, PlatformEvent::LobbyDataChanged { lobby: u.lobby.raw() })
            }
        }));
        let ev = events.clone();
        callbacks.push(client.register_callback(move |o: GameOverlayActivated| push(&ev, PlatformEvent::OverlayActive(o.active))));
        #[cfg(feature = "legacy-inventory")]
        {
            let ev = events.clone();
            callbacks.push(client.register_callback(move |m: steamworks::MicroTxnAuthorizationResponse| {
                push(&ev, PlatformEvent::MicroTxn { order: m.order_id, authorized: m.authorized })
            }));
        }
        // Accept P2P sessions only from members of a lobby we are in.
        let known = peers.clone();
        client.networking_messages().session_request_callback(move |req| {
            let from = req.remote().steam_id().map(|s| s.raw()).unwrap_or(0);
            if known.lock().unwrap().contains(&from) {
                req.accept();
            } else {
                req.reject();
            }
        });

        Ok(Self {
            client,
            next: AtomicU64::new(0),
            events,
            deferred: Arc::default(),
            boards: Arc::default(),
            lobbies: Arc::default(),
            peers,
            inventory: Mutex::new(Vec::new()),
            input: Mutex::default(),
            _callbacks: callbacks,
        })
    }

    /// The underlying client, for features outside the trait (Steam Input, screenshots, remote play).
    pub fn client(&self) -> &Client {
        &self.client
    }

    fn id(&self) -> RequestId {
        RequestId(self.next.fetch_add(1, Ordering::Relaxed) + 1)
    }

    /// Board handle by name: cached, else FindOrCreate with `spec` (submits) or Find (reads, so a
    /// read never creates a board with the wrong sort). The follow-up runs in `poll` via `deferred`.
    fn with_board(&self, name: &str, spec: Option<BoardSpec>, then: impl FnOnce(Leaderboard) -> Deferred + Send + 'static, fail: impl FnOnce(String) -> PlatformEvent + Send + 'static) {
        if let Some(b) = self.boards.lock().unwrap().get(name).cloned() {
            self.deferred.lock().unwrap().push(then(b));
            return;
        }
        let (boards, deferred, events, key) = (self.boards.clone(), self.deferred.clone(), self.events.clone(), name.to_owned());
        let answer = move |r: Result<Option<Leaderboard>, steamworks::SteamError>| match r {
            Ok(Some(b)) => {
                boards.lock().unwrap().insert(key, b.clone());
                deferred.lock().unwrap().push(then(b));
            }
            Ok(None) => push(&events, fail(format!("no leaderboard {key:?}"))),
            Err(e) => push(&events, fail(e.to_string())),
        };
        let stats = self.client.user_stats();
        match spec {
            None => stats.find_leaderboard(name, answer),
            Some(spec) => stats.find_or_create_leaderboard(
                name,
                if spec.ascending { LeaderboardSortMethod::Ascending } else { LeaderboardSortMethod::Descending },
                match spec.display {
                    BoardDisplay::Numeric => LeaderboardDisplayType::Numeric,
                    BoardDisplay::TimeSeconds => LeaderboardDisplayType::TimeSeconds,
                    BoardDisplay::TimeMilliseconds => LeaderboardDisplayType::TimeMilliSeconds,
                },
                answer,
            ),
        }
    }

    fn run_deferred(&self) {
        let work = std::mem::take(&mut *self.deferred.lock().unwrap());
        for d in work {
            let ev = self.events.clone();
            match d {
                Deferred::Upload { request, board, score, keep_best, details } => {
                    let method = if keep_best { UploadScoreMethod::KeepBest } else { UploadScoreMethod::ForceUpdate };
                    let details = &details[..details.len().min(MAX_DETAILS)];
                    self.client.user_stats().upload_leaderboard_score(&board, method, score, details, move |r| {
                        let result = match r {
                            Ok(Some(u)) => Ok(SubmitResult { score: u.score, changed: u.was_changed, rank: u.global_rank_new, previous_rank: u.global_rank_previous }),
                            Ok(None) => Err("upload failed".into()),
                            Err(e) => Err(e.to_string()),
                        };
                        push(&ev, PlatformEvent::BoardSubmitted { request, result });
                    });
                }
                Deferred::Download { request, board, scope, start, end } => {
                    let kind = match scope {
                        BoardScope::Global => LeaderboardDataRequest::Global,
                        BoardScope::AroundMe => LeaderboardDataRequest::GlobalAroundUser,
                        BoardScope::Friends => LeaderboardDataRequest::Friends,
                    };
                    // The crate takes usize; Steam takes int. `as usize` then the crate's `as i32`
                    // round-trips negatives (AroundMe -4..5) on 64-bit targets.
                    let client = self.client.clone();
                    self.client.user_stats().download_leaderboard_entries(&board, kind, start as isize as usize, end as isize as usize, MAX_DETAILS, move |r| {
                        let result = r
                            .map(|entries| {
                                entries
                                    .into_iter()
                                    .map(|e| BoardEntry { user: e.user.raw(), name: client.friends().get_friend(e.user).name(), rank: e.global_rank, score: e.score, details: e.details })
                                    .collect()
                            })
                            .map_err(|e| e.to_string());
                        push(&ev, PlatformEvent::BoardEntries { request, result });
                    });
                }
                Deferred::LobbyList { request, ids, query } => {
                    let mm = self.client.matchmaking();
                    let list = ids
                        .into_iter()
                        .filter_map(|id| {
                            let l = LobbyId::from_raw(id);
                            let meta = LobbyMeta::read(|k| mm.lobby_data(l, k))?;
                            Some(LobbySummary { id, meta, members: mm.lobby_member_count(l), max: mm.lobby_member_limit(l).unwrap_or(0) })
                        })
                        .filter(|s| query.accepts(&s.meta))
                        .collect();
                    push(&ev, PlatformEvent::LobbyList { request, result: Ok(list) });
                }
            }
        }
    }

    fn start_inventory(&self, request: RequestId, start: impl FnOnce(*mut sys::ISteamInventory, &mut sys::SteamInventoryResult_t) -> bool) -> RequestId {
        let mut handle: sys::SteamInventoryResult_t = -1;
        let ok = unsafe {
            let inv = sys::SteamAPI_SteamInventory_v003();
            !inv.is_null() && start(inv, &mut handle)
        };
        if ok {
            self.inventory.lock().unwrap().push(PendingInventory { request, handle, started: Instant::now() });
        } else {
            push(&self.events, PlatformEvent::Inventory { request, result: Err("Steam refused the request".into()) });
        }
        request
    }

    fn poll_inventory(&self) {
        let mut pending = self.inventory.lock().unwrap();
        let inv = unsafe { sys::SteamAPI_SteamInventory_v003() };
        pending.retain_mut(|p| {
            let status = unsafe { sys::SteamAPI_ISteamInventory_GetResultStatus(inv, p.handle) } as i32;
            if status == RESULT_PENDING && p.started.elapsed() < INVENTORY_TIMEOUT {
                return true;
            }
            let result = if status == RESULT_OK {
                Ok(unsafe { read_items(inv, p.handle) })
            } else if status == RESULT_PENDING {
                Err("Steam did not answer".into())
            } else {
                Err(format!("Steam said EResult {status}"))
            };
            unsafe { sys::SteamAPI_ISteamInventory_DestroyResult(inv, p.handle) };
            push(&self.events, PlatformEvent::Inventory { request: p.request, result });
            false
        });
    }

    fn refresh_peers(&self) {
        let lobbies = self.lobbies.lock().unwrap();
        if lobbies.is_empty() {
            return;
        }
        let mm = self.client.matchmaking();
        let mut peers = self.peers.lock().unwrap();
        peers.clear();
        for &l in lobbies.iter() {
            peers.extend(mm.lobby_members(LobbyId::from_raw(l)).into_iter().map(|s| s.raw()));
        }
    }
}

fn push(events: &Events, e: PlatformEvent) {
    events.lock().unwrap().push(e);
}

unsafe fn read_items(inv: *mut sys::ISteamInventory, h: sys::SteamInventoryResult_t) -> Vec<InventoryItem> {
    unsafe {
        let mut n: u32 = 0;
        sys::SteamAPI_ISteamInventory_GetResultItems(inv, h, std::ptr::null_mut(), &mut n);
        let mut items: Vec<sys::SteamItemDetails_t> = Vec::with_capacity(n as usize);
        if n > 0 && sys::SteamAPI_ISteamInventory_GetResultItems(inv, h, items.as_mut_ptr(), &mut n) {
            items.set_len(n as usize);
        }
        let key = c"dynamic_props";
        items
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let mut len: u32 = 0;
                sys::SteamAPI_ISteamInventory_GetResultItemProperty(inv, h, i as u32, key.as_ptr(), std::ptr::null_mut(), &mut len);
                let mut buf = vec![0 as c_char; len.max(1) as usize];
                let props = if len > 0 && sys::SteamAPI_ISteamInventory_GetResultItemProperty(inv, h, i as u32, key.as_ptr(), buf.as_mut_ptr(), &mut len) {
                    CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
                } else {
                    String::new()
                };
                InventoryItem {
                    item_id: d.m_itemId,
                    def: d.m_iDefinition,
                    quantity: d.m_unQuantity,
                    removed: (d.m_unFlags & 0x300) != 0,
                    dynamic_props: props,
                }
            })
            .collect()
    }
}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}

impl Platform for SteamPlatform {
    fn kind(&self) -> PlatformKind {
        PlatformKind::Steam
    }

    fn poll(&self) -> Vec<PlatformEvent> {
        self.client.run_callbacks();
        self.run_deferred();
        self.poll_inventory();
        self.refresh_peers();
        let net = self.client.networking_messages();
        for ch in 0..CHANNELS {
            for m in net.receive_messages_on_channel(ch, BATCH) {
                let from = m.identity_peer().steam_id().map(|s| s.raw()).unwrap_or(0);
                push(&self.events, PlatformEvent::Message { from, channel: ch, data: m.data().to_vec() });
            }
        }
        std::mem::take(&mut *self.events.lock().unwrap())
    }

    fn user(&self) -> Option<UserInfo> {
        Some(UserInfo {
            id: self.client.user().steam_id().raw(),
            name: self.client.friends().name(),
            language: self.client.apps().current_game_language(),
            on_steam_deck: self.client.utils().is_steam_running_on_steam_deck(),
        })
    }

    fn friends(&self) -> Vec<FriendInfo> {
        self.client
            .friends()
            .get_friends(FriendFlags::IMMEDIATE)
            .into_iter()
            .map(|f| FriendInfo {
                id: f.id().raw(),
                name: f.name(),
                online: !matches!(f.state(), FriendState::Offline),
                playing_app: f.game_played().map(|g| g.game.app_id().0).unwrap_or(0),
                status: f.rich_presence("status"),
            })
            .collect()
    }

    fn owns_dlc(&self, app_id: u32) -> bool {
        self.client.apps().is_dlc_installed(AppId(app_id))
    }
    fn on_steam_deck(&self) -> bool {
        self.client.utils().is_steam_running_on_steam_deck()
    }

    fn unlock(&self, achievement: &str) -> bool {
        self.client.user_stats().achievement(achievement).set().is_ok()
    }
    fn is_unlocked(&self, achievement: &str) -> Option<bool> {
        self.client.user_stats().achievement(achievement).get().ok()
    }
    fn achievement_progress(&self, achievement: &str, current: u32, max: u32) -> bool {
        let name = cstr(achievement);
        unsafe { sys::SteamAPI_ISteamUserStats_IndicateAchievementProgress(sys::SteamAPI_SteamUserStats_v013(), name.as_ptr(), current, max) }
    }
    fn stat(&self, name: &str) -> Option<i32> {
        self.client.user_stats().get_stat_i32(name).ok()
    }
    fn set_stat(&self, name: &str, value: i32) -> bool {
        self.client.user_stats().set_stat_i32(name, value).is_ok()
    }
    fn stat_f32(&self, name: &str) -> Option<f32> {
        self.client.user_stats().get_stat_f32(name).ok()
    }
    fn set_stat_f32(&self, name: &str, value: f32) -> bool {
        self.client.user_stats().set_stat_f32(name, value).is_ok()
    }
    fn store_stats(&self) -> bool {
        self.client.user_stats().store_stats().is_ok()
    }

    fn submit_score(&self, board: &str, spec: BoardSpec, score: i32, keep_best: bool, details: &[i32]) -> RequestId {
        let request = self.id();
        let details = details.to_vec();
        self.with_board(
            board,
            Some(spec),
            move |board| Deferred::Upload { request, board, score, keep_best, details },
            move |e| PlatformEvent::BoardSubmitted { request, result: Err(e) },
        );
        request
    }

    fn fetch_scores(&self, board: &str, scope: BoardScope, start: i32, end: i32) -> RequestId {
        let request = self.id();
        self.with_board(
            board,
            None,
            move |board| Deferred::Download { request, board, scope, start, end },
            move |e| PlatformEvent::BoardEntries { request, result: Err(e) },
        );
        request
    }

    fn cloud_read(&self, file: &str) -> Option<Vec<u8>> {
        let rs = self.client.remote_storage();
        if !rs.is_cloud_enabled_for_app() {
            return None;
        }
        let f = rs.file(file);
        if !f.exists() {
            return None;
        }
        let mut out = Vec::new();
        f.read().read_to_end(&mut out).ok()?;
        Some(out)
    }
    fn cloud_write(&self, file: &str, data: &[u8]) -> bool {
        let rs = self.client.remote_storage();
        if !rs.is_cloud_enabled_for_app() {
            return false;
        }
        let mut w = rs.file(file).write();
        w.write_all(data).is_ok()
        // The writer commits on drop (FileWriteStreamClose).
    }

    fn set_presence(&self, key: &str, value: Option<&str>) -> bool {
        self.client.friends().set_rich_presence(key, value)
    }
    fn clear_presence(&self) {
        self.client.friends().clear_rich_presence()
    }

    fn lobby_create(&self, kind: LobbyKind, max_members: u32) -> RequestId {
        let request = self.id();
        let (ev, lobbies) = (self.events.clone(), self.lobbies.clone());
        let ty = match kind {
            LobbyKind::Private => LobbyType::Private,
            LobbyKind::FriendsOnly => LobbyType::FriendsOnly,
            LobbyKind::Public => LobbyType::Public,
        };
        self.client.matchmaking().create_lobby(ty, max_members.min(250), move |r| {
            let result = r.map(|l| l.raw()).map_err(|e| e.to_string());
            if let Ok(l) = result {
                lobbies.lock().unwrap().insert(l);
            }
            push(&ev, PlatformEvent::LobbyCreated { request, result });
        });
        request
    }
    fn lobby_join(&self, lobby: u64) -> RequestId {
        let request = self.id();
        let (ev, lobbies) = (self.events.clone(), self.lobbies.clone());
        self.client.matchmaking().join_lobby(LobbyId::from_raw(lobby), move |r| {
            let result = r.map(|l| l.raw()).map_err(|_| "could not join the lobby".to_string());
            if let Ok(l) = result {
                lobbies.lock().unwrap().insert(l);
            }
            push(&ev, PlatformEvent::LobbyJoined { request, result });
        });
        request
    }
    fn lobby_list(&self, query: &LobbyQuery) -> RequestId {
        let request = self.id();
        let (deferred, ev, query) = (self.deferred.clone(), self.events.clone(), *query);
        let version = query.version.to_string();
        let mm = self.client.matchmaking();
        // Filters apply to the next RequestLobbyList only, so they are set right before it.
        mm.add_request_lobby_list_string_filter(StringFilter(LobbyKey::new(catalog::lobby_keys::GAME), catalog::GAME, StringFilterKind::Equal));
        mm.add_request_lobby_list_string_filter(StringFilter(LobbyKey::new(catalog::lobby_keys::VERSION), &version, StringFilterKind::Equal));
        if let Some(mode) = query.mode {
            mm.add_request_lobby_list_string_filter(StringFilter(LobbyKey::new(catalog::lobby_keys::MODE), mode.as_str(), StringFilterKind::Equal));
        }
        if query.open_only {
            mm.add_request_lobby_list_string_filter(StringFilter(LobbyKey::new(catalog::lobby_keys::STARTED), "1", StringFilterKind::NotEqual));
        }
        mm.set_request_lobby_list_result_count_filter(query.max_results.max(1) as u64);
        mm.request_lobby_list(move |r| match r {
            Ok(ids) => deferred.lock().unwrap().push(Deferred::LobbyList { request, ids: ids.into_iter().map(|l| l.raw()).collect(), query }),
            Err(e) => push(&ev, PlatformEvent::LobbyList { request, result: Err(e.to_string()) }),
        });
        request
    }
    fn lobby_leave(&self, lobby: u64) {
        self.client.matchmaking().leave_lobby(LobbyId::from_raw(lobby));
        let mut l = self.lobbies.lock().unwrap();
        l.remove(&lobby);
        if l.is_empty() {
            self.peers.lock().unwrap().clear();
        }
    }
    fn lobby_set_data(&self, lobby: u64, key: &str, value: &str) -> bool {
        self.client.matchmaking().set_lobby_data(LobbyId::from_raw(lobby), key, value)
    }
    fn lobby_data(&self, lobby: u64, key: &str) -> Option<String> {
        self.client.matchmaking().lobby_data(LobbyId::from_raw(lobby), key)
    }
    fn lobby_set_joinable(&self, lobby: u64, joinable: bool) -> bool {
        self.client.matchmaking().set_lobby_joinable(LobbyId::from_raw(lobby), joinable)
    }
    fn lobby_members(&self, lobby: u64) -> Vec<u64> {
        self.client.matchmaking().lobby_members(LobbyId::from_raw(lobby)).into_iter().map(|s| s.raw()).collect()
    }
    fn lobby_owner(&self, lobby: u64) -> u64 {
        self.client.matchmaking().lobby_owner(LobbyId::from_raw(lobby)).raw()
    }
    fn lobby_invite_dialog(&self, lobby: u64) {
        self.client.friends().activate_invite_dialog(LobbyId::from_raw(lobby))
    }
    fn lobby_invite(&self, lobby: u64, friend: u64) -> bool {
        unsafe { sys::SteamAPI_ISteamMatchmaking_InviteUserToLobby(sys::SteamAPI_SteamMatchmaking_v009(), lobby, friend) }
    }

    fn send(&self, to: u64, channel: u32, data: &[u8], reliable: bool) -> bool {
        // `poll` only reads 0..CHANNELS: bytes sent elsewhere would never come out.
        if channel >= CHANNELS {
            return false;
        }
        let flags = if reliable { SendFlags::RELIABLE } else { SendFlags::UNRELIABLE_NO_DELAY };
        self.client
            .networking_messages()
            .send_message_to_user(NetworkingIdentity::new_steam_id(SteamId::from_raw(to)), flags, data, channel)
            .is_ok()
    }

    fn inventory_all(&self) -> RequestId {
        let r = self.id();
        self.start_inventory(r, |inv, h| unsafe { sys::SteamAPI_ISteamInventory_GetAllItems(inv, h) })
    }
    fn inventory_grant(&self, def: i32) -> RequestId {
        let r = self.id();
        #[cfg(feature = "inventory-grants")]
        {
            self.start_inventory(r, |inv, h| unsafe { sys::SteamAPI_ISteamInventory_AddPromoItem(inv, h, def) })
        }
        #[cfg(not(feature = "inventory-grants"))]
        {
            push(&self.events, PlatformEvent::Inventory { request: r, result: Err(format!("itemdef {def}: built without the inventory-grants feature")) });
            r
        }
    }
    #[cfg(feature = "legacy-inventory")]
    fn inventory_drop(&self, generator_def: i32) -> RequestId {
        let r = self.id();
        self.start_inventory(r, |inv, h| unsafe { sys::SteamAPI_ISteamInventory_TriggerItemDrop(inv, h, generator_def) })
    }
    #[cfg(feature = "legacy-inventory")]
    fn inventory_consume(&self, item_id: u64, quantity: u32) -> RequestId {
        let r = self.id();
        self.start_inventory(r, |inv, h| unsafe { sys::SteamAPI_ISteamInventory_ConsumeItem(inv, h, item_id, quantity) })
    }
    #[cfg(feature = "legacy-inventory")]
    fn inventory_exchange(&self, generate: &[i32], destroy: &[u64]) -> RequestId {
        let r = self.id();
        let gen_qty = vec![1u32; generate.len()];
        let destroy_qty = vec![1u32; destroy.len()];
        self.start_inventory(r, |inv, h| unsafe {
            sys::SteamAPI_ISteamInventory_ExchangeItems(
                inv,
                h,
                generate.as_ptr(),
                gen_qty.as_ptr(),
                generate.len() as u32,
                destroy.as_ptr(),
                destroy_qty.as_ptr(),
                destroy.len() as u32,
            )
        })
    }

    fn overlay(&self, dialog: Overlay) {
        self.client.friends().activate_game_overlay(dialog.steam_name())
    }
    fn overlay_user(&self, user: u64) {
        self.client.friends().activate_game_overlay_to_user("steamid", SteamId::from_raw(user))
    }
    fn overlay_store(&self, app_id: u32) {
        self.client.friends().activate_game_overlay_to_store(AppId(app_id), OverlayToStoreFlag::None)
    }
    fn timeline_mode(&self, mode: RecordingMode) {
        self.client.timeline().set_timeline_game_mode(match mode {
            RecordingMode::Playing => TimelineGameMode::Playing,
            RecordingMode::Lobby => TimelineGameMode::Staging,
            RecordingMode::Menus => TimelineGameMode::Menus,
            RecordingMode::Loading => TimelineGameMode::LoadingScreen,
        })
    }
    fn timeline_marker(&self, m: &Marker) {
        let clip = if m.featured { TimelineEventClipPriority::Featured } else { TimelineEventClipPriority::Standard };
        let (title, desc) = (m.title.replace('\0', ""), m.description.replace('\0', ""));
        self.client.timeline().add_timeline_event(m.icon, &title, &desc, m.priority.min(catalog::TIMELINE_MAX_PRIORITY), 0.0, Duration::ZERO, clip)
    }
    fn timeline_state(&self, description: &str) {
        self.client.timeline().set_timeline_state_description(&description.replace('\0', ""), Duration::ZERO)
    }

    fn input_frame(&self, set: &catalog::ActionSet) -> Option<PadFrame> {
        let input = self.client.input();
        let mut st = self.input.lock().unwrap();
        if !st.ready {
            // Lazily: a game that never asks for Steam Input keeps its own controller handling.
            st.ready = input.init(false);
            if !st.ready {
                return None;
            }
        }
        let pad = first_pad(&input)?;
        // Handles are 0 until Steam has loaded the action manifest: look them up again then.
        if st.sets.get(set.name).is_some_and(|(h, _)| *h == 0) {
            st.sets.remove(set.name);
        }
        let (handle, actions) = st.sets.entry(set.name).or_insert_with(|| {
            let acts = set
                .actions
                .iter()
                .map(|a| {
                    let h = match a.kind {
                        catalog::ActionKind::Button => input.get_digital_action_handle(a.name),
                        _ => input.get_analog_action_handle(a.name),
                    };
                    (a.name, a.kind, h)
                })
                .collect();
            (input.get_action_set_handle(set.name), acts)
        });
        input.activate_action_set_handle(pad, *handle);
        let mut f = PadFrame::default();
        for &(name, kind, h) in actions.iter() {
            match kind {
                catalog::ActionKind::Button => f.buttons.push((name, input.get_digital_action_data(pad, h).bState)),
                _ => {
                    let d = input.get_analog_action_data(pad, h);
                    f.analog.push((name, [d.x, d.y]));
                }
            }
        }
        Some(f)
    }
    fn input_bindings(&self) -> bool {
        if !self.input.lock().unwrap().ready {
            return false;
        }
        let input = self.client.input();
        first_pad(&input).is_some_and(|pad| input.show_binding_panel(pad))
    }
    fn pads(&self) -> Option<&dyn crate::input::PadServices> {
        Some(self)
    }
}

/// The first connected controller. Not `get_connected_controllers().first()`: in 0.13.1 that Vec
/// keeps all STEAM_INPUT_MAX_COUNT slots (`shrink_to` trims capacity, not length), so it is never
/// empty and its first entry is handle 0 when nothing is connected.
fn first_pad(input: &steamworks::Input) -> Option<sys::InputHandle_t> {
    let mut handles = [0 as sys::InputHandle_t; sys::STEAM_INPUT_MAX_COUNT as usize];
    let n = input.get_connected_controllers_slice(&mut handles[..]);
    handles[..n.min(handles.len())].iter().copied().find(|&h| h != 0)
}

impl Drop for SteamPlatform {
    fn drop(&mut self) {
        let mm = self.client.matchmaking();
        for &l in self.lobbies.lock().unwrap().iter() {
            mm.leave_lobby(LobbyId::from_raw(l));
        }
    }
}

// Struct layouts the raw calls depend on (SDK 1.64, 8-byte packing on Windows).
#[cfg(target_os = "windows")]
const _: () = assert!(std::mem::size_of::<sys::SteamItemDetails_t>() == 16);
