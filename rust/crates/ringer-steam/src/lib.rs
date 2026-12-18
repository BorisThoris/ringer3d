//! What the game asks of a store platform, behind one small trait.
//!
//! The game never calls Steam directly: it holds a `Box<dyn Platform>` (a Bevy resource; the trait is
//! `Send + Sync`). [`connect`] returns `SteamPlatform` when the `steam` feature is on, the target is
//! native and Steam is running; otherwise [`NullPlatform`], which keeps everything in memory.
//!
//! Every Steam call that waits on the network (leaderboards, lobbies, inventory) returns a
//! [`RequestId`] at once; its answer arrives later as a [`PlatformEvent`] from [`Platform::poll`],
//! which the game calls once per frame. Nothing blocks, so the same game code runs on wasm32.
//! Ids are plain `u64` (SteamID64, lobby id, item id) so no Steam type leaks into the game.
//!
//! - [`catalog`]: every name the game reports (achievements, stats, boards, presence tokens,
//!   lobby keys, input actions, earned items). One place; `docs/steam/` is generated from it.
//! - [`awards`]: game events (ringer-core types) to unlocks, progress, stats and scores.
//! - [`boards`]: score encoding, upload details, ranking rules.
//! - [`cloud`]: Steam Cloud save envelopes and the keep-newest decision.
//! - [`presence`]: rich presence from what the player is doing.
//! - [`lobby`]: lobby metadata and list queries; P2P is bytes in, bytes out ([`Platform::send`]).
//! - [`moments`]: Steam Timeline markers for match start, captures, wins and race finishes.
//! - [`partner`]: the Steamworks partner-site files.

pub mod awards;
pub mod boards;
pub mod catalog;
pub mod cloud;
pub mod input;
pub mod lobby;
pub mod moments;
mod null;
pub mod partner;
pub mod presence;

pub use lobby::{LobbyMeta, LobbyMode, LobbyQuery, LobbySummary};
pub use moments::Marker;
pub use null::{NullHub, NullPlatform, PadFeed};

#[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
mod steam;
#[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
pub use steam::SteamPlatform;

/// Ringer 3D's own App ID (Steamworks, created 2026-12-18).
pub const APP_ID: u32 = 5915990;

/// Valve's Spacewar test app: lobbies, P2P, cloud and presence work there without owning Ringer 3D.
pub const DEV_APP_ID: u32 = 480;

/// The App ID the game starts with: [`APP_ID`], or `RINGER_STEAM_APP_ID` when set (480 runs the
/// game as Spacewar, for testing on an account that does not own Ringer 3D).
pub fn app_id() -> u32 {
    std::env::var("RINGER_STEAM_APP_ID").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(APP_ID)
}

/// P2P channels `poll` reads (0..CHANNELS). What each carries is ringer-net's business.
pub const CHANNELS: u32 = 4;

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
    /// The ints uploaded with the score (see `catalog::Board::details`).
    pub details: Vec<i32>,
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

