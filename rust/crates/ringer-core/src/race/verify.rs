//! Medals, rewards, boards and the server's check of a finished run: the pure parts of
//! play-store's `roblox/src/ServerScriptService/Server/Race.luau` (`Race.finish` and its helpers).
//! DataStores, ghost storage, announcements, badges, aura and the world build are left out; the
//! caller supplies what they would read (real elapsed time, today's finish count, the clock).

use super::log::{LogEntry, LogError, replay, valid_log};
use super::track::Course;
use crate::jsmath;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Medal {
    pub name: &'static str,
    /// Finish at or under this many seconds.
    pub time: f64,
    /// Coins on top of [`FINISH_COINS`].
    pub coins: u32,
}

/// Medal times (seconds), set from the playthrough report: the expert takes both shortcuts in
/// about 36 s; a clean main route is about 50 s, an average one 54. Best first.
pub const MEDALS: [Medal; 3] = [
    Medal {
        name: "Gold",
        time: 39.5,
        coins: 120,
    },
    Medal {
        name: "Silver",
        time: 45.0,
        coins: 70,
    },
    Medal {
        name: "Bronze",
        time: 55.0,
        coins: 40,
    },
];
/// Coins for finishing at all.
pub const FINISH_COINS: u32 = 20;
/// The first this many finishes each day pay in full...
pub const FULL_PAY_RUNS: u32 = 5;
/// ...later ones this share.
pub const LATER_SHARE: f64 = 0.25;
/// A coin a star...
pub const STAR_COINS: u32 = 1;
/// ...and this for the whole set in one run.
pub const ALL_STARS_BONUS: u32 = 25;
/// A run may claim at most this much more time than really passed (network slack).
pub const REAL_TIME_SLACK: f64 = 1.5;
/// Input changes; a longer log is not kept as a ghost.
pub const GHOST_MAX: usize = 6000;
/// Weekly prizes for last week's top ten, first place first.
pub const WEEK_PRIZES: [u32; 10] = [1000, 600, 400, 250, 250, 150, 150, 150, 150, 150];

/// The best medal for a time.
pub fn medal_for(time: f64) -> Option<&'static Medal> {
    MEDALS.iter().find(|m| time <= m.time)
}

/// The share of a finish's coins paid for the `n`th finish of the day (1 = the first).
pub fn pay_share(n: u32) -> f64 {
    if n <= FULL_PAY_RUNS { 1.0 } else { LATER_SHARE }
}

/// A finish's coins: finishing, stars (plus the full-set bonus), the medal, then today's share
/// (rounded, at least 1).
pub fn coins_for(time: f64, stars: u32, star_total: u32, nth_today: u32) -> u32 {
    let mut coins = FINISH_COINS + stars * STAR_COINS;
    if stars == star_total {
        coins += ALL_STARS_BONUS;
    }
    if let Some(m) = medal_for(time) {
        coins += m.coins;
    }
    let paid = jsmath::floor(coins as f64 * pay_share(nth_today) + 0.5);
    (paid as u32).max(1)
}

/// A weekly board place's prize (`None` or past tenth: nothing).
pub fn week_prize(rank: Option<usize>) -> u32 {
    rank.and_then(|r| r.checked_sub(1))
        .and_then(|i| WEEK_PRIZES.get(i).copied())
        .unwrap_or(0)
}

/// Where `user_id` finished in a board's top entries (keyed by the user id as text), 1-based.
pub fn rank_in(keys: &[&str], user_id: u64) -> Option<usize> {
    keys.iter()
        .position(|k| k.parse::<f64>().ok() == Some(user_id as f64))
        .map(|i| i + 1)
}

/// The week number for a Unix time in seconds: weeks roll over on Monday (the epoch was a
/// Thursday).
pub fn week(unix_secs: f64) -> i64 {
    jsmath::floor((unix_secs - 4.0 * 86400.0) / (7.0 * 86400.0)) as i64
}

/// A board entry, fastest first.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardEntry {
    pub user_id: u64,
    pub name: String,
    pub time: f64,
}

/// Your rival on the board: the slowest time still faster than your best (the bottom of the
/// board before you have a best), never you and never the leader (the record ghost already is).
pub fn rival_for(top: &[BoardEntry], user_id: u64, best: Option<f64>) -> Option<&BoardEntry> {
    let mut pick = None;
    for (i, e) in top.iter().enumerate() {
        if i > 0 && e.user_id != user_id && best.is_none_or(|b| e.time < b) {
            pick = Some(e);
        }
    }
    pick
}

/// Whether a verified run's log is short enough to keep as a ghost.
pub fn keeps_as_ghost(log: &[LogEntry]) -> bool {
    log.len() <= GHOST_MAX
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunResult {
    /// Seconds.
    pub time: f64,
    pub finish_tick: u32,
    pub medal: Option<&'static Medal>,
    /// Coins paid, today's share applied.
    pub coins: u32,
    /// Whether today's share cut them.
    pub reduced: bool,
    pub respawns: u32,
    pub stars: u32,
    pub star_total: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerifyError {
    Log(LogError),
    /// The replay didn't reach the finish.
    DidNotFinish,
    /// It claims less time than really passed since the start.
    FasterThanRealTime,
}

impl VerifyError {
    pub fn message(self) -> &'static str {
        match self {
            VerifyError::Log(e) => e.message(),
            VerifyError::DidNotFinish => "That run didn't reach the finish.",
            VerifyError::FasterThanRealTime => "That run was faster than real time.",
        }
    }
}

/// Verify a racer's log: replay it on the sim and price the verified time. `real_elapsed` is
/// the seconds that really passed since the run started (the server's clock; `None` skips the
/// check, e.g. for offline ghosts); `nth_today` is this finish's number today (1 = the first).
pub fn verify(
    log: &[LogEntry],
    real_elapsed: Option<f64>,
    nth_today: u32,
) -> Result<RunResult, VerifyError> {
    valid_log(log).map_err(VerifyError::Log)?;
    let st = replay(log, None);
    if !st.finished {
        return Err(VerifyError::DidNotFinish);
    }
    let time = st.finish_time();
    // It can't have taken less real time than it says (minus a little slack).
    if let Some(real) = real_elapsed {
        if real + REAL_TIME_SLACK < time {
            return Err(VerifyError::FasterThanRealTime);
        }
    }
    let star_total = Course::get().stars.len() as u32;
    let share = pay_share(nth_today);
    Ok(RunResult {
        time,
        finish_tick: st.finish_tick,
        medal: medal_for(time),
        coins: coins_for(time, st.star_count, star_total, nth_today),
        reduced: share < 1.0,
        respawns: st.respawns,
        stars: st.star_count,
        star_total,
    })
}
