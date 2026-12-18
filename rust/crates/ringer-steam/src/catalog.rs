//! Everything Ringer reports to Steam, in one place: achievement, stat and leaderboard names,
//! rich presence tokens, lobby keys, Steam Input actions, Timeline icons and the earned Inventory
//! items. The partner-site files under `docs/steam/` are generated from these tables
//! ([`crate::partner`]); a test fails when they drift apart.
//!
//! Achievement and stat API names are the TS game's (`src/services/catalog.ts`), so a player's
//! unlocks from the Electron build carry over to the native one on the same App ID.

use crate::{BoardDisplay, BoardSpec};

/// A Steam achievement. `progress` binds it to a stat for Steam's "3/5" bar: on the partner site
/// set the achievement's "Progress stat" to that stat with min 0 and max `max`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Achievement {
    pub api: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub hidden: bool,
    pub progress: Option<Progress>,
    /// Existing art the icon can be made from (path in the repo, `branch:path` for another
    /// branch), or None: the icon still needs drawing.
    pub art: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub stat: &'static str,
    pub max: u32,
}

const fn ach(api: &'static str, name: &'static str, desc: &'static str) -> Achievement {
    Achievement { api, name, desc, hidden: false, progress: None, art: None }
}
const fn with_progress(a: Achievement, stat: &'static str, max: u32) -> Achievement {
    Achievement { progress: Some(Progress { stat, max }), ..a }
}
const fn with_art(a: Achievement, art: &'static str) -> Achievement {
    Achievement { art: Some(art), ..a }
}

pub const FIRST_WIN: &str = "FIRST_WIN";
pub const CLEAN_SWEEP: &str = "CLEAN_SWEEP";
pub const ONLINE_WIN: &str = "ONLINE_WIN";
pub const STREAK_5: &str = "STREAK_5";
pub const TOWER_CLEARED: &str = "TOWER_CLEARED";
pub const FIRST_BAG: &str = "FIRST_BAG";
pub const LEGENDARY_PULL: &str = "LEGENDARY_PULL";
pub const MYTHIC_PULL: &str = "MYTHIC_PULL";
pub const SHINY_PULL: &str = "SHINY_PULL";
pub const PHENOMENON_PULL: &str = "PHENOMENON_PULL";
pub const MINT_PULL: &str = "MINT_PULL";
pub const TRADE_UP: &str = "TRADE_UP";
pub const BOOK_SET: &str = "BOOK_SET";
pub const COLLECTOR_25: &str = "COLLECTOR_25";
pub const DAILY_7: &str = "DAILY_7";
pub const FULL_SWEEP: &str = "FULL_SWEEP";
pub const QUEST_DONE: &str = "QUEST_DONE";
pub const RACE_FINISH: &str = "RACE_FINISH";
pub const RACE_GOLD: &str = "RACE_GOLD";
pub const RACE_STARS: &str = "RACE_STARS";
pub const LEVEL_20: &str = "LEVEL_20";
pub const BAGS_25: &str = "BAGS_25";

/// Every achievement, in the order the partner site lists them.
pub const ACHIEVEMENTS: [Achievement; 22] = [
    with_art(ach(FIRST_WIN, "First knuckle", "Win your first match"), "origin/play-store:roblox/store/art/badge-firstWin.png"),
    ach(CLEAN_SWEEP, "Clean sweep", "Win a match without your opponent capturing a marble"),
    ach(ONLINE_WIN, "Ringer abroad", "Win an online match"),
    with_progress(ach(STREAK_5, "On a roll", "Win five matches in a row"), STAT_BEST_STREAK, 5),
    with_art(ach(TOWER_CLEARED, "Black Taw", "Beat the Tower with any fighter"), "origin/play-store:roblox/store/art/badge-towerTop.png"),
    ach(FIRST_BAG, "Mint condition", "Open your first Marble Bag"),
    ach(LEGENDARY_PULL, "Legend in the bag", "Pull a Legendary marble"),
    ach(MYTHIC_PULL, "Myth made glass", "Pull a Mythic marble"),
    ach(SHINY_PULL, "Something shiny", "Own a Shiny marble"),
    ach(PHENOMENON_PULL, "Something stirs", "Own a marble with a phenomenon inside"),
    ach(MINT_PULL, "Factory fresh", "Own a Mint marble"),
    ach(TRADE_UP, "Five for one", "Trade up five marbles"),
    ach(BOOK_SET, "Page complete", "Complete a Marble Book set"),
    with_progress(ach(COLLECTOR_25, "Pocketful", "Own 25 collectible marbles"), STAT_MARBLES_OWNED, 25),
    with_progress(ach(DAILY_7, "Every day a ringer", "Claim the daily reward seven days in a row"), STAT_DAILY_STREAK, 7),
    with_art(ach(FULL_SWEEP, "Thirteen for thirteen", "Capture all 13 marbles in one match"), "origin/play-store:roblox/store/art/badge-sweep.png"),
    ach(QUEST_DONE, "Errand runner", "Finish a daily quest"),
    with_art(ach(RACE_FINISH, "Down the Mountain", "Finish a race down Marble Mountain"), "origin/play-store:roblox/store/art/badge-raceFinish.png"),
    with_art(ach(RACE_GOLD, "Mountain Gold", "Win gold on Marble Mountain"), "origin/play-store:roblox/store/art/badge-raceGold.png"),
    with_progress(
        with_art(ach(RACE_STARS, "Star Collector", "Pick up all 24 stars on Marble Mountain in one run"), "origin/play-store:roblox/store/art/badge-raceStars.png"),
        STAT_RACE_BEST_STARS,
        24,
    ),
    // The two earned marbles no TS achievement matched (Prism, Comet): their itemdefs' promo rules.
    with_progress(ach(LEVEL_20, "Marble Master", "Reach level 20"), STAT_PLAYER_LEVEL, 20),
    with_progress(ach(BAGS_25, "Bag habit", "Open 25 Marble Bags"), STAT_BAGS_OPENED, 25),
];

