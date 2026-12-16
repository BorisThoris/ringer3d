//! Bot drivers: they drive the course for the tests and set the medal times (port of
//! `RaceSim.bot` / `RaceSim.runBot`), and the playthrough profiles of
//! `roblox/scripts/race-report.luau` (drivers of different skill, keyboard players included).

use super::log::{InputLog, quantize, record};
use super::sim::{DT, Input, State};
use super::track::{Course, PathId, clamp, fmax, fmin};
use crate::jsmath;
use crate::rng::Rng;
use std::collections::VecDeque;

/// A bot's input for this state: steer toward a target line across the track (`line` -1..1 of
/// the half-width; positive keeps right, which takes the shortcuts when `shortcuts`), push on the
/// straights, jump at the lips of gaps. A star hunter (`stars`) lines up on the next star.
pub fn bot(st: &State, line: f64, shortcuts: bool, stars: bool) -> Input {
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
    // A star hunter lines up on the next star on this path within reach.
    if stars {
        for (i, star) in course.stars.iter().enumerate() {
            if !st.stars[i] && star.path == st.path && star.s > st.s && star.s < st.s + 120.0 {
                let (_, u, _, _) = p.nearest(star.x, star.y, star.z, star.s - 8.0, star.s + 8.0);
                target = u;
                break;
            }
        }
    }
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
pub fn run_bot(
    line: f64,
    shortcuts: bool,
    max_ticks: Option<u32>,
    stars: bool,
) -> (State, InputLog) {
    let mut st = State::new();
    let mut log = InputLog::new();
    let limit = max_ticks.unwrap_or(BOT_MAX_TICKS);
    while !st.finished && st.tick < limit {
        let input = record(&mut log, st.tick, &bot(&st, line, shortcuts, stars));
        st.advance(&input);
    }
    (st, log)
}

// ---- Playthrough profiles (race-report.luau) ---------------------------------------------------

/// A kind of driver: `noise` is steering wobble, `push` the chance to hold forward, `brake` the
/// chance to brake; keyboard players steer all or nothing and react `delay` ticks late.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    pub name: &'static str,
    pub noise: f64,
    pub push: f64,
    pub brake: f64,
    pub line: f64,
    pub shortcuts: bool,
    pub stars: bool,
    pub keys: bool,
    pub delay: usize,
}

const fn prof(
    name: &'static str,
    noise: f64,
    push: f64,
    brake: f64,
    line: f64,
    shortcuts: bool,
) -> Profile {
    Profile {
        name,
        noise,
        push,
        brake,
        line,
        shortcuts,
        stars: false,
        keys: false,
        delay: 0,
    }
}

/// The report's profiles, in its order.
pub const PROFILES: [Profile; 9] = [
    prof("expert", 0.0, 1.0, 0.0, 0.4, true),
    prof("good", 0.15, 0.95, 0.0, 0.0, false),
    prof("average", 0.35, 0.8, 0.04, 0.0, false),
    prof("kid", 0.6, 0.5, 0.15, 0.0, false),
    prof("risk-taker", 0.3, 0.9, 0.02, 0.4, true),
    Profile {
        stars: true,
        ..prof("star-hunter", 0.05, 1.0, 0.0, 0.0, false)
    },
    Profile {
        keys: true,
        delay: 8,
        ..prof("keyboard", 0.1, 0.95, 0.02, 0.0, false)
    },
    Profile {
        keys: true,
        delay: 15,
        ..prof("keyboard-kid", 0.3, 0.6, 0.1, 0.0, false)
    },
    Profile {
        keys: true,
        delay: 6,
        ..prof("keyboard-pro", 0.05, 1.0, 0.0, 0.4, true)
    },
];

/// One driver of a profile, with its own random stream and reaction queue.
pub struct Driver {
    pub profile: Profile,
    rng: Rng,
    pending: VecDeque<(f64, bool)>,
}

impl Driver {
    /// The report seeds run `seed` (1..=8) with `Random.new(seed * 101 + #name)`; Roblox's
    /// `Random` can't be reproduced here, so this uses mulberry32 with that seed.
    pub fn new(profile: Profile, seed: u32) -> Driver {
        Driver {
            profile,
            rng: Rng::new(seed * 101 + profile.name.len() as u32),
            pending: VecDeque::new(),
        }
    }

    /// This tick's (quantized) input, drawing from the stream in the report's order.
    pub fn input(&mut self, st: &State) -> Input {
        let pr = &self.profile;
        let b = bot(st, pr.line, pr.shortcuts, pr.stars);
        let mut steer = clamp(b.steer + self.rng.range(-pr.noise, pr.noise), -1.0, 1.0);
        if pr.keys {
            steer = if steer > 0.3 {
                1.0
            } else if steer < -0.3 {
                -1.0
            } else {
                0.0
            };
        }
        let mut jump = b.jump;
        if pr.delay > 0 {
            self.pending.push_back((steer, b.jump));
            let due = if self.pending.len() > pr.delay {
                self.pending.pop_front().unwrap()
            } else {
                (0.0, false)
            };
            steer = due.0;
            jump = due.1;
        }
        let throttle = if self.rng.next() < pr.brake {
            -1.0
        } else if self.rng.next() < pr.push {
            1.0
        } else {
            0.0
        };
        quantize(&Input {
            steer,
            throttle,
            jump,
            respawn: false,
        })
    }
}
