//! The downhill race (Marble Mountain): the course, the deterministic marble physics, bots down
//! every route, exact input replays, log checks and the server's verification. Ported from
//! roblox/tests/race.luau (its world-build, lobby board and client checks are Roblox-only).

use ringer_core::race::{
    self, Course, Event, Input, LogEntry, LogError, MEDALS, PathId, SegmentKind, State,
    VerifyError, medal_for, record, replay, run_bot, valid_log, verify,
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

/// FNV-1a over the bits of every frame of every path: pins the geometry across targets.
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
    h
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn the_course() {
    let c = Course::get();
    let main = c.path(PathId::Main);
    say!(
        "main {} studs ({} frames), finish {}, checkpoints {:?}",
        main.length,
        main.frames.len(),
        c.finish,
        c.checkpoints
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
        assert_eq!(f.path, PathId::Main);
        assert_eq!(m.path, PathId::Main);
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
    // Luau's frames[200].
    let f = main.frames[199];
    assert!((f.tx * f.tx + f.ty * f.ty + f.tz * f.tz - 1.0).abs() < 1e-6);
    assert!((f.ux * f.ux + f.uy * f.uy + f.uz * f.uz - 1.0).abs() < 1e-6 && f.uy > 0.0);
    for p in &c.paths {
        assert_eq!(p.length, (p.frames.len() - 1) as f64 * race::track::STEP);
        for f in &p.frames {
            assert!((f.rx * f.rx + f.ry * f.ry + f.rz * f.rz - 1.0).abs() < 1e-9);
            assert!(f.uy > 0.0 && f.bank().abs() <= 0.5 + 1e-9);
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
    // Two jumps: the Canyon Leap on main, the plunge pool on the falls.
    assert!(main.frames.iter().any(|f| !f.floor));
    assert!(c.path(PathId::Falls).frames.iter().any(|f| !f.floor));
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
    // Geometry is pinned to the bit (native and wasm32 must agree).
    assert_eq!(course_hash(), COURSE_HASH);
}

const COURSE_HASH: u64 = 0xc5a1_d739_5daf_eb24;

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn bots_down_every_route_and_exact_replays() {
    let mut times = Vec::new();
    for (line, shortcuts, name) in [
        (0.0, false, "centre"),
        (-0.3, false, "left line"),
        (0.4, true, "shortcuts"),
    ] {
        let (st, log) = run_bot(line, shortcuts, None);
        say!(
            "{name}: finished {} tick {} = {:.4}s, {} respawns, {} log entries, s bits {:#018x}",
            st.finished,
            st.finish_tick,
            st.finish_time(),
            st.respawns,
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
    // The Roblox cloud tests recorded (commit 43743e1) main route 48.7 s and both shortcuts
    // 36.3 s, the latter before 0a4bbdb moved the Waterfall Chute's merge further down the valley
    // (on the old merge this port gives 36.32 s). Race.luau's medal comment (49.5 s and
    // 37.0 s) is stale; the medals themselves sit above both.
    assert!((t("centre") - 48.7).abs() < 0.1, "clean {}", t("centre"));
    assert!(
        t("shortcuts") > 35.0 && t("shortcuts") < 37.0,
        "expert {}",
        t("shortcuts")
    );
    // Medals are ordered, and the bots earn the ones they set.
    assert!(MEDALS[0].time < MEDALS[1].time && MEDALS[1].time < MEDALS[2].time);
    assert!(t("shortcuts") < MEDALS[0].time && t("centre") < MEDALS[2].time);
    // Pinned to the bit: native and wasm32 give the same runs.
    for (name, tick, bits) in &times {
        let want = PINNED.iter().find(|p| p.0 == *name).unwrap();
        assert_eq!((*tick, *bits), (want.1, want.2), "{name} pinned");
    }
}

const PINNED: &[(&str, u32, u64)] = &[
    ("centre", 2919, 0x40b2_2077_49bb_d02e),
    ("left line", 2918, 0x40b2_20e2_fa99_c87c),
    ("shortcuts", 2143, 0x40b2_2024_1d12_97dd),
];

/// A sloppy driver (wobbling steer, letting go, braking now and then) still gets down the
/// mountain. Roblox's `Random.new(7)` can't be reproduced, so this uses mulberry32 with the same
/// draws in the same order, over several seeds.
fn sloppy(seed: u32) -> (State, Vec<LogEntry>) {
    let mut rng = Rng::new(seed);
    let mut st = State::new();
    let mut log = Vec::new();
    while !st.finished && st.tick < 60 * 240 {
        let b = race::bot(&st, 0.0, false);
        let steer = (b.steer + rng.range(-0.6, 0.6)).clamp(-1.0, 1.0);
        let throttle = if rng.next() < 0.15 {
            -1.0
        } else if rng.next() < 0.5 {
            0.0
        } else {
            1.0
        };
        let jump = b.jump || rng.next() < 0.01;
        let input = Input {
            steer,
            throttle,
            jump,
            respawn: false,
        };
        let q = record(&mut log, st.tick, &input);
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
    for _ in 0..60 * 12 {
        rs.advance(&Input {
            steer: 0.0,
            throttle: 1.0,
            jump: false,
            respawn: false,
        });
    }
    let cp = rs.checkpoint;
    rs.advance(&Input {
        steer: 0.0,
        throttle: 0.0,
        jump: false,
        respawn: true,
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
    let (st, log) = run_bot(0.0, false, None);
    let json = serde_json::to_string(&log).unwrap();
    let back: Vec<LogEntry> = serde_json::from_str(&json).unwrap();
    assert_eq!(back, log);
    // Cut short: replays, but doesn't finish.
    let short = replay(&log, Some(st.finish_tick - 60));
    assert!(!short.finished);
    assert_eq!(
        verify(&log[..log.len() / 3], None).map(|_| ()),
        Err(VerifyError::DidNotFinish)
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn verification_medals_and_coins() {
    // Medal thresholds and rewards.
    assert_eq!(medal_for(37.0).0.map(|m| m.name), Some("Gold"));
    assert_eq!(medal_for(37.0).1, 140);
    assert_eq!(medal_for(39.5).1, 140);
    assert_eq!(medal_for(39.51).0.map(|m| m.name), Some("Silver"));
    assert_eq!(medal_for(45.0).1, 90);
    assert_eq!(medal_for(49.5).0.map(|m| m.name), Some("Bronze"));
    assert_eq!(medal_for(54.0).1, 60);
    assert_eq!(medal_for(54.01), (None, 20));
    // The server replays the expert's log: a gold run.
    let (st, log) = run_bot(0.4, true, None);
    let r = verify(&log, Some(st.finish_time() + 3.0)).unwrap();
    say!(
        "verified expert: {:.4}s {:?} +{} coins",
        r.time,
        r.medal.map(|m| m.name),
        r.coins
    );
    assert_eq!(r.finish_tick, st.finish_tick);
    assert_eq!(r.medal.map(|m| m.name), Some("Gold"));
    assert_eq!(r.coins, 20 + 120);
    // The clean main route.
    let (stc, logc) = run_bot(0.0, false, None);
    let rc = verify(&logc, None).unwrap();
    say!(
        "verified clean: {:.4}s {:?} +{} coins",
        rc.time,
        rc.medal.map(|m| m.name),
        rc.coins
    );
    assert_eq!(rc.finish_tick, stc.finish_tick);
    // A run claimed faster than real time is refused (1.5 s slack).
    assert_eq!(
        verify(&logc, Some(1.0)).map(|_| ()),
        Err(VerifyError::FasterThanRealTime)
    );
    assert!(verify(&logc, Some(rc.time - 1.4)).is_ok());
    assert!(
        VerifyError::FasterThanRealTime
            .message()
            .contains("real time")
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn step_returns_a_pose_on_the_track() {
    let mut st = State::new();
    let c = Course::get();
    let mut last = st.pose().position;
    let mut took = BTreeSet::new();
    let mut max_move = (0.0, 0, 0.0, String::new());
    while !st.finished && st.tick < 60 * 120 {
        let input = race::bot(&st, 0.4, true);
        let pose = st.step(&race::quantize(&input));
        let d = [
            pose.position[0] - last[0],
            pose.position[1] - last[1],
            pose.position[2] - last[2],
        ];
        // Never teleports (no respawns on this run; a path switch may snap a little, as in Luau),
        // and a pose on the track sits R above it.
        let moved = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if moved > max_move.0 {
            max_move = (moved, st.tick, st.speed(), format!("{:?}", st.events));
        }
        assert!(moved < 8.0, "tick {} jumped {d:?}", st.tick);
        if !pose.air {
            assert_eq!(
                pose.position,
                c.path(pose.path).frame(pose.s).world(pose.u, race::sim::R)
            );
        }
        for e in &st.events {
            took.insert(format!("{e:?}"));
        }
        last = pose.position;
    }
    say!("events seen: {took:?}");
    say!(
        "largest move per tick {:.3} at tick {} (speed {:.1}, events {})",
        max_move.0,
        max_move.1,
        max_move.2,
        max_move.3
    );
    assert!(st.finished);
    // The expert arrives at both lips too fast to need a jump (it only jumps under 60 studs/s);
    // it flies off them and lands.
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