pub fn achievement(api: &str) -> Option<&'static Achievement> {
    ACHIEVEMENTS.iter().find(|a| a.api == api)
}

// ---- Stats ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatKind {
    Int,
    Float,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stat {
    pub api: &'static str,
    pub name: &'static str,
    pub kind: StatKind,
    /// Steam's "increment only" box: the value may never go down.
    pub increment_only: bool,
    pub desc: &'static str,
}

pub const STAT_GAMES_PLAYED: &str = "games_played";
pub const STAT_GAMES_WON: &str = "games_won";
pub const STAT_MARBLES_CAPTURED: &str = "marbles_captured";
pub const STAT_BAGS_OPENED: &str = "bags_opened";
pub const STAT_MARBLES_OWNED: &str = "marbles_owned";
pub const STAT_BEST_STREAK: &str = "best_streak";
pub const STAT_DAILY_STREAK: &str = "daily_streak";
pub const STAT_RACES_FINISHED: &str = "races_finished";
pub const STAT_RACE_BEST_STARS: &str = "race_best_stars";
pub const STAT_AURA: &str = "aura_points";
pub const STAT_RACE_BEST_TIME: &str = "race_best_time";
pub const STAT_PLAYER_LEVEL: &str = "player_level";

const fn int(api: &'static str, name: &'static str, increment_only: bool, desc: &'static str) -> Stat {
    Stat { api, name, kind: StatKind::Int, increment_only, desc }
}

/// The first five are the TS game's; the rest are new with the native build.
pub const STATS: [Stat; 12] = [
    int(STAT_GAMES_PLAYED, "Games played", true, "Matches finished"),
    int(STAT_GAMES_WON, "Games won", true, "Matches won"),
    int(STAT_MARBLES_CAPTURED, "Marbles captured", true, "Marbles knocked out of the ring, all matches"),
    int(STAT_BAGS_OPENED, "Marble Bags opened", true, "Bags opened (coins earned in play only); progress for BAGS_25"),
    int(STAT_MARBLES_OWNED, "Marbles owned", false, "Collectible marbles held now (melting lowers it); progress for COLLECTOR_25"),
    int(STAT_BEST_STREAK, "Best win streak", true, "Longest run of wins; progress for STREAK_5"),
    int(STAT_DAILY_STREAK, "Daily streak", false, "Daily rewards claimed in a row now; progress for DAILY_7"),
    int(STAT_RACES_FINISHED, "Races finished", true, "Marble Mountain finishes"),
    int(STAT_RACE_BEST_STARS, "Most stars in a run", true, "Most Marble Mountain stars in one run; progress for RACE_STARS"),
    int(STAT_AURA, "Aura points", false, "The aura status score (can fall)"),
    int(STAT_PLAYER_LEVEL, "Level", true, "ringer_core::progression::player_level from match stats; progress for LEVEL_20"),
    Stat { api: STAT_RACE_BEST_TIME, name: "Best Marble Mountain time", kind: StatKind::Float, increment_only: false, desc: "Seconds, best run (0 = none yet); the board keeps milliseconds" },
];

pub fn stat(api: &str) -> Option<&'static Stat> {
    STATS.iter().find(|s| s.api == api)
}

// ---- Leaderboards ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Board {
    pub api: &'static str,
    pub title: &'static str,
    pub spec: BoardSpec,
    /// Upload with KeepBest (Steam keeps the better of old and new) or ForceUpdate.
    pub keep_best: bool,
    /// What each detail int means, in order (uploaded with the score; at most 64).
    pub details: &'static [&'static str],
}

