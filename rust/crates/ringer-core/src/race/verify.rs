//! Medals, rewards and the server's check of a finished run (the pure part of
//! `roblox/src/ServerScriptService/Server/Race.luau`'s `Race.finish`; networking, DataStore,
//! leaderboards and the world build are left out).

use super::log::{LogEntry, LogError, replay, valid_log};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Medal {
    pub name: &'static str,
    /// Finish at or under this many seconds.
    pub time: f64,
    /// Coins on top of [`FINISH_COINS`].
    pub coins: u32,
}

/// Medal times (seconds), set from the bots: the expert takes both shortcuts in about 37 s; the
/// clean main route is about 49.5 s. Best first.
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
        time: 54.0,
        coins: 40,
    },
];
/// Coins for finishing at all.
pub const FINISH_COINS: u32 = 20;
/// A run may claim at most this much more time than really passed (network slack).
pub const REAL_TIME_SLACK: f64 = 1.5;

/// The best medal for a time, and the coins it pays (finishing included).
pub fn medal_for(time: f64) -> (Option<&'static Medal>, u32) {
    for m in &MEDALS {
        if time <= m.time {
            return (Some(m), FINISH_COINS + m.coins);
        }
    }
    (None, FINISH_COINS)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunResult {
    /// Seconds.
    pub time: f64,
    pub finish_tick: u32,
    pub medal: Option<&'static Medal>,
    pub coins: u32,
    pub respawns: u32,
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
/// check, e.g. for offline ghosts).
pub fn verify(log: &[LogEntry], real_elapsed: Option<f64>) -> Result<RunResult, VerifyError> {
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
    let (medal, coins) = medal_for(time);
    Ok(RunResult {
        time,
        finish_tick: st.finish_tick,
        medal,
        coins,
        respawns: st.respawns,
    })
}
