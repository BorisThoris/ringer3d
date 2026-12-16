//! Input logs: what the client sends at the finish, and what the server replays
//! (port of `RaceSim.newLog/quantize/record/replay/validLog`).
//!
//! Inputs only change now and then, so a log stores (tick, steer, throttle, jump, respawn) on
//! change; a full run is a few hundred entries. Steer is quantized to 1/16 so the replay sees
//! exactly what the racer did. On the wire (serde) an entry is the same 5-element array the
//! Luau sends: `[tick, steer, throttle, jump, respawn]`.

use super::sim::{Input, State};
use super::track::clamp;
use crate::jsmath;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    from = "(u32, f64, f64, bool, bool)",
    into = "(u32, f64, f64, bool, bool)"
)]
pub struct LogEntry {
    /// The tick this input starts at (the state's `tick` before the step that uses it).
    pub tick: u32,
    pub steer: f64,
    pub throttle: f64,
    pub jump: bool,
    pub respawn: bool,
}

impl From<(u32, f64, f64, bool, bool)> for LogEntry {
    fn from((tick, steer, throttle, jump, respawn): (u32, f64, f64, bool, bool)) -> Self {
        LogEntry {
            tick,
            steer,
            throttle,
            jump,
            respawn,
        }
    }
}
impl From<LogEntry> for (u32, f64, f64, bool, bool) {
    fn from(e: LogEntry) -> Self {
        (e.tick, e.steer, e.throttle, e.jump, e.respawn)
    }
}

pub type InputLog = Vec<LogEntry>;

/// The most entries a log may have.
pub const MAX_LOG: usize = 20000;
/// Default tick limit for a replay (6 minutes).
pub const REPLAY_MAX_TICKS: u32 = 60 * 60 * 6;

pub fn quantize(input: &Input) -> Input {
    Input {
        steer: jsmath::floor(clamp(input.steer, -1.0, 1.0) * 16.0 + 0.5) / 16.0,
        throttle: if input.throttle > 0.0 {
            1.0
        } else if input.throttle < 0.0 {
            -1.0
        } else {
            0.0
        },
        jump: input.jump,
        respawn: input.respawn,
    }
}

/// Log this tick's input; returns the quantized input, which is what the racer must step with
/// (so a replay of the log is exact).
pub fn record(log: &mut InputLog, tick: u32, input: &Input) -> Input {
    let q = quantize(input);
    if let Some(last) = log.last() {
        if last.steer == q.steer && last.throttle == q.throttle && last.jump == q.jump && !q.respawn
        {
            return q;
        }
    }
    log.push(LogEntry {
        tick,
        steer: q.steer,
        throttle: q.throttle,
        jump: q.jump,
        respawn: q.respawn,
    });
    q
}

/// Replay a log from the start. Returns the final state (finished and finish_tick if it got
/// there).
pub fn replay(log: &[LogEntry], max_ticks: Option<u32>) -> State {
    let mut st = State::new();
    let limit = max_ticks.unwrap_or(REPLAY_MAX_TICKS);
    let mut i = 0usize;
    let mut cur = Input::default();
    while !st.finished && st.tick < limit {
        if let Some(entry) = log.get(i) {
            if entry.tick == st.tick {
                cur = Input {
                    steer: entry.steer,
                    throttle: entry.throttle,
                    jump: entry.jump,
                    respawn: entry.respawn,
                };
                i += 1;
            }
        }
        st.advance(&cur);
        cur.respawn = false;
    }
    st
}

/// Why a log was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogError {
    /// Too long.
    BadLog,
    /// Ticks going backwards.
    BadTick,
    /// Steer or throttle out of -1..1 (or not a finite number).
    BadInput,
}

impl LogError {
    pub fn message(self) -> &'static str {
        match self {
            LogError::BadLog => "bad log",
            LogError::BadTick => "bad tick",
            LogError::BadInput => "bad input",
        }
    }
}

/// Check a log is well formed: ticks rising, values in range. Type errors (a tick that isn't a
/// whole number, a flag that isn't a bool: Luau's "bad tick"/"bad flags") are refused earlier,
/// when the log is deserialized.
pub fn valid_log(log: &[LogEntry]) -> Result<(), LogError> {
    if log.len() > MAX_LOG {
        return Err(LogError::BadLog);
    }
    let mut last: i64 = -1;
    for e in log {
        if (e.tick as i64) < last {
            return Err(LogError::BadTick);
        }
        // Luau lets NaN through (math.abs(NaN) > 1 is false); JSON can't carry it anyway.
        if !e.steer.is_finite()
            || e.steer.abs() > 1.0
            || !e.throttle.is_finite()
            || e.throttle.abs() > 1.0
        {
            return Err(LogError::BadInput);
        }
        last = e.tick as i64;
    }
    Ok(())
}
