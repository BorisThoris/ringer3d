//! Read-only check of the live Steam binding: init on `ringer_steam::app_id()` (App 5915990, or
//! `RINGER_STEAM_APP_ID`), print who is logged in, read a
//! stat and an achievement, list the leaderboard round-trip, exit. Changes nothing on the account.
//!
//!     cargo run -p ringer-steam --features steam --example probe
//!
//! Needs the Steam client running and steam_api64.dll / libsteam_api.so beside the exe.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use ringer_steam::{BoardScope, Platform, PlatformEvent, SteamPlatform};

/// `probe [out.txt]`: also writes the report to a file (for runs with no console, e.g. an isolated
/// window station).
fn main() {
    let out = std::env::args().nth(1);
    let mut report = String::new();
    let code = run(&mut report);
    print!("{report}");
    if let Some(path) = out {
        let _ = std::fs::write(path, &report);
    }
    std::process::exit(code);
}

macro_rules! say {
    ($r:expr, $($t:tt)*) => {{ let _ = writeln!($r, $($t)*); }};
}

fn run(r: &mut String) -> i32 {
    let steam = match SteamPlatform::init(ringer_steam::app_id()) {
        Ok(s) => s,
        Err(e) => {
            say!(r, "init failed: {e:?}");
            return 2;
        }
    };
    let me = steam.user().expect("user");
    say!(r, "user: {} ({}) language={} deck={}", me.name, me.id, me.language, me.on_steam_deck);
    say!(r, "friends: {}", steam.friends().len());
    // Spacewar's own stat and achievement names.
    say!(r, "stat NumGames = {:?}", steam.stat("NumGames"));
    say!(r, "achievement ACH_WIN_ONE_GAME unlocked = {:?}", steam.is_unlocked("ACH_WIN_ONE_GAME"));
    say!(r, "cloud probe.json exists = {}", steam.cloud_read("probe.json").is_some());

    // Read (never write) a Spacewar board; this exercises the call-result path through poll().
    let req = steam.fetch_scores("Feet Traveled", BoardScope::Global, 1, 3);
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut answered = false;
    'wait: while Instant::now() < deadline {
        for e in steam.poll() {
            if let PlatformEvent::BoardEntries { request, result } = e {
                if request == req {
                    say!(r, "board 'Feet Traveled' top 3: {result:?}");
                    answered = true;
                    break 'wait;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    if !answered {
        say!(r, "board: no answer in 15 s");
    }
    say!(r, "ok");
    0
}