/// One controller's actions for an action set this frame (Steam Input).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PadFrame {
    /// Two-axis and one-axis actions by name (`y` is 0 for triggers).
    pub analog: Vec<(&'static str, [f32; 2])>,
    /// Buttons held now, by name.
    pub buttons: Vec<(&'static str, bool)>,
}

impl PadFrame {
    pub fn analog(&self, name: &str) -> [f32; 2] {
        self.analog.iter().find(|(n, _)| *n == name).map(|(_, v)| *v).unwrap_or_default()
    }
    pub fn held(&self, name: &str) -> bool {
        self.buttons.iter().any(|(n, b)| *n == name && *b)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlatformEvent {
    BoardSubmitted { request: RequestId, result: Result<SubmitResult, String> },
    BoardEntries { request: RequestId, result: Result<Vec<BoardEntry>, String> },
    LobbyCreated { request: RequestId, result: Result<u64, String> },
    LobbyJoined { request: RequestId, result: Result<u64, String> },
    LobbyList { request: RequestId, result: Result<Vec<LobbySummary>, String> },
    LobbyMember { lobby: u64, user: u64, change: LobbyChange },
    LobbyDataChanged { lobby: u64 },
    /// The player accepted an invite or pressed "Join game" on a friend in a lobby.
    JoinLobbyRequested { lobby: u64, friend: u64 },
    /// "Join game" through rich presence `connect` (no lobby).
    JoinRequested { friend: u64, connect: String },
    /// P2P bytes from a lobby peer.
    Message { from: u64, channel: u32, data: Vec<u8> },
    Inventory { request: RequestId, result: Result<Vec<InventoryItem>, String> },
    OverlayActive(bool),
    /// Microtransaction approved or declined in the overlay. The TS build's coin packs only: the
    /// native Steam build sells nothing inside the game.
    #[cfg(feature = "legacy-inventory")]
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
    /// IsSteamRunningOnSteamDeck: for UI scale (`catalog::DECK_UI_SCALE`) and lighter defaults.
    fn on_steam_deck(&self) -> bool;

    // Achievements and stats (written locally; `store_stats` uploads and shows unlock toasts).
    // Names come from `catalog`; `awards` turns game events into these calls.
    fn unlock(&self, achievement: &str) -> bool;
    fn is_unlocked(&self, achievement: &str) -> Option<bool>;
    /// Steam's "3/10" progress toast for an achievement that unlocks at `max`.
    fn achievement_progress(&self, achievement: &str, current: u32, max: u32) -> bool;
    fn stat(&self, name: &str) -> Option<i32>;
    fn set_stat(&self, name: &str, value: i32) -> bool;
    fn stat_f32(&self, name: &str) -> Option<f32>;
    fn set_stat_f32(&self, name: &str, value: f32) -> bool;
    fn store_stats(&self) -> bool;

    // Leaderboards. `details`: up to 64 ints stored with the score (`catalog::Board::details`).
    fn submit_score(&self, board: &str, spec: BoardSpec, score: i32, keep_best: bool, details: &[i32]) -> RequestId;
    fn fetch_scores(&self, board: &str, scope: BoardScope, start: i32, end: i32) -> RequestId;

    // Cloud saves (`catalog::CLOUD_FILES`; envelopes and the merge rule in `cloud`).
    fn cloud_read(&self, file: &str) -> Option<Vec<u8>>;
    fn cloud_write(&self, file: &str, data: &[u8]) -> bool;

    // Rich presence: keys are Steam's (`steam_display` takes a `#token` from rich_presence.vdf).
    fn set_presence(&self, key: &str, value: Option<&str>) -> bool;
    fn clear_presence(&self);

    // Lobbies and invites
    fn lobby_create(&self, kind: LobbyKind, max_members: u32) -> RequestId;
    fn lobby_join(&self, lobby: u64) -> RequestId;
    /// Public lobbies of this game and protocol version (answer: `PlatformEvent::LobbyList`).
    fn lobby_list(&self, query: &LobbyQuery) -> RequestId;
    fn lobby_leave(&self, lobby: u64);
    fn lobby_set_data(&self, lobby: u64, key: &str, value: &str) -> bool;
    fn lobby_data(&self, lobby: u64, key: &str) -> Option<String>;
    /// Whether others may join (close it when the match starts).
    fn lobby_set_joinable(&self, lobby: u64, joinable: bool) -> bool;
    fn lobby_members(&self, lobby: u64) -> Vec<u64>;
    fn lobby_owner(&self, lobby: u64) -> u64;
    /// Open Steam's invite dialog for this lobby.
    fn lobby_invite_dialog(&self, lobby: u64);
    /// Invite one friend directly.
    fn lobby_invite(&self, lobby: u64, friend: u64) -> bool;

    // P2P messages (ISteamNetworkingMessages: relayed, session-less), channels 0..CHANNELS.
    // Received ones come as `PlatformEvent::Message`; only members of our lobbies get through.
    fn send(&self, to: u64, channel: u32, data: &[u8], reliable: bool) -> bool;

    // Steam Inventory (answers: `PlatformEvent::Inventory`). The native build holds earned
    // cosmetics only (`catalog::EARNED_ITEMS`).
    fn inventory_all(&self) -> RequestId;
    /// Claim an earned item (AddPromoItem; Steam checks the itemdef's promo rule). On Steam this
    /// only calls Steam with the `inventory-grants` feature; otherwise it answers an error.
    fn inventory_grant(&self, def: i32) -> RequestId;
    // The TS build's paid/random inventory (drops, bag exchanges, consuming, and the MicroTxn
    // event) exists only with the `legacy-inventory` feature, off by default.
    /// TS-era: a playtime drop from a `playtimegenerator` itemdef. Not used by the native build.
    #[cfg(feature = "legacy-inventory")]
    fn inventory_drop(&self, generator_def: i32) -> RequestId;
    /// TS-era: spend an item. Not used by the native build.
    #[cfg(feature = "legacy-inventory")]
    fn inventory_consume(&self, item_id: u64, quantity: u32) -> RequestId;
    /// TS-era: bag opening and trade-ups by exchange recipe. Not used by the native build.
    #[cfg(feature = "legacy-inventory")]
    fn inventory_exchange(&self, generate: &[i32], destroy: &[u64]) -> RequestId;

    // Overlay
    fn overlay(&self, dialog: Overlay);
    fn overlay_user(&self, user: u64);
    /// The store page of an app (the game itself, or a DLC).
    fn overlay_store(&self, app_id: u32);

    // Game recording (Steam Timeline)
    fn timeline_mode(&self, mode: RecordingMode);
    fn timeline_marker(&self, marker: &Marker);
    /// The state line shown along the recording ("Desk, 7 to 4").
    fn timeline_state(&self, description: &str);

    // Steam Input: actions of `set` on the first connected controller, or None (no controller,
    // no Steam Input). Action names are `catalog::ACTION_SETS`.
    fn input_frame(&self, set: &catalog::ActionSet) -> Option<PadFrame>;
    /// Steam's binding panel for the first controller.
    fn input_bindings(&self) -> bool;
    /// Steam Input extras (pad family, Valve glyphs, rumble, the Deck keyboard): `input::PadServices`.
    /// None where there is no Steam Input (the null platform, wasm32).
    fn pads(&self) -> Option<&dyn input::PadServices> {
        None
    }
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
    fn platform_is_object_safe_and_shareable() {
        fn assert_send_sync<T: Send + Sync + ?Sized>() {}
        assert_send_sync::<dyn Platform>();
        let _: Box<dyn Platform> = Box::new(NullPlatform::default());
    }

    #[test]
    fn connect_without_steam_falls_back_to_null() {
        #[cfg(not(feature = "steam"))]
        {
            let (p, e) = connect(DEV_APP_ID).err().unwrap();
            assert_eq!((p.kind(), e), (PlatformKind::Null, ConnectError::NotBuiltIn));
        }
    }
}
