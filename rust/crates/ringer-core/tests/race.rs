//! The downhill race (Marble Mountain, course version 2): the course, the deterministic marble
//! physics, bots down every route, exact input replays, stars, ghosts and splits, log checks, the
//! server's verification, boards and pay, and the playthrough gate. Ported from play-store's
//! roblox/tests/race.luau and roblox/scripts/race-report.mjs (their world-build, terrain, lobby
//! board, DataStore and client checks are Roblox-only).

use ringer_core::race::{
    self, BoardEntry, Course, Driver, Event, Input, LogEntry, LogError, MEDALS, PROFILES, PathId,
    Player, SegmentKind, Splits, State, VerifyError, coins_for, medal_for, pay_share, rank_in,
    record, replay, rival_for, run_bot, split, valid_log, verify, week, week_prize,
};
use ringer_core::rng::Rng;
use std::collections::BTreeSet;

macro_rules! say {
    ($($t:tt)*) => {{
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_test::console_log!($($t)*);
        #[cfg(not(target_arch = "wasm32"))]
        println!($($t)*);
    }};
}

/// FNV-1a over the bits of every frame of every path, the checkpoints and the stars: pins the
/// geometry across targets.
fn course_hash() -> u64 {
    let c = Course::get();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |v: u64| {
        for b in v.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    };
    for p in &c.paths {
        for f in &p.frames {
            for v in [
                f.x, f.y, f.z, f.tx, f.ty, f.tz, f.rx, f.ry, f.rz, f.ux, f.uy, f.uz, f.w, f.boost,
            ] {
                eat(v.to_bits());
            }
            eat(f.walls as u64 | (f.floor as u64) << 1 | (f.roof as u64) << 2);
        }
    }
    for s in &c.checkpoints {
        eat(s.to_bits());
    }
    for s in &c.stars {
        for v in [s.s, s.x, s.y, s.z] {
            eat(v.to_bits());
        }
    }
    h
}

