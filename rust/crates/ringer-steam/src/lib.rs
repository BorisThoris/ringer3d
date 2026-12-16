//! What the game asks of a store platform, behind one small trait.
//!
//! The game never calls Steam directly: it holds a `Box<dyn Platform>` (a Bevy resource; the trait is
//! `Send + Sync`). [`connect`] returns `SteamPlatform` when the `steam` feature is on, the target is
//! native and Steam is running; otherwise [`NullPlatform`], which keeps nothing and answers "no".
//!
//! Every Steam call that waits on the network (leaderboards, lobbies, inventory) returns a
//! [`RequestId`] at once; its answer arrives later as a [`PlatformEvent`] from [`Platform::poll`],
//! which the game calls once per frame. Nothing blocks, so the same game code runs on wasm32.
//! Ids are plain `u64` (SteamID64, lobby id, item id) so no Steam type leaks into the game.

#[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
mod steam;
#[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
pub use steam::SteamPlatform;

/// Valve's Spacewar test app, used until Ringer has its own App ID.
pub const DEV_APP_ID: u32 = 480;

/// Answers to calls that returned a [`RequestId`] carry the same id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RequestId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformKind {
    Null,
    Steam,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserInfo {
    /// SteamID64 (0 on the null platform).
    pub id: u64,
    pub name: String,
    /// Steam's language name for the game ("english", "german", ...).
    pub language: String,
    pub on_steam_deck: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FriendInfo {
    pub id: u64,
    pub name: String,
    pub online: bool,
    /// App the friend is in (0 = none).
    pub playing_app: u32,
    /// Rich presence `status` value, if any.
    pub status: Option<String>,
}

/// How a leaderboard ranks scores. Boards are created on first submit with this spec
/// (if the app allows it); the race board is `Ascending` + `TimeMilliseconds`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardSpec {
    pub ascending: bool,
    pub display: BoardDisplay,
}