pub const BOARD_WINS: Board = Board { api: "ringer_wins", title: "Most wins", spec: BoardSpec::MOST, keep_best: true, details: &["games played", "games won", "best win streak"] };
pub const BOARD_CAPTURES: Board = Board { api: "ringer_captures", title: "Most marbles captured", spec: BoardSpec::MOST, keep_best: true, details: &["games played", "marbles captured"] };
pub const BOARD_COLLECTION: Board = Board { api: "ringer_collection", title: "Best collection", spec: BoardSpec::MOST, keep_best: false, details: &["marbles owned", "Legendary or better", "Shiny", "with a phenomenon"] };
pub const BOARD_AURA: Board = Board { api: "ringer_aura", title: "Most aura", spec: BoardSpec::MOST, keep_best: false, details: &["aura rank (0 NPC .. 4 Infinite Aura)"] };
/// Named after the course version: a changed course starts a fresh board (times aren't comparable).
pub const BOARD_RACE: Board = Board {
    api: "marble_mountain_v2",
    title: "Marble Mountain (fastest)",
    spec: BoardSpec { ascending: true, display: BoardDisplay::TimeMilliseconds },
    keep_best: true,
    details: &["finish tick (60 Hz)", "stars", "stars on the course", "respawns", "medal (0 none, 1 bronze, 2 silver, 3 gold)", "course version"],
};

/// Tower: highest floor reached with any fighter (ringer-game hooks/boards.rs submits it when it rises).
pub const BOARD_TOWER: Board = Board { api: "ringer_tower", title: "Tower (highest floor)", spec: BoardSpec::MOST, keep_best: true, details: &["best floor (1..8)", "fighters who cleared the Tower"] };

pub const BOARDS: [Board; 6] = [BOARD_WINS, BOARD_CAPTURES, BOARD_COLLECTION, BOARD_AURA, BOARD_RACE, BOARD_TOWER];

// ---- Steam Cloud ----

/// Cloud file names: the TS game's, so Electron-era cloud saves load in the native build.
pub const CLOUD_FILES: [(&str, &str); 4] = [
    (ringer_core::save::SETTINGS_KEY, "settings.json"),
    (ringer_core::save::PROGRESS_KEY, "progress.json"),
    (ringer_core::save::WALLET_KEY, "wallet.json"),
    // Coach tips seen, supporter thanks (ringer-game hooks; the same string as hooks::HOOKS_KEY).
    (HOOKS_KEY, "hooks.json"),
];
/// The hooks save key (ringer-game `hooks::HOOKS_KEY` uses this).
pub const HOOKS_KEY: &str = "ringer3d.hooks.v1";

// ---- Lobbies ----

/// Lobby data keys (the TS `steamMatchmaker.ts` set, plus `mode`).
pub mod lobby_keys {
    /// Always [`super::GAME`]: on App 480 (testing) Steam lists every developer's lobbies.
    pub const GAME: &str = "game";
    /// Protocol version (owned by ringer-net); lobbies of other versions are not listed.
    pub const VERSION: &str = "version";
    pub const MODE: &str = "mode";
    pub const ARENA: &str = "arena";
    pub const NAME: &str = "name";
    pub const HOST: &str = "host";
    pub const STARTED: &str = "started";
}
pub const GAME: &str = "ringer3d";

// ---- Steam Timeline ----

/// Built-in Timeline icons (Valve's `steam_*` list, partner.steamgames.com/doc/features/timeline).
pub mod timeline_icons {
    pub const MATCH_START: &str = "steam_flag";
    pub const CAPTURE: &str = "steam_attack";
    pub const WIN: &str = "steam_trophy";
    pub const LOSS: &str = "steam_x";
    pub const RACE_FINISH: &str = "steam_timer";
    pub const RACE_GOLD: &str = "steam_crown";
}
/// ISteamTimeline's k_unMaxTimelinePriority.
pub const TIMELINE_MAX_PRIORITY: u32 = 1000;

// ---- Rich presence ----

/// `steam_display` tokens and their English text. `%key%` is replaced by that presence key's
/// value; `{#Arena_%arena%}` by the arena token below. Uploaded as `docs/steam/rich_presence.vdf`.
pub const PRESENCE_TOKENS: [(&str, &str); 9] = [
    // `level` and `title` are the player's (ringer-game hooks/presence.rs sets them).
    ("#Menu", "Level %level% - %title%"),
    ("#Collection", "Level %level% - Opening Marble Bags"),
    ("#Tower", "Level %level% - Tower floor %floor% of 8"),
    ("#Match", "Playing on {#Arena_%arena%}: %score%"),
    ("#Online", "Playing online on {#Arena_%arena%}: %score%"),
    ("#Browsing", "Looking for a game"),
    ("#Lobby", "In a lobby"),
    ("#Race", "Racing down Marble Mountain"),
    // The TS game's only token: free text in `status`.
    ("#Status", "%status%"),
];

