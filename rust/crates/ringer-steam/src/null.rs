//! The platform when there is no Steam (wasm32, Steam not running, tests): everything in memory.
//!
//! Achievements, stats, cloud files, presence and inventory live in the platform itself.
//! Leaderboards, lobbies and P2P live in a [`NullHub`] that several `NullPlatform`s can share,
//! so two "players" in one process (tests, ringer-net's loopback) can create, list and join
//! lobbies and exchange messages exactly as over Steam. Every call that returns a [`RequestId`]
//! answers on the next [`Platform::poll`].

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::boards::{keep, rank};
use crate::catalog::{self, ActionSet};
use crate::lobby::{LobbyMeta, LobbyQuery, LobbySummary};
use crate::*;

/// First null lobby id (Steam lobby ids are SteamIDs of the chat type; these just look alike).
const LOBBY_BASE: u64 = 0x0186_0000_0000_0000;

struct BoardRow {
    user: u64,
    score: i32,
    details: Vec<i32>,
}

struct NullLobby {
    owner: u64,
    members: Vec<u64>,
    data: BTreeMap<String, String>,
    kind: LobbyKind,
    max: usize,
    joinable: bool,
}

#[derive(Default)]
struct HubState {
    names: BTreeMap<u64, String>,
    boards: HashMap<String, (BoardSpec, Vec<BoardRow>)>,
    lobbies: BTreeMap<u64, NullLobby>,
    next_lobby: u64,
    /// Events for each user, delivered at their next poll.
    inbox: HashMap<u64, Vec<PlatformEvent>>,
}

/// Shared leaderboards, lobbies and P2P for null platforms in one process.
#[derive(Clone, Default)]
pub struct NullHub(Arc<Mutex<HubState>>);

impl NullHub {
    pub fn new() -> Self {
        Self::default()
    }

    /// A signed-in player on this hub (`user()` answers with this id and name).
    pub fn player(&self, id: u64, name: &str) -> NullPlatform {
        self.0.lock().unwrap().names.insert(id, name.into());
        NullPlatform { hub: self.clone(), me: id, signed_in: true, ..NullPlatform::default() }
    }
}

#[derive(Default)]
struct Local {
    achievements: BTreeSet<String>,
    stats: BTreeMap<String, i32>,
    stats_f: BTreeMap<String, f32>,
    cloud: BTreeMap<String, Vec<u8>>,
    presence: BTreeMap<String, String>,
    items: Vec<InventoryItem>,
    timeline: Vec<Marker>,
    events: Vec<PlatformEvent>,
}