impl BoardSpec {
    pub const MOST: Self = Self { ascending: false, display: BoardDisplay::Numeric };
    pub const FASTEST_MS: Self = Self { ascending: true, display: BoardDisplay::TimeMilliseconds };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardDisplay {
    Numeric,
    TimeSeconds,
    TimeMilliseconds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardScope {
    /// Ranks `start..=end` (1-based).
    Global,
    /// `start..=end` relative to the player (e.g. -4..=5).
    AroundMe,
    Friends,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardEntry {
    pub user: u64,
    pub name: String,
    pub rank: i32,
    pub score: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyKind {
    Private,
    FriendsOnly,
    Public,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyChange {
    Entered,
    Left,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryItem {
    pub item_id: u64,
    pub def: i32,
    pub quantity: u16,
    /// Consumed or traded away (flags 0x100 | 0x200).
    pub removed: bool,
    /// The item's `dynamic_props` JSON, verbatim ("" if none).
    pub dynamic_props: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    Friends,
    Community,
    Players,
    Settings,
    Stats,
    Achievements,
}

impl Overlay {
    pub fn steam_name(self) -> &'static str {
        match self {
            Overlay::Friends => "friends",
            Overlay::Community => "community",
            Overlay::Players => "players",
            Overlay::Settings => "settings",
            Overlay::Stats => "stats",
            Overlay::Achievements => "achievements",
        }
    }
}

/// Steam Timeline (game recording) bar colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingMode {
    Playing,
    Lobby,
    Menus,
    Loading,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlatformEvent {
    BoardSubmitted { request: RequestId, result: Result<SubmitResult, String> },
    BoardEntries { request: RequestId, result: Result<Vec<BoardEntry>, String> },
    LobbyCreated { request: RequestId, result: Result<u64, String> },
    LobbyJoined { request: RequestId, result: Result<u64, String> },
    LobbyMember { lobby: u64, user: u64, change: LobbyChange },
    LobbyDataChanged { lobby: u64 },
    /// The player accepted an invite or pressed "Join game" on a friend in a lobby.
    JoinLobbyRequested { lobby: u64, friend: u64 },
    /// "Join game" through rich presence `connect` (no lobby).
    JoinRequested { friend: u64, connect: String },
    Message { from: u64, channel: u32, data: Vec<u8> },
    Inventory { request: RequestId, result: Result<Vec<InventoryItem>, String> },
    OverlayActive(bool),
    /// Microtransaction (InitTxn by our server) approved or declined in the overlay.
    MicroTxn { order: u64, authorized: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubmitResult {
    pub score: i32,
    pub changed: bool,
    pub rank: i32,
    pub previous_rank: i32,
}

/// Everything the game asks of a store platform. Calls that need the network return a
/// [`RequestId`]; their answers come from [`Platform::poll`].
pub trait Platform: Send + Sync {
    fn kind(&self) -> PlatformKind;
    /// Run the platform's callbacks and return what happened since the last poll. Once per frame.
    fn poll(&self) -> Vec<PlatformEvent>;
    fn user(&self) -> Option<UserInfo>;
    fn friends(&self) -> Vec<FriendInfo>;
    /// Whether the player owns and has installed this DLC app id.
    fn owns_dlc(&self, app_id: u32) -> bool;

    // Achievements and stats (written locally; `store_stats` uploads and shows unlock toasts).
    fn unlock(&self, achievement: &str) -> bool;
    fn is_unlocked(&self, achievement: &str) -> Option<bool>;
    /// Steam's "3/10" progress toast for an achievement that unlocks at `max`.
    fn achievement_progress(&self, achievement: &str, current: u32, max: u32) -> bool;
    fn stat(&self, name: &str) -> Option<i32>;
    fn set_stat(&self, name: &str, value: i32) -> bool;
    fn store_stats(&self) -> bool;

    // Leaderboards
    fn submit_score(&self, board: &str, spec: BoardSpec, score: i32, keep_best: bool) -> RequestId;
    fn fetch_scores(&self, board: &str, scope: BoardScope, start: i32, end: i32) -> RequestId;

    // Cloud saves (settings.json, progress.json, wallet.json)
    fn cloud_read(&self, file: &str) -> Option<Vec<u8>>;
    fn cloud_write(&self, file: &str, data: &[u8]) -> bool;

    // Rich presence: keys are Steam's (`steam_display` takes a `#token` from rich_presence.vdf).
    fn set_presence(&self, key: &str, value: Option<&str>) -> bool;
    fn clear_presence(&self);

    // Lobbies and invites
    fn lobby_create(&self, kind: LobbyKind, max_members: u32) -> RequestId;
    fn lobby_join(&self, lobby: u64) -> RequestId;
    fn lobby_leave(&self, lobby: u64);
    fn lobby_set_data(&self, lobby: u64, key: &str, value: &str) -> bool;
    fn lobby_data(&self, lobby: u64, key: &str) -> Option<String>;
    fn lobby_members(&self, lobby: u64) -> Vec<u64>;
    fn lobby_owner(&self, lobby: u64) -> u64;
    /// Open Steam's invite dialog for this lobby.
    fn lobby_invite_dialog(&self, lobby: u64);
    /// Invite one friend directly.
    fn lobby_invite(&self, lobby: u64, friend: u64) -> bool;

    // P2P messages (ISteamNetworkingMessages: relayed, session-less). Received ones come as
    // `PlatformEvent::Message`; sessions from members of our lobbies are accepted.
    fn send(&self, to: u64, channel: u32, data: &[u8], reliable: bool) -> bool;

    // Steam Inventory (answers: `PlatformEvent::Inventory`)
    fn inventory_all(&self) -> RequestId;
    /// A playtime drop from a `playtimegenerator` itemdef; Steam decides whether one is due.
    fn inventory_drop(&self, generator_def: i32) -> RequestId;
    fn inventory_consume(&self, item_id: u64, quantity: u32) -> RequestId;
    /// Make `generate` itemdefs from `destroy` items (bag opening, trade-ups); Steam checks the recipe.
    fn inventory_exchange(&self, generate: &[i32], destroy: &[u64]) -> RequestId;

    // Overlay and game recording
    fn overlay(&self, dialog: Overlay);
    fn overlay_user(&self, user: u64);
    fn timeline_mode(&self, mode: RecordingMode);
    fn timeline_marker(&self, title: &str, description: &str, icon: &str, priority: u32);
}

/// The platform when there is none (wasm32, Steam not running, tests). Remembers nothing.
#[derive(Default)]
pub struct NullPlatform {
    next: std::sync::atomic::AtomicU64,
}

impl NullPlatform {
    fn id(&self) -> RequestId {
        RequestId(self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1)
    }
}

impl Platform for NullPlatform {
    fn kind(&self) -> PlatformKind {
        PlatformKind::Null
    }
    fn poll(&self) -> Vec<PlatformEvent> {
        Vec::new()
    }
    fn user(&self) -> Option<UserInfo> {
        None
    }
    fn friends(&self) -> Vec<FriendInfo> {
        Vec::new()
    }
    fn owns_dlc(&self, _: u32) -> bool {
        false
    }
    fn unlock(&self, _: &str) -> bool {
        false
    }
    fn is_unlocked(&self, _: &str) -> Option<bool> {
        None
    }
    fn achievement_progress(&self, _: &str, _: u32, _: u32) -> bool {
        false
    }
    fn stat(&self, _: &str) -> Option<i32> {
        None
    }
    fn set_stat(&self, _: &str, _: i32) -> bool {
        false
    }
    fn store_stats(&self) -> bool {
        false
    }
    fn submit_score(&self, _: &str, _: BoardSpec, _: i32, _: bool) -> RequestId {
        self.id()
    }
    fn fetch_scores(&self, _: &str, _: BoardScope, _: i32, _: i32) -> RequestId {
        self.id()
    }
    fn cloud_read(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn cloud_write(&self, _: &str, _: &[u8]) -> bool {
        false
    }
    fn set_presence(&self, _: &str, _: Option<&str>) -> bool {
        false
    }
    fn clear_presence(&self) {}
    fn lobby_create(&self, _: LobbyKind, _: u32) -> RequestId {
        self.id()
    }
    fn lobby_join(&self, _: u64) -> RequestId {
        self.id()
    }
    fn lobby_leave(&self, _: u64) {}
    fn lobby_set_data(&self, _: u64, _: &str, _: &str) -> bool {
        false
    }
    fn lobby_data(&self, _: u64, _: &str) -> Option<String> {
        None
    }
    fn lobby_members(&self, _: u64) -> Vec<u64> {
        Vec::new()
    }
    fn lobby_owner(&self, _: u64) -> u64 {
        0
    }
    fn lobby_invite_dialog(&self, _: u64) {}
    fn lobby_invite(&self, _: u64, _: u64) -> bool {
        false
    }
    fn send(&self, _: u64, _: u32, _: &[u8], _: bool) -> bool {
        false
    }
    fn inventory_all(&self) -> RequestId {
        self.id()
    }
    fn inventory_drop(&self, _: i32) -> RequestId {
        self.id()
    }
    fn inventory_consume(&self, _: u64, _: u32) -> RequestId {
        self.id()
    }
    fn inventory_exchange(&self, _: &[i32], _: &[u64]) -> RequestId {
        self.id()
    }
    fn overlay(&self, _: Overlay) {}
    fn overlay_user(&self, _: u64) {}
    fn timeline_mode(&self, _: RecordingMode) {}
    fn timeline_marker(&self, _: &str, _: &str, _: &str, _: u32) {}
}

/// Why [`connect`] fell back to the null platform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectError {
    /// Built without the `steam` feature, or for wasm32.
    NotBuiltIn,
    /// Steam asked us to quit: it is relaunching the game through the Steam client.
    RelaunchingThroughSteam,
    /// Steam is not running, not logged in, or does not license the app.
    Init(String),
}

/// The best platform available. `app_id` is used for the restart-through-Steam check (skipped
/// for [`DEV_APP_ID`] and when `steam_appid.txt` sits beside the exe, as Valve intends for
/// development). On `RelaunchingThroughSteam` the caller should exit at once.
pub fn connect(app_id: u32) -> Result<Box<dyn Platform>, (Box<dyn Platform>, ConnectError)> {
    #[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
    {
        match SteamPlatform::init(app_id) {
            Ok(p) => Ok(Box::new(p)),
            Err(e) => Err((Box::new(NullPlatform::default()), e)),
        }
    }
    #[cfg(not(all(feature = "steam", not(target_arch = "wasm32"))))]
    {
        let _ = app_id;
        Err((Box::new(NullPlatform::default()), ConnectError::NotBuiltIn))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_platform_answers_no_and_counts_requests() {
        let p = NullPlatform::default();
        assert_eq!(p.kind(), PlatformKind::Null);
        assert!(p.user().is_none());
        assert!(!p.unlock("ACH_WIN_ONE_GAME"));
        let a = p.submit_score("ringer_race", BoardSpec::FASTEST_MS, 41_250, true);
        let b = p.inventory_all();
        assert_ne!(a, b);
        assert!(p.poll().is_empty());
    }

    #[test]
    fn platform_is_object_safe_and_shareable() {
        fn assert_send_sync<T: Send + Sync + ?Sized>() {}
        assert_send_sync::<dyn Platform>();
        let _: Box<dyn Platform> = Box::new(NullPlatform::default());
    }
}