const COURSE_HASH: u64 = 0x9d9e_fe44_f149_0a21;

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn the_course() {
    let c = Course::get();
    let main = c.path(PathId::Main);
    say!(
        "course v{}: main {} studs ({} frames), finish {}, checkpoints {:?}, {} stars",
        race::track::VERSION,
        main.length,
        main.frames.len(),
        c.finish,
        c.checkpoints,
        c.stars.len()
    );
    for id in [PathId::Bridge, PathId::Falls] {
        let p = c.path(id);
        say!(
            "{} {} studs, fork {:?}, merge {:?}",
            id.name(),
            p.length,
            p.fork,
            p.merge
        );
    }
    say!("course hash {:#018x}", course_hash());
    assert!(
        main.length > 4000.0 && c.finish < main.length,
        "the main path runs summit to finish"
    );
    for id in [PathId::Bridge, PathId::Falls] {
        let p = c.path(id);
        let (f, m) = (p.fork.expect("fork"), p.merge.expect("merge"));
        assert_eq!((f.path, m.path), (PathId::Main, PathId::Main));
        assert!(m.s > f.s, "{} leaves and rejoins the main path", id.name());
    }
    assert!(main.fork.is_none() && main.merge.is_none());
    assert!(
        c.checkpoints.len() >= 8,
        "checkpoints all the way down: {}",
        c.checkpoints.len()
    );
    let sections: BTreeSet<&str> = main.frames.iter().map(|f| f.section).collect();
    assert!(
        sections.len() >= 9,
        "the main path has its named sections: {sections:?}"
    );
    assert!(sections.contains("River Leap"));
    // Luau's frames[200].
    let f = main.frames[199];
    assert!((f.tx * f.tx + f.ty * f.ty + f.tz * f.tz - 1.0).abs() < 1e-6);
    assert!((f.ux * f.ux + f.uy * f.uy + f.uz * f.uz - 1.0).abs() < 1e-6 && f.uy > 0.0);
    for p in &c.paths {
        assert_eq!(p.length, (p.frames.len() - 1) as f64 * race::track::STEP);
        for f in &p.frames {
            assert!((f.rx * f.rx + f.ry * f.ry + f.rz * f.rz - 1.0).abs() < 1e-9);
            assert!(f.uy > 0.0 && f.bank().abs() <= 0.45 + 1e-9);
        }
    }
    // A renderer can tell every kind of segment apart.
    let kinds: BTreeSet<String> = c
        .paths
        .iter()
        .flat_map(|p| p.frames.iter().map(|f| format!("{:?}", f.kind())))
        .collect();
    for k in [
        SegmentKind::Track,
        SegmentKind::Open,
        SegmentKind::Gap,
        SegmentKind::Tunnel,
        SegmentKind::Boost,
    ] {
        assert!(kinds.contains(&format!("{k:?}")), "no {k:?} frames");
    }
    // Three jumps: the Canyon Leap and the River Leap on main, the plunge pool on the falls.
    let gaps = |p: PathId| {
        let fs = &c.path(p).frames;
        (1..fs.len())
            .filter(|&i| !fs[i].floor && fs[i - 1].floor)
            .count()
    };
    assert_eq!(
        (
            gaps(PathId::Main),
            gaps(PathId::Falls),
            gaps(PathId::Bridge)
        ),
        (2, 1, 0)
    );
    assert!(c.path(PathId::Bridge).frames.iter().all(|f| !f.walls));
    // No checkpoint within 300 studs before a gap.
    for (i, f) in main.frames.iter().enumerate() {
        if !f.floor && main.frames[i - 1].floor {
            let g = i as f64 * race::track::STEP;
            assert!(
                c.checkpoints.iter().all(|&s| !(s < g && s > g - 300.0)),
                "checkpoint too close to the gap at {g}"
            );
        }
    }
    // Walls open where a branch leaves or rejoins (for the renderer), and nowhere else.
    let mut open = Vec::new();
    for p in &c.paths {
        for (i, f) in p.frames.iter().enumerate() {
            if f.walls && (c.wall_open(p.id, f, f.w / 2.0) || c.wall_open(p.id, f, -f.w / 2.0)) {
                open.push((p.id, i as f64 * race::track::STEP));
            }
        }
    }
    say!("walls open at {} frames: {:?}", open.len(), open);
    assert!(!open.is_empty());
    for (id, s) in &open {
        let near_end = [PathId::Bridge, PathId::Falls].iter().any(|&b| {
            let p = c.path(b);
            match id {
                PathId::Main => [p.fork.unwrap().s, p.merge.unwrap().s]
                    .iter()
                    .any(|e| (s - e).abs() < 200.0),
                _ => *id == b && (*s < 200.0 || *s > p.length - 200.0),
            }
        });
        assert!(
            near_end,
            "wall open away from a fork or merge: {id:?} at {s}"
        );
    }
    // Geometry is pinned to the bit (native and wasm32 must agree).
    assert_eq!(course_hash(), COURSE_HASH);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn bots_down_every_route_and_exact_replays() {
    let mut times = Vec::new();
    for (line, shortcuts, name) in [
        (0.0, false, "centre"),
        (-0.3, false, "left line"),
        (0.4, true, "shortcuts"),
    ] {
        let (st, log) = run_bot(line, shortcuts, None, false);
        say!(
            "{name}: finished {} tick {} = {:.4}s, {} respawns, {} stars, {} log entries, s bits {:#018x}",
            st.finished,
            st.finish_tick,
            st.finish_time(),
            st.respawns,
            st.star_count,
            log.len(),
            st.s.to_bits()
        );
        assert!(
            st.finished && st.respawns == 0,
            "{name} bot finishes cleanly"
        );
        let r = replay(&log, None);
        assert!(
            r.finished && r.finish_tick == st.finish_tick && r.s.to_bits() == st.s.to_bits(),
            "{name} replay"
        );
        times.push((name, st.finish_tick, st.s.to_bits()));
    }
    let t = |n: &str| times.iter().find(|x| x.0 == n).unwrap().1 as f64 / 60.0;
    assert!(
        t("centre") - t("shortcuts") > 5.0,
        "the shortcuts are worth learning"
    );
    // play-store's Race.luau: "the expert takes both shortcuts in about 36 s; a clean main route
    // is about 50 s".
    assert!((35.5..36.5).contains(&t("shortcuts")) && (48.5..50.5).contains(&t("centre")));
    // Medals are ordered, and the bots earn the ones they set (play-store's "medals are ordered").
    assert!(MEDALS[0].time < MEDALS[1].time && MEDALS[1].time < MEDALS[2].time);
    assert!(t("shortcuts") < MEDALS[0].time && t("centre") < MEDALS[2].time);
    // Pinned to the bit: native and wasm32 give the same runs.
    for (name, tick, bits) in &times {
        let want = PINNED.iter().find(|p| p.0 == *name).unwrap();
        assert_eq!((*tick, *bits), (want.1, want.2), "{name} pinned");
    }
}

const PINNED: &[(&str, u32, u64)] = &[
    ("centre", 2949, 0x40b2_a927_126f_d7aa),
    ("left line", 2945, 0x40b2_a80c_4fed_33b2),
    ("shortcuts", 2162, 0x40b2_a8c4_3779_8a01),
];

/// A sloppy driver (wobbling steer, letting go, braking now and then) still gets down the
/// mountain. Roblox's `Random.new(7)` can't be reproduced, so this uses mulberry32 with the same
/// draws in the same order, over several seeds.
fn sloppy(seed: u32) -> (State, Vec<LogEntry>) {
    let mut rng = Rng::new(seed);
    let mut st = State::new();
    let mut log = Vec::new();
    while !st.finished && st.tick < 60 * 240 {
        let b = race::bot(&st, 0.0, false, false);
        let steer = (b.steer + rng.range(-0.6, 0.6)).clamp(-1.0, 1.0);
        let throttle = if rng.next() < 0.15 {
            -1.0
        } else if rng.next() < 0.5 {
            0.0
        } else {
            1.0
        };
        let jump = b.jump || rng.next() < 0.01;
        let q = record(
            &mut log,
            st.tick,
            &Input {
                steer,
                throttle,
                jump,
                respawn: false,
            },
        );
        st.advance(&q);
    }
    (st, log)
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_sloppy_driver_still_reaches_the_finish() {
    for seed in [7u32, 1, 2, 3, 42] {
        let (st, log) = sloppy(seed);
        say!(
            "sloppy seed {seed}: finished {} in {:.2}s, {} respawns, {} entries",
            st.finished,
            st.finish_time(),
            st.respawns,
            log.len()
        );
        assert!(st.finished, "sloppy seed {seed} reaches the finish");
        let r = replay(&log, None);
        assert!(
            r.finished && r.finish_tick == st.finish_tick,
            "and its replay matches too"
        );
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn respawn_returns_to_the_last_checkpoint() {
    let c = Course::get();
    let mut rs = State::new();
    let push = Input {
        steer: 0.0,
        throttle: 1.0,
        jump: false,
        respawn: false,
    };
    for _ in 0..60 * 12 {
        rs.advance(&push);
    }
    let cp = rs.checkpoint;
    rs.advance(&Input {
        respawn: true,
        throttle: 0.0,
        ..push
    });
    say!("respawn at cp {cp}, s {}", rs.s);
    assert!(cp > 0, "it got past a checkpoint in 12 s");
    assert!(
        rs.s == c.checkpoints[cp]
            && !rs.air
            && rs.respawns == 1
            && rs.events.contains(&Event::Respawn)
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn logs_malformed_refused_and_cut_short_does_not_finish() {
    // Type errors are refused when the wire log is parsed.
    assert!(serde_json::from_str::<Vec<LogEntry>>(r#"[["x",0,0,false,false]]"#).is_err());
    assert!(serde_json::from_str::<Vec<LogEntry>>(r#"[[1.5,0,0,false,false]]"#).is_err());
    assert!(serde_json::from_str::<Vec<LogEntry>>(r#"[[1,0,0,0,false]]"#).is_err());
    let ok: Vec<LogEntry> =
        serde_json::from_str(r#"[[0,0.5,1,false,false],[30,-0.25,0,true,false]]"#).unwrap();
    assert_eq!(valid_log(&ok), Ok(()));
    let e = |tick, steer, throttle| LogEntry {
        tick,
        steer,
        throttle,
        jump: false,
        respawn: false,
    };
    assert_eq!(valid_log(&[e(5, 2.0, 0.0)]), Err(LogError::BadInput));
    assert_eq!(
        valid_log(&[e(9, 0.0, 0.0), e(3, 0.0, 0.0)]),
        Err(LogError::BadTick)
    );
    assert_eq!(
        valid_log(&vec![e(0, 0.0, 0.0); 20001]),
        Err(LogError::BadLog)
    );
    // Round trip on the wire.
    let (st, log) = run_bot(0.0, false, None, false);
    let json = serde_json::to_string(&log).unwrap();
    let back: Vec<LogEntry> = serde_json::from_str(&json).unwrap();
    assert_eq!(back, log);
    // Cut short: replays, but doesn't finish.
    assert!(!replay(&log, Some(st.finish_tick - 60)).finished);
    // A log that respawns every tick (as long as a log may be) never gets far enough.
    let stuck: Vec<LogEntry> = (0..20000)
        .map(|t| LogEntry {
            tick: t,
            steer: 0.0,
            throttle: 1.0,
            jump: false,
            respawn: true,
        })
        .collect();
    assert_eq!(
        verify(&stuck, None, 1).map(|_| ()),
        Err(VerifyError::DidNotFinish)
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn stars_on_the_learnable_lines() {
    let c = Course::get();
    let over_gap = c
        .stars
        .iter()
        .filter(|s| !c.path(s.path).frame(s.s).floor)
        .count();
    say!(
        "{} stars, {} over gaps; first {:?}",
        c.stars.len(),
        over_gap,
        c.stars.first()
    );
    assert!(
        c.stars.len() >= 18 && over_gap == 0,
        "stars line the course, none over a gap"
    );
    assert!(
        c.stars.iter().all(|s| s.path == PathId::Main),
        "stars only on the main route"
    );
    assert!(
        c.stars.windows(2).all(|w| w[0].s < w[1].s),
        "sorted down the course"
    );
    // A star hunter collects every star cleanly, and the replay counts the same.
    let (hs, hlog) = run_bot(0.0, false, None, true);
    say!(
        "star hunter: {}/{} stars, {:.4}s (tick {}), {} respawns",
        hs.star_count,
        c.stars.len(),
        hs.finish_time(),
        hs.finish_tick,
        hs.respawns
    );
    assert!(
        hs.finished && hs.star_count as usize == c.stars.len() && hs.respawns == 0,
        "a star hunter collects every star cleanly"
    );
    let hr = replay(&hlog, None);
    assert!(
        hr.star_count == hs.star_count && hr.finish_tick == hs.finish_tick,
        "and the replay counts the same stars"
    );
    // The centre line misses stars (they reward a line).
    let (plain, _) = run_bot(0.0, false, None, false);
    say!("centre line: {}/{} stars", plain.star_count, c.stars.len());
    assert!(
        (plain.star_count as usize) < c.stars.len(),
        "the centre line misses stars"
    );
    assert_eq!(hs.finish_tick, STAR_HUNTER_TICK, "star hunter pinned");
}

const STAR_HUNTER_TICK: u32 = 2950;

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn ghosts_and_splits() {
    // The ghost: the same sim fed the logged inputs runs exactly the verified run.
    let (st, log) = run_bot(0.0, false, None, false);
    let mut g = Player::new(&log);
    while !g.st.finished && g.st.tick < 60 * 60 * 4 {
        g.step();
    }
    let cs = replay(&log, None);
    assert!(
        g.st.finished && g.st.finish_tick == cs.finish_tick && cs.finish_tick == st.finish_tick,
        "the ghost runs exactly that run"
    );
    // Splits against it: every checkpoint after the start, and the finish.
    let sp = Splits::of(&log);
    say!("splits {:?}", sp);
    assert_eq!(sp.finish, Some(st.finish_tick));
    assert!(sp.checkpoints[0].is_none() && sp.checkpoints[1..].iter().all(|t| t.is_some()));
    assert!(sp.checkpoints[1..].windows(2).all(|w| w[0] < w[1]));
    // Racing it, the expert finishes ahead (a negative split); checkpoint splits are reported.
    let (_, elog) = run_bot(0.4, true, None, false);
    let mut e = Player::new(&elog);
    let mut shown = Vec::new();
    while !e.st.finished {
        e.step();
        for ev in &e.st.events {
            match ev {
                Event::Checkpoint => shown.push(split(sp.checkpoints[e.st.checkpoint], e.st.tick)),
                Event::Finish => shown.push(split(sp.finish, e.st.tick)),
                _ => {}
            }
        }
    }
    say!("expert's splits against the clean run: {shown:?}");
    assert!(shown.last().unwrap().unwrap() < -5.0);
    assert_eq!(split(None, 100), None);
    assert_eq!(split(Some(90), 120), Some(0.5));
    // A verified run is kept as a ghost unless its log is huge.
    assert!(race::verify::keeps_as_ghost(&log));
    assert!(!race::verify::keeps_as_ghost(&vec![
        log[0];
        race::verify::GHOST_MAX
            + 1
    ]));
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn verification_medals_coins_and_boards() {
    // Medal thresholds (Bronze 55 on course 2).
    let name = |t: f64| medal_for(t).map(|m| m.name);
    assert_eq!(
        (name(39.5), name(39.51), name(45.0), name(55.0), name(55.01)),
        (
            Some("Gold"),
            Some("Silver"),
            Some("Silver"),
            Some("Bronze"),
            None
        )
    );
    // Coins: finishing, a coin a star and 25 for the set, the medal, today's share (at least 1).
    assert_eq!(coins_for(36.0, 0, 24, 1), 20 + 120);
    assert_eq!(coins_for(50.0, 24, 24, 1), 20 + 24 + 25 + 40);
    assert_eq!(coins_for(60.0, 3, 24, 1), 23);
    assert_eq!(coins_for(36.0, 0, 24, 6), 35);
    assert_eq!(coins_for(60.0, 0, 24, 9), 5);
    assert!(
        pay_share(1) == 1.0
            && pay_share(race::verify::FULL_PAY_RUNS) == 1.0
            && pay_share(race::verify::FULL_PAY_RUNS + 1) == race::verify::LATER_SHARE
    );
    // The server replays the expert's log: a gold run.
    let (st, log) = run_bot(0.4, true, None, false);
    let r = verify(&log, Some(st.finish_time() + 3.0), 1).unwrap();
    say!(
        "verified expert: {:.4}s {:?} +{} coins ({} stars)",
        r.time,
        r.medal.map(|m| m.name),
        r.coins,
        r.stars
    );
    assert_eq!(r.finish_tick, st.finish_tick);
    assert_eq!(r.medal.map(|m| m.name), Some("Gold"));
    assert_eq!(r.coins, coins_for(r.time, r.stars, r.star_total, 1));
    assert!(!r.reduced && verify(&log, None, 6).unwrap().reduced);
    // A run claimed faster than real time is refused (1.5 s slack).
    let (_, logc) = run_bot(0.0, false, None, false);
    let rc = verify(&logc, None, 1).unwrap();
    say!(
        "verified clean: {:.4}s {:?} +{} coins ({} stars)",
        rc.time,
        rc.medal.map(|m| m.name),
        rc.coins,
        rc.stars
    );
    assert_eq!(
        verify(&logc, Some(1.0), 1).map(|_| ()),
        Err(VerifyError::FasterThanRealTime)
    );
    assert!(verify(&logc, Some(rc.time - 1.4), 1).is_ok());
    assert!(
        VerifyError::FasterThanRealTime
            .message()
            .contains("real time")
    );
    // Weekly prizes for the top ten, more for higher places.
    let wp = race::verify::WEEK_PRIZES;
    assert!(wp.len() == 10 && wp.windows(2).all(|w| w[1] <= w[0]));
    let keys = ["11", "22", "33"];
    assert_eq!((rank_in(&keys, 22), rank_in(&keys, 99)), (Some(2), None));
    assert_eq!(
        (week_prize(Some(1)), week_prize(None), week_prize(Some(11))),
        (wp[0], 0, 0)
    );
    // The rival is the time just ahead of yours, never the leader or you.
    let top: Vec<BoardEntry> = [(1, 40.0), (2, 42.0), (3, 45.0), (4, 50.0)]
        .iter()
        .map(|&(user_id, time)| BoardEntry {
            user_id,
            name: format!("p{user_id}"),
            time,
        })
        .collect();
    let rid = |t: &[BoardEntry], u, b| rival_for(t, u, b).map(|e| e.user_id);
    assert_eq!(rid(&top, 9, Some(47.0)), Some(3));
    assert_eq!(rid(&top, 9, None), Some(4));
    assert_eq!(rid(&top, 3, Some(45.0)), Some(2));
    assert_eq!(rid(&top, 9, Some(41.0)), None);
    assert_eq!(rid(&top[..1], 9, None), None);
    // Weeks roll over on Monday: 1970-01-05 00:00 UTC starts week 0.
    assert_eq!(
        (
            week(4.0 * 86400.0 - 1.0),
            week(4.0 * 86400.0),
            week(11.0 * 86400.0)
        ),
        (-1, 0, 1)
    );
}

/// The playthrough report's gate (race-report.mjs): every kind of driver finishes every run,
/// under one respawn a run on average, no section bounces drivers off its walls twice a visit,
/// the expert always wins gold and the star hunter always gets every star. Roblox's seeded
/// `Random` can't be reproduced, so the drivers draw from mulberry32 with the report's seeds.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn playthrough_gate() {
    const RUNS: u32 = 8;
    let c = Course::get();
    // Per section: (ticks, bumps, visits).
    let mut sections: Vec<(&'static str, u32, u32, u32)> = Vec::new();
    let mut fails = Vec::new();
    for prof in PROFILES {
        let (mut finished, mut respawns, mut stars, mut gold) = (0, 0, 0, 0);
        let mut times = Vec::new();
        for seed in 1..=RUNS {
            let mut d = Driver::new(prof, seed);
            let mut st = State::new();
            let mut last = "";
            while !st.finished && st.tick < 60 * 240 {
                let input = d.input(&st);
                let here = c.path(st.path).frame(st.s).section;
                st.advance(&input);
                let i = match sections.iter().position(|e| e.0 == here) {
                    Some(i) => i,
                    None => {
                        sections.push((here, 0, 0, 0));
                        sections.len() - 1
                    }
                };
                sections[i].1 += 1;
                if here != last {
                    sections[i].3 += 1;
                    last = here;
                }
                sections[i].2 += st.events.iter().filter(|e| **e == Event::Bump).count() as u32;
            }
            respawns += st.respawns;
            stars += st.star_count;
            if st.finished {
                finished += 1;
                times.push(st.finish_time());
                if medal_for(st.finish_time()).map(|m| m.name) == Some("Gold") {
                    gold += 1;
                }
            }
        }
        times.sort_by(f64::total_cmp);
        say!(
            "{:<12} finish {}/{RUNS}  median {:>6.2}  best {:>6.2}  respawns/run {:.2}  gold {gold}  stars/run {:.1}",
            prof.name,
            finished,
            times
                .get(times.len().saturating_sub(1) / 2)
                .copied()
                .unwrap_or(f64::NAN),
            times.first().copied().unwrap_or(f64::NAN),
            respawns as f64 / RUNS as f64,
            stars as f64 / RUNS as f64
        );
        if finished != RUNS {
            fails.push(format!("{} always finishes", prof.name));
        }
        if respawns as f64 / RUNS as f64 >= 1.0 {
            fails.push(format!("{} respawns under 1 a run", prof.name));
        }
        if prof.name == "expert" && gold != RUNS {
            fails.push("the expert wins gold".into());
        }
        if prof.stars && stars != RUNS * c.stars.len() as u32 {
            fails.push("the star hunter gets every star".into());
        }
    }
    for (name, ticks, bumps, visits) in &sections {
        let per = *bumps as f64 / (*visits).max(1) as f64;
        say!("section {name:<16} ticks {ticks:>6}  bumps/visit {per:.2}");
        if per >= 2.0 {
            fails.push(format!("{name} under 2 bumps a visit"));
        }
    }
    assert!(fails.is_empty(), "playthrough gate failed: {fails:?}");
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn step_returns_a_pose_on_the_track() {
    let mut st = State::new();
    let c = Course::get();
    let mut last = st.pose().position;
    let mut took = BTreeSet::new();
    let mut max_move = (0.0, 0, String::new());
    while !st.finished && st.tick < 60 * 120 {
        let input = race::bot(&st, 0.4, true, false);
        let pose = st.step(&race::quantize(&input));
        let d = [
            pose.position[0] - last[0],
            pose.position[1] - last[1],
            pose.position[2] - last[2],
        ];
        // Never teleports (no respawns on this run; a path switch may snap a few studs, as in
        // Luau), and a pose on the track sits R above it.
        let moved = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if moved > max_move.0 {
            max_move = (moved, st.tick, format!("{:?}", st.events));
        }
        assert!(moved < 8.0, "tick {} jumped {d:?}", st.tick);
        if !pose.air {
            assert_eq!(
                pose.position,
                c.path(pose.path).frame(pose.s).world(pose.u, race::sim::R)
            );
        }
        // The chase camera sits behind and above the marble.
        let cam = st.chase_camera(pose.position, pose.forward);
        let cd = ((cam[0] - pose.position[0]).powi(2)
            + (cam[1] - pose.position[1]).powi(2)
            + (cam[2] - pose.position[2]).powi(2))
        .sqrt();
        assert!(
            cam[1] > pose.position[1] && cd > 5.0 && cd < 80.0,
            "camera {cd} at tick {}",
            st.tick
        );
        for e in &st.events {
            took.insert(format!("{e:?}"));
        }
        last = pose.position;
    }
    say!("events seen: {took:?}");
    say!(
        "largest move per tick {:.3} at tick {} (events {})",
        max_move.0,
        max_move.1,
        max_move.2
    );
    assert!(st.finished);
    for e in [
        "Boost",
        "Land",
        "Checkpoint",
        "Finish",
        "Path(Bridge)",
        "Path(Falls)",
        "Path(Main)",
    ] {
        assert!(took.contains(e), "never saw {e}");
    }
    // A jump press takes off once; holding it does nothing more.
    let mut j = State::new();
    let press = Input {
        steer: 0.0,
        throttle: 1.0,
        jump: true,
        respawn: false,
    };
    let pose = j.step(&press);
    assert!(pose.air && j.events.contains(&Event::Jump) && pose.velocity[1] > 0.0);
    while j.air {
        j.advance(&press);
    }
    j.advance(&press);
    assert!(
        !j.air && !j.events.contains(&Event::Jump),
        "held jump doesn't re-jump"
    );
}