/// A scripted Steam Input controller for tests: what [`Platform::input_frame`] answers for an
/// action set (by name). Empty = no Steam controller (the default).
#[derive(Clone, Default)]
pub struct PadFeed(Arc<Mutex<BTreeMap<&'static str, PadFrame>>>);

impl PadFeed {
    /// The frame the set answers from now on (None: the set has no controller).
    pub fn set(&self, set: &ActionSet, frame: Option<PadFrame>) {
        let mut m = self.0.lock().unwrap();
        match frame {
            Some(f) => {
                m.insert(set.name, f);
            }
            None => {
                m.remove(set.name);
            }
        }
    }
}

/// See the module docs. `NullPlatform::default()` is a lone, signed-out player (id 0) on its own hub.
#[derive(Default)]
pub struct NullPlatform {
    next: AtomicU64,
    hub: NullHub,
    me: u64,
    signed_in: bool,
    local: Mutex<Local>,
    pad: PadFeed,
}

impl NullPlatform {
    /// The scripted controller this platform reports through `input_frame` (tests).
    pub fn pad_feed(&self) -> PadFeed {
        self.pad.clone()
    }
    fn id(&self) -> RequestId {
        RequestId(self.next.fetch_add(1, Ordering::Relaxed) + 1)
    }
    fn answer(&self, e: PlatformEvent) {
        self.local.lock().unwrap().events.push(e);
    }

    /// A rich presence value as set (for tests and a local "what friends would see").
    pub fn presence(&self, key: &str) -> Option<String> {
        self.local.lock().unwrap().presence.get(key).cloned()
    }
    /// Timeline markers added so far.
    pub fn timeline_log(&self) -> Vec<Marker> {
        self.local.lock().unwrap().timeline.clone()
    }
}

fn summary(id: u64, l: &NullLobby) -> Option<LobbySummary> {
    let meta = LobbyMeta::read(|k| l.data.get(k).cloned())?;
    Some(LobbySummary { id, meta, members: l.members.len(), max: l.max })
}

impl Platform for NullPlatform {
    fn kind(&self) -> PlatformKind {
        PlatformKind::Null
    }
    fn poll(&self) -> Vec<PlatformEvent> {
        let mut out = std::mem::take(&mut self.local.lock().unwrap().events);
        out.extend(self.hub.0.lock().unwrap().inbox.remove(&self.me).unwrap_or_default());
        out
    }
    fn user(&self) -> Option<UserInfo> {
        let name = self.hub.0.lock().unwrap().names.get(&self.me).cloned()?;
        self.signed_in.then(|| UserInfo { id: self.me, name, language: "english".into(), on_steam_deck: false })
    }
    fn friends(&self) -> Vec<FriendInfo> {
        let hub = self.hub.0.lock().unwrap();
        hub.names.iter().filter(|(id, _)| **id != self.me).map(|(&id, name)| FriendInfo { id, name: name.clone(), online: true, playing_app: 0, status: None }).collect()
    }
    fn owns_dlc(&self, _: u32) -> bool {
        false
    }
    fn on_steam_deck(&self) -> bool {
        false
    }

    fn unlock(&self, achievement: &str) -> bool {
        self.local.lock().unwrap().achievements.insert(achievement.into());
        true
    }
    fn is_unlocked(&self, achievement: &str) -> Option<bool> {
        Some(self.local.lock().unwrap().achievements.contains(achievement))
    }
    fn achievement_progress(&self, _: &str, current: u32, max: u32) -> bool {
        current < max
    }
    fn stat(&self, name: &str) -> Option<i32> {
        Some(self.local.lock().unwrap().stats.get(name).copied().unwrap_or(0))
    }
    fn set_stat(&self, name: &str, value: i32) -> bool {
        self.local.lock().unwrap().stats.insert(name.into(), value);
        true
    }
    fn stat_f32(&self, name: &str) -> Option<f32> {
        Some(self.local.lock().unwrap().stats_f.get(name).copied().unwrap_or(0.0))
    }
    fn set_stat_f32(&self, name: &str, value: f32) -> bool {
        self.local.lock().unwrap().stats_f.insert(name.into(), value);
        true
    }
    fn store_stats(&self) -> bool {
        true
    }

    fn submit_score(&self, board: &str, spec: BoardSpec, score: i32, keep_best: bool, details: &[i32]) -> RequestId {
        let request = self.id();
        let result = {
            let mut hub = self.hub.0.lock().unwrap();
            let (spec, rows) = hub.boards.entry(board.into()).or_insert_with(|| (spec, Vec::new()));
            let spec = *spec;
            let pos = |rows: &Vec<BoardRow>, me| rows.iter().position(|r| r.user == me).map(|i| i as i32 + 1).unwrap_or(0);
            let previous_rank = pos(rows, self.me);
            let old = rows.iter().find(|r| r.user == self.me).map(|r| r.score);
            let (stored, changed) = keep(spec, keep_best, old, score);
            if changed {
                rows.retain(|r| r.user != self.me);
                rows.push(BoardRow { user: self.me, score: stored, details: details.to_vec() });
                rank(spec, rows, |r| r.score);
            }
            SubmitResult { score, changed, rank: pos(rows, self.me), previous_rank }
        };
        self.answer(PlatformEvent::BoardSubmitted { request, result: Ok(result) });
        request
    }
    fn fetch_scores(&self, board: &str, scope: BoardScope, start: i32, end: i32) -> RequestId {
        let request = self.id();
        let result = {
            let hub = self.hub.0.lock().unwrap();
            match hub.boards.get(board) {
                None => Err(format!("no leaderboard {board:?}")),
                Some((_, rows)) => {
                    let me = rows.iter().position(|r| r.user == self.me).map(|i| i as i32 + 1);
                    let (lo, hi) = match (scope, me) {
                        (BoardScope::Global, _) => (start, end),
                        (BoardScope::AroundMe, Some(r)) => (r + start, r + end),
                        (BoardScope::AroundMe, None) => (1, 0),
                        (BoardScope::Friends, _) => (1, i32::MAX),
                    };
                    Ok(rows
                        .iter()
                        .enumerate()
                        .map(|(i, r)| (i as i32 + 1, r))
                        .filter(|(rk, _)| *rk >= lo.max(1) && *rk <= hi)
                        .map(|(rk, r)| BoardEntry { user: r.user, name: hub.names.get(&r.user).cloned().unwrap_or_else(|| "You".into()), rank: rk, score: r.score, details: r.details.clone() })
                        .collect())
                }
            }
        };
        self.answer(PlatformEvent::BoardEntries { request, result });
        request
    }

    fn cloud_read(&self, file: &str) -> Option<Vec<u8>> {
        self.local.lock().unwrap().cloud.get(file).cloned()
    }
    fn cloud_write(&self, file: &str, data: &[u8]) -> bool {
        self.local.lock().unwrap().cloud.insert(file.into(), data.to_vec());
        true
    }

    fn set_presence(&self, key: &str, value: Option<&str>) -> bool {
        let mut l = self.local.lock().unwrap();
        match value {
            Some(v) => l.presence.insert(key.into(), v.into()),
            None => l.presence.remove(key),
        };
        true
    }
    fn clear_presence(&self) {
        self.local.lock().unwrap().presence.clear();
    }

    fn lobby_create(&self, kind: LobbyKind, max_members: u32) -> RequestId {
        let request = self.id();
        let id = {
            let mut hub = self.hub.0.lock().unwrap();
            hub.next_lobby += 1;
            let id = LOBBY_BASE + hub.next_lobby;
            hub.lobbies.insert(id, NullLobby { owner: self.me, members: vec![self.me], data: BTreeMap::new(), kind, max: max_members.clamp(1, 250) as usize, joinable: true });
            id
        };
        self.answer(PlatformEvent::LobbyCreated { request, result: Ok(id) });
        request
    }
    fn lobby_join(&self, lobby: u64) -> RequestId {
        let request = self.id();
        let result = {
            let mut hub = self.hub.0.lock().unwrap();
            let me = self.me;
            let others = match hub.lobbies.get_mut(&lobby) {
                Some(l) if l.members.contains(&me) => Ok(Vec::new()),
                Some(l) if l.joinable && l.members.len() < l.max => {
                    let others = l.members.clone();
                    l.members.push(me);
                    Ok(others)
                }
                _ => Err("could not join the lobby".to_string()),
            };
            for &o in others.iter().flatten() {
                hub.inbox.entry(o).or_default().push(PlatformEvent::LobbyMember { lobby, user: me, change: LobbyChange::Entered });
            }
            others.map(|_| lobby)
        };
        self.answer(PlatformEvent::LobbyJoined { request, result });
        request
    }
    fn lobby_list(&self, query: &LobbyQuery) -> RequestId {
        let request = self.id();
        let list = {
            let hub = self.hub.0.lock().unwrap();
            hub.lobbies
                .iter()
                .filter(|(_, l)| l.kind == LobbyKind::Public && l.joinable)
                .filter_map(|(&id, l)| summary(id, l))
                .filter(|s| query.accepts(&s.meta))
                .take(query.max_results as usize)
                .collect()
        };
        self.answer(PlatformEvent::LobbyList { request, result: Ok(list) });
        request
    }
    fn lobby_leave(&self, lobby: u64) {
        let mut hub = self.hub.0.lock().unwrap();
        let me = self.me;
        let Some(l) = hub.lobbies.get_mut(&lobby) else { return };
        if !l.members.contains(&me) {
            return;
        }
        l.members.retain(|&m| m != me);
        if l.owner == me {
            l.owner = l.members.first().copied().unwrap_or(0);
        }
        let others = l.members.clone();
        if others.is_empty() {
            hub.lobbies.remove(&lobby);
        }
        for o in others {
            hub.inbox.entry(o).or_default().push(PlatformEvent::LobbyMember { lobby, user: me, change: LobbyChange::Left });
        }
    }
    fn lobby_set_data(&self, lobby: u64, key: &str, value: &str) -> bool {
        let mut hub = self.hub.0.lock().unwrap();
        let Some(l) = hub.lobbies.get_mut(&lobby) else { return false };
        if l.owner != self.me {
            return false;
        }
        l.data.insert(key.into(), value.into());
        for m in l.members.clone() {
            hub.inbox.entry(m).or_default().push(PlatformEvent::LobbyDataChanged { lobby });
        }
        true
    }
    fn lobby_data(&self, lobby: u64, key: &str) -> Option<String> {
        self.hub.0.lock().unwrap().lobbies.get(&lobby)?.data.get(key).cloned()
    }
    fn lobby_set_joinable(&self, lobby: u64, joinable: bool) -> bool {
        let mut hub = self.hub.0.lock().unwrap();
        match hub.lobbies.get_mut(&lobby) {
            Some(l) if l.owner == self.me => {
                l.joinable = joinable;
                true
            }
            _ => false,
        }
    }
    fn lobby_members(&self, lobby: u64) -> Vec<u64> {
        self.hub.0.lock().unwrap().lobbies.get(&lobby).map(|l| l.members.clone()).unwrap_or_default()
    }
    fn lobby_owner(&self, lobby: u64) -> u64 {
        self.hub.0.lock().unwrap().lobbies.get(&lobby).map(|l| l.owner).unwrap_or(0)
    }
    fn lobby_invite_dialog(&self, _: u64) {}
    fn lobby_invite(&self, lobby: u64, friend: u64) -> bool {
        let mut hub = self.hub.0.lock().unwrap();
        if !hub.names.contains_key(&friend) || !hub.lobbies.get(&lobby).is_some_and(|l| l.members.contains(&self.me)) {
            return false;
        }
        hub.inbox.entry(friend).or_default().push(PlatformEvent::JoinLobbyRequested { lobby, friend: self.me });
        true
    }

    fn send(&self, to: u64, channel: u32, data: &[u8], _reliable: bool) -> bool {
        let mut hub = self.hub.0.lock().unwrap();
        // As on Steam: only peers sharing a lobby get through.
        let shared = hub.lobbies.values().any(|l| l.members.contains(&self.me) && l.members.contains(&to));
        if channel >= CHANNELS || !shared || to == self.me {
            return false;
        }
        hub.inbox.entry(to).or_default().push(PlatformEvent::Message { from: self.me, channel, data: data.to_vec() });
        true
    }

    fn inventory_all(&self) -> RequestId {
        let request = self.id();
        let items = self.local.lock().unwrap().items.clone();
        self.answer(PlatformEvent::Inventory { request, result: Ok(items) });
        request
    }
    fn inventory_grant(&self, def: i32) -> RequestId {
        let request = self.id();
        let result = {
            let mut l = self.local.lock().unwrap();
            if !catalog::EARNED_ITEMS.iter().any(|e| e.def == def) {
                Err(format!("itemdef {def} is not an earned item"))
            } else if l.items.iter().any(|i| i.def == def && !i.removed) {
                Ok(Vec::new()) // a promo item is granted once
            } else {
                let item = InventoryItem { item_id: 1000 + l.items.len() as u64, def, quantity: 1, removed: false, dynamic_props: String::new() };
                l.items.push(item.clone());
                Ok(vec![item])
            }
        };
        self.answer(PlatformEvent::Inventory { request, result });
        request
    }
    #[cfg(feature = "legacy-inventory")]
    fn inventory_drop(&self, _: i32) -> RequestId {
        let request = self.id();
        self.answer(PlatformEvent::Inventory { request, result: Ok(Vec::new()) });
        request
    }
    #[cfg(feature = "legacy-inventory")]
    fn inventory_consume(&self, item_id: u64, quantity: u32) -> RequestId {
        let request = self.id();
        let result = {
            let mut l = self.local.lock().unwrap();
            match l.items.iter_mut().find(|i| i.item_id == item_id && !i.removed) {
                Some(i) => {
                    i.quantity = i.quantity.saturating_sub(quantity.min(u16::MAX as u32) as u16);
                    i.removed = i.quantity == 0;
                    Ok(vec![i.clone()])
                }
                None => Err("no such item".to_string()),
            }
        };
        self.answer(PlatformEvent::Inventory { request, result });
        request
    }
    #[cfg(feature = "legacy-inventory")]
    fn inventory_exchange(&self, _: &[i32], _: &[u64]) -> RequestId {
        let request = self.id();
        self.answer(PlatformEvent::Inventory { request, result: Err("no exchange recipes on the null platform".into()) });
        request
    }

    fn overlay(&self, _: Overlay) {}
    fn overlay_user(&self, _: u64) {}
    fn overlay_store(&self, _: u32) {}

    fn timeline_mode(&self, _: RecordingMode) {}
    fn timeline_marker(&self, marker: &Marker) {
        self.local.lock().unwrap().timeline.push(marker.clone());
    }
    fn timeline_state(&self, _: &str) {}

    fn input_frame(&self, set: &ActionSet) -> Option<PadFrame> {
        self.pad.0.lock().unwrap().get(set.name).cloned()
    }
    fn input_bindings(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{BOARD_RACE, BOARD_WINS};
    use crate::lobby::{LobbyMode, publish};

    fn one<T>(p: &NullPlatform, pick: impl Fn(PlatformEvent) -> Option<T>) -> T {
        let mut got: Vec<T> = p.poll().into_iter().filter_map(pick).collect();
        assert_eq!(got.len(), 1);
        got.remove(0)
    }

    #[test]
    fn local_state_is_kept_in_memory() {
        let p = NullPlatform::default();
        assert_eq!(p.kind(), PlatformKind::Null);
        assert!(p.user().is_none());
        assert_eq!(p.is_unlocked("FIRST_WIN"), Some(false));
        assert!(p.unlock("FIRST_WIN"));
        assert_eq!(p.is_unlocked("FIRST_WIN"), Some(true));
        assert!(p.set_stat("games_won", 3) && p.set_stat_f32("race_best_time", 38.5));
        assert_eq!((p.stat("games_won"), p.stat_f32("race_best_time")), (Some(3), Some(38.5)));
        assert!(p.cloud_write("a.json", b"x"));
        assert_eq!(p.cloud_read("a.json").as_deref(), Some(&b"x"[..]));
        assert!(p.poll().is_empty());
    }

    #[test]
    fn every_request_answers_on_the_next_poll() {
        let p = NullPlatform::default();
        #[allow(unused_mut)]
        let mut reqs = vec![
            p.submit_score("b", BoardSpec::MOST, 1, true, &[]),
            p.fetch_scores("b", BoardScope::Global, 1, 10),
            p.lobby_create(LobbyKind::Public, 4),
            p.lobby_join(1),
            p.lobby_list(&LobbyQuery::new(2)),
            p.inventory_all(),
            p.inventory_grant(2001),
        ];
        #[cfg(feature = "legacy-inventory")]
        reqs.extend([p.inventory_drop(900), p.inventory_consume(1, 1), p.inventory_exchange(&[1], &[2])]);
        let ids: BTreeSet<RequestId> = p
            .poll()
            .into_iter()
            .filter_map(|e| match e {
                PlatformEvent::BoardSubmitted { request, .. }
                | PlatformEvent::BoardEntries { request, .. }
                | PlatformEvent::LobbyCreated { request, .. }
                | PlatformEvent::LobbyJoined { request, .. }
                | PlatformEvent::LobbyList { request, .. }
                | PlatformEvent::Inventory { request, .. } => Some(request),
                _ => None,
            })
            .collect();
        assert_eq!(ids, reqs.into_iter().collect());
        assert!(p.poll().is_empty());
    }

    #[test]
    fn boards_keep_best_and_rank_across_players() {
        let hub = NullHub::new();
        let (a, b) = (hub.player(1, "Ann"), hub.player(2, "Bo"));
        let spec = BOARD_RACE.spec;
        a.submit_score(BOARD_RACE.api, spec, 45_000, true, &[1, 2]);
        let r = one(&a, |e| if let PlatformEvent::BoardSubmitted { result, .. } = e { Some(result.unwrap()) } else { None });
        assert_eq!((r.rank, r.changed), (1, true));
        b.submit_score(BOARD_RACE.api, spec, 40_000, true, &[]);
        assert_eq!(one(&b, |e| if let PlatformEvent::BoardSubmitted { result, .. } = e { Some(result.unwrap().rank) } else { None }), 1);
        // A slower run doesn't replace Ann's best.
        a.submit_score(BOARD_RACE.api, spec, 50_000, true, &[]);
        let r = one(&a, |e| if let PlatformEvent::BoardSubmitted { result, .. } = e { Some(result.unwrap()) } else { None });
        assert_eq!((r.changed, r.rank, r.previous_rank), (false, 2, 2));
        a.fetch_scores(BOARD_RACE.api, BoardScope::Global, 1, 10);
        let rows = one(&a, |e| if let PlatformEvent::BoardEntries { result, .. } = e { Some(result.unwrap()) } else { None });
        assert_eq!(rows.iter().map(|r| (r.name.as_str(), r.rank, r.score)).collect::<Vec<_>>(), [("Bo", 1, 40_000), ("Ann", 2, 45_000)]);
        assert_eq!(rows[1].details, [1, 2]);
        a.fetch_scores(BOARD_RACE.api, BoardScope::AroundMe, 0, 0);
        assert_eq!(one(&a, |e| if let PlatformEvent::BoardEntries { result, .. } = e { Some(result.unwrap()) } else { None })[0].user, 1);
        a.fetch_scores(BOARD_WINS.api, BoardScope::Global, 1, 10);
        assert!(one(&a, |e| if let PlatformEvent::BoardEntries { result, .. } = e { Some(result) } else { None }).is_err());
    }

    #[test]
    fn lobbies_list_join_invite_and_p2p() {
        let hub = NullHub::new();
        let (host, guest, stranger) = (hub.player(1, "Host"), hub.player(2, "Guest"), hub.player(3, "Stranger"));
        host.lobby_create(LobbyKind::Public, 2);
        let lobby = one(&host, |e| if let PlatformEvent::LobbyCreated { result, .. } = e { Some(result.unwrap()) } else { None });
        let meta = LobbyMeta { mode: LobbyMode::Ring, arena: "ice".into(), version: 2, name: "Room".into(), host: "Host".into(), started: false };
        assert!(publish(&host, lobby, &meta));
        assert!(!guest.lobby_set_data(lobby, "name", "mine"), "only the owner writes lobby data");
        host.poll();

        guest.lobby_list(&LobbyQuery::new(2));
        let list = one(&guest, |e| if let PlatformEvent::LobbyList { result, .. } = e { Some(result.unwrap()) } else { None });
        assert_eq!(list, vec![LobbySummary { id: lobby, meta: meta.clone(), members: 1, max: 2 }]);
        guest.lobby_list(&LobbyQuery::new(3));
        assert!(one(&guest, |e| if let PlatformEvent::LobbyList { result, .. } = e { Some(result.unwrap()) } else { None }).is_empty());

        // Strangers can't message anyone they don't share a lobby with.
        assert!(!stranger.send(1, 0, b"hi", true));

        guest.lobby_join(lobby);
        assert_eq!(one(&guest, |e| if let PlatformEvent::LobbyJoined { result, .. } = e { Some(result) } else { None }), Ok(lobby));
        assert_eq!(host.poll(), vec![PlatformEvent::LobbyMember { lobby, user: 2, change: LobbyChange::Entered }]);
        assert_eq!(host.lobby_members(lobby), [1, 2]);

        // Full: a third player can't join.
        stranger.lobby_join(lobby);
        assert!(one(&stranger, |e| if let PlatformEvent::LobbyJoined { result, .. } = e { Some(result) } else { None }).is_err());

        assert_eq!(crate::lobby::broadcast(&host, lobby, 1, 2, &[1, 2, 3], true), 1);
        assert_eq!(guest.poll(), vec![PlatformEvent::Message { from: 1, channel: 2, data: vec![1, 2, 3] }]);
        assert!(!guest.send(1, CHANNELS, b"x", false), "channels are 0..CHANNELS");

        assert!(host.lobby_invite(lobby, 3));
        assert_eq!(stranger.poll(), vec![PlatformEvent::JoinLobbyRequested { lobby, friend: 1 }]);

        // Closed when the match starts; the owner passes on when the host leaves.
        assert!(host.lobby_set_joinable(lobby, false));
        guest.lobby_list(&LobbyQuery::new(2));
        assert!(one(&guest, |e| if let PlatformEvent::LobbyList { result, .. } = e { Some(result.unwrap()) } else { None }).is_empty());
        host.lobby_leave(lobby);
        assert_eq!(guest.lobby_owner(lobby), 2);
        assert_eq!(guest.poll(), vec![PlatformEvent::LobbyMember { lobby, user: 1, change: LobbyChange::Left }]);
    }

    #[test]
    fn inventory_grants_earned_items_once() {
        let p = NullPlatform::default();
        p.inventory_grant(2001);
        assert_eq!(one(&p, |e| if let PlatformEvent::Inventory { result, .. } = e { Some(result.unwrap().len()) } else { None }), 1);
        p.inventory_grant(2001);
        assert_eq!(one(&p, |e| if let PlatformEvent::Inventory { result, .. } = e { Some(result.unwrap().len()) } else { None }), 0);
        p.inventory_grant(800); // the TS build's paid bag is not grantable
        assert!(one(&p, |e| if let PlatformEvent::Inventory { result, .. } = e { Some(result) } else { None }).is_err());
    }
}