/// `#Arena_<id>` token per field, from `ringer_core::arenas`.
pub fn arena_tokens() -> Vec<(String, &'static str)> {
    ringer_core::arenas::ARENAS.iter().map(|a| (format!("#Arena_{}", a.id.id()), a.name)).collect()
}

// ---- Steam Input ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    /// Two-axis ("StickPadGyro"); the string is the IGA `input_mode`.
    Stick(&'static str),
    /// One-axis ("AnalogTrigger").
    Trigger,
    /// Digital ("Button").
    Button,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    pub name: &'static str,
    pub title: &'static str,
    pub kind: ActionKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionSet {
    pub name: &'static str,
    pub title: &'static str,
    pub actions: &'static [Action],
}

const fn stick(name: &'static str, title: &'static str, mode: &'static str) -> Action {
    Action { name, title, kind: ActionKind::Stick(mode) }
}
const fn trigger(name: &'static str, title: &'static str) -> Action {
    Action { name, title, kind: ActionKind::Trigger }
}
const fn button(name: &'static str, title: &'static str) -> Action {
    Action { name, title, kind: ActionKind::Button }
}

/// Shooting in the ring: aim the shooter, pull power, flick.
pub const SET_RING: ActionSet = ActionSet {
    name: "ring",
    title: "Ring",
    actions: &[
        stick("aim", "Aim", "joystick_move"),
        stick("camera", "Look around", "absolute_mouse"),
        trigger("power", "Power"),
        // Held: the aim stick turns slowly (the game's fine aim).
        trigger("fine_aim", "Fine aim"),
        button("shoot", "Shoot"),
        button("cancel_shot", "Cancel the shot"),
        button("spin_left", "Spin left"),
        button("spin_right", "Spin right"),
        // First shot of a turn: slide the shooter along the lag line.
        button("place_left", "Move along the line (left)"),
        button("place_right", "Move along the line (right)"),
        button("pause", "Pause"),
    ],
};

/// Marble Mountain.
pub const SET_RACE: ActionSet = ActionSet {
    name: "race",
    title: "Marble Mountain",
    actions: &[stick("steer", "Steer", "joystick_move"), trigger("throttle", "Push"), trigger("brake", "Brake"), button("jump", "Jump"), button("respawn", "Back to the track"), button("pause", "Pause")],
};

/// Menus and screens.
pub const SET_MENU: ActionSet = ActionSet {
    name: "menu",
    title: "Menus",
    actions: &[
        stick("menu_cursor", "Cursor", "absolute_mouse"),
        button("menu_up", "Up"),
        button("menu_down", "Down"),
        button("menu_left", "Left"),
        button("menu_right", "Right"),
        button("menu_select", "Select"),
        button("menu_back", "Back"),
        button("menu_prev_tab", "Previous tab"),
        button("menu_next_tab", "Next tab"),
    ],
};

pub const ACTION_SETS: [ActionSet; 3] = [SET_RING, SET_RACE, SET_MENU];

// ---- Steam Inventory: earned cosmetics only ----

/// An earned named marble as a Steam item. Never sold, never random, not tradable or marketable,
/// so it carries no money value. `promo` is the itemdef's promo rule, always `ach:<API>`: the game
/// asks (AddPromoItem) and Steam grants only if that achievement is unlocked on the account, so a
/// client claim is never trusted on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EarnedItem {
    pub def: i32,
    /// The marble's id in `ringer_core::premium::earned_marbles()`.
    pub marble: &'static str,
    pub promo: &'static str,
}

/// 2001.. so they can never collide with the TS build's 800/801/900/1001-1005 itemdefs.
pub const EARNED_ITEMS: [EarnedItem; 4] = [
    // "Win a match 13 to 0" = capture all 13, the FULL_SWEEP achievement.
    EarnedItem { def: 2001, marble: "gold", promo: "ach:FULL_SWEEP" },
    // "Reach level 20" = LEVEL_20.
    EarnedItem { def: 2002, marble: "prism", promo: "ach:LEVEL_20" },
    // "Own a marble with a phenomenon inside" = PHENOMENON_PULL.
    EarnedItem { def: 2003, marble: "aurora", promo: "ach:PHENOMENON_PULL" },
    // "Open 25 Marble Bags" = BAGS_25.
    EarnedItem { def: 2004, marble: "comet", promo: "ach:BAGS_25" },
];

pub fn earned_item(marble: &str) -> Option<&'static EarnedItem> {
    EARNED_ITEMS.iter().find(|e| e.marble == marble)
}

// ---- Steam Deck ----

/// Suggested UI scale on a Steam Deck (7" 1280x800): text and touch targets read at arm's length.
pub const DECK_UI_SCALE: f32 = 1.25;
