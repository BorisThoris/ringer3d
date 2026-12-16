//! Bot drivers: they drive the course for the tests and set the medal times
//! (port of `RaceSim.bot` / `RaceSim.runBot`).

use super::log::{InputLog, record};
use super::sim::{DT, Input, State};
use super::track::{Course, PathId, clamp, fmax, fmin};
use crate::jsmath;

/// A bot's input for this state: steer toward a target line across the track (`line` -1..1 of
/// the half-width; positive keeps right, which takes the shortcuts when `shortcuts`), push on the
/// straights, jump at the lips of gaps.
pub fn bot(st: &State, line: f64, shortcuts: bool) -> Input {
    let course = Course::get();
    if st.air {
        // Steer toward the track below: its nearest point's centre, seen across the heading.
        let p = course.path(st.path);
        let (s, _, _, _) = p.nearest(st.px, st.py, st.pz, st.s - 40.0, st.s + 600.0);
        let f = p.frame(s);
        let (hx, hz) = (st.vx, st.vz);
        let hm = fmax(1.0, jsmath::sqrt(hx * hx + hz * hz));
        let side = (f.x - st.px) * (-hz / hm) + (f.z - st.pz) * (hx / hm);
        return Input {
            steer: clamp(side * 0.2, -1.0, 1.0),
            throttle: 0.0,
            jump: false,
            respawn: false,
        };
    }
    let p = course.path(st.path);
    let f = p.frame(st.s);
    let mut target = if f.w < 20.0 {
        0.0
    } else {
        line * (f.w / 2.0 - 4.0)
    };
    // Approaching a fork: line up on the side for the route wanted.
    if st.path == PathId::Main {
        for id in PathId::ORDER {
            if let Some(fork) = course.path(id).fork {
                if st.s < fork.s && st.s > fork.s - 160.0 {
                    target = if shortcuts { 6.0 } else { -6.0 };
                }
            }
        }
    }
    let steer = clamp((target - st.u) * 0.35 - st.vu * 0.25, -1.0, 1.0);
    // Look ahead for a gap: jump right at its lip.
    let mut jump = false;
    for d in [4.0, 8.0, 12.0, 16.0] {
        let a = p.frame(fmin(p.length, st.s + d + st.vs * DT));
        if !a.floor {
            jump = d <= 8.0 && st.vs < 60.0;
            break;
        }
    }
    Input {
        steer,
        throttle: 1.0,
        jump,
        respawn: false,
    }
}

/// Default tick limit for a bot run (4 minutes).
pub const BOT_MAX_TICKS: u32 = 60 * 60 * 4;

/// Run a bot to the finish (or `max_ticks`). Returns the state and the input log; the bot steps
/// with the quantized input it logged, so a replay of the log is exact.
pub fn run_bot(line: f64, shortcuts: bool, max_ticks: Option<u32>) -> (State, InputLog) {
    let mut st = State::new();
    let mut log = InputLog::new();
    let limit = max_ticks.unwrap_or(BOT_MAX_TICKS);
    while !st.finished && st.tick < limit {
        let input = record(&mut log, st.tick, &bot(&st, line, shortcuts));
        st.advance(&input);
    }
    (st, log)
}
