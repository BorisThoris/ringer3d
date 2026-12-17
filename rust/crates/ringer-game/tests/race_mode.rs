//! Race mode through the game's own systems, headless (no window, no renderer): the race's tick
//! fed a ringer-core bot's input log (or the bot itself) a tick at a time, frame by frame. The
//! finish must be ringer-core's to the tick and the bit (tests/race.rs pins the same runs), the
//! log the race records must be the one it was fed, and the finish message must carry it.

use std::sync::Arc;
use std::time::Duration;

use bevy::{prelude::*, time::TimeUpdateStrategy};
use ringer_core::race::{self, Splits, run_bot};
use ringer_game::race_mode::{
    Driver, EnterRace, MemoryStore, RaceAgain, RaceCorePlugin, RaceFinished, RacePhase, RaceRun, RaceSaves, RaceSetup,
    core::LogPlayer,
};

/// ringer-core's tests/race.rs PINNED: (name, finish tick, final s bits).
const PINNED: &[(&str, f64, bool, u32, u64)] = &[("centre", 0.0, false, 2949, 0x40b2_a927_126f_d7aa), ("shortcuts", 0.4, true, 2162, 0x40b2_a8c4_3779_8a01)];

#[derive(Resource, Default)]
struct Got(Vec<RaceFinished>);

fn collect(mut r: MessageReader<RaceFinished>, mut got: ResMut<Got>) {
    got.0.extend(r.read().cloned());
}

fn app(fps: f64) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / fps)))
        .add_plugins(RaceCorePlugin)
        .init_resource::<Got>()
        .add_systems(Last, collect);
    app
}

/// Run frames until `n` finishes have been reported (or give up).
fn until_finishes(app: &mut App, n: usize) -> u64 {
    let mut frames = 0;
    while app.world().resource::<Got>().0.len() < n {
        app.update();
        frames += 1;
        assert!(frames < 200_000, "the race never finished");
    }
    frames
}

#[test]
fn a_bot_log_through_the_race_matches_ringer_core() {
    for &(name, line, shortcuts, tick, bits) in PINNED {
        let (st, log) = run_bot(line, shortcuts, None, false);
        assert_eq!((st.finish_tick, st.s.to_bits()), (tick, bits), "ringer-core's own {name} run moved");
        // A 144 Hz display (several frames a tick) and a 30 Hz one (two ticks a frame) alike.
        for fps in [144.0, 60.0, 30.0] {
            let mut app = app(fps);
            let log = Arc::new(log.clone());
            app.world_mut().write_message(EnterRace(RaceSetup { driver: Driver::Log(log.clone()), countdown: 1.0, no_rival: true, ..default() }));
            let frames = until_finishes(&mut app, 1);
            let run = app.world().resource::<RaceRun>();
            println!(
                "{name} at {fps} fps: finished tick {} s bits {:#018x} in {frames} frames, {} stars, log {} entries",
                run.st.finish_tick,
                run.st.s.to_bits(),
                run.st.star_count,
                run.log.len()
            );
            assert_eq!(run.phase, RacePhase::Finished);
            assert_eq!((run.st.finish_tick, run.st.s.to_bits()), (tick, bits), "{name} through the race at {fps} fps");
            assert_eq!(run.st.star_count, st.star_count);
            assert_eq!(run.log, *log, "the race records exactly the inputs it was fed");
            let got = &app.world().resource::<Got>().0;
            assert_eq!(got.len(), 1, "one finish message a run");
            let f = &got[0];
            assert_eq!((f.finish_tick, f.course_version, f.stars, f.new_best), (tick, race::track::VERSION, st.star_count, true));
            assert_eq!(*f.log, *log);
            assert_eq!(f.time, tick as f64 / 60.0);
            assert_eq!(f.medal, race::medal_for(f.time).map(|m| m.name));
            assert_eq!(f.coins, race::coins_for(f.time, f.stars, f.star_total, 1));
        }
    }
}

#[test]
fn the_bot_driver_and_race_again_with_a_ghost_and_splits() {
    let mut app = app(60.0);
    app.insert_resource(RaceSaves::new(MemoryStore::default()));
    // The expert's run by the bot itself, one input a tick, as the autoplay drives it.
    app.world_mut().write_message(EnterRace(RaceSetup { driver: Driver::Bot { line: 0.4, shortcuts: true, stars: false }, countdown: 0.5, ..default() }));
    until_finishes(&mut app, 1);
    {
        let run = app.world().resource::<RaceRun>();
        assert_eq!((run.st.finish_tick, run.st.s.to_bits()), (2162, 0x40b2_a8c4_3779_8a01));
        // The first run races a built-in rival (no best yet).
        assert_eq!(run.ghosts.len(), 1);
        assert!(!run.ghosts[0].best);
        assert!(run.splits.is_some(), "with no best, the splits are against the rival");
        assert_eq!(run.result.as_ref().unwrap().medal, Some("Gold"));
    }
    let best = app.world().resource::<RaceSaves>().0.best(race::track::VERSION).expect("the best run is saved");
    assert_eq!(best.finish_tick, 2162);
    // Race again (the results card's button) on the centre route: your best's ghost and splits.
    app.world_mut().resource_mut::<RaceRun>().setup.driver = Driver::Bot { line: 0.0, shortcuts: false, stars: false };
    app.world_mut().write_message(RaceAgain);
    app.update();
    {
        let run = app.world().resource::<RaceRun>();
        assert_eq!(run.phase, RacePhase::Countdown);
        assert!(run.ghosts.iter().any(|g| g.best && g.name == "YOUR BEST"));
        assert_eq!(run.splits, Some(Splits::of(&best.log)));
    }
    let mut shown = Vec::new();
    let mut frames = 0;
    while app.world().resource::<Got>().0.len() < 2 {
        app.update();
        frames += 1;
        assert!(frames < 100_000);
        let run = app.world().resource::<RaceRun>();
        if let Some(s) = &run.last_split {
            if shown.last().is_none_or(|l: &(String, Option<f64>)| l.0 != s.label) {
                shown.push((s.label.clone(), s.delta));
            }
        }
    }
    let run = app.world().resource::<RaceRun>();
    println!("splits against the best: {shown:?}");
    assert_eq!((run.st.finish_tick, run.st.s.to_bits()), (2949, 0x40b2_a927_126f_d7aa));
    // Every gate's split is ringer-core's: this run's tick there against the best's (from both
    // logs' Splits), and the finish split is the gap between the two finishes.
    let (_, centre_log) = run_bot(0.0, false, None, false);
    let mine = Splits::of(&centre_log);
    let theirs = Splits::of(&best.log);
    let want: Vec<(String, Option<f64>)> = (1..mine.checkpoints.len())
        .filter_map(|k| mine.checkpoints[k].map(|t| (format!("CHECKPOINT {k}"), race::split(theirs.checkpoints[k], t))))
        .chain(std::iter::once(("FINISH".to_string(), race::split(theirs.finish, 2949))))
        .collect();
    assert!(shown.len() >= 8);
    assert_eq!(shown, want);
    assert_eq!(shown.last().unwrap(), &("FINISH".to_string(), Some((2949.0 - 2162.0) / 60.0)));
    let r = run.result.as_ref().unwrap();
    assert!(!r.new_best && r.prev_best == Some(2162.0 / 60.0));
    // The second finish of the day pays in full; the best stays the expert's.
    let saves = &app.world().resource::<RaceSaves>().0;
    assert_eq!(saves.finishes_today(), 2);
    assert_eq!(saves.best(race::track::VERSION).unwrap().finish_tick, 2162);
    // The ghost (the same sim fed the best's log) ran exactly the best run.
    let g = run.ghosts.iter().find(|g| g.best).unwrap();
    assert!(g.p.st.finished && g.p.st.finish_tick == 2162);
}

#[test]
fn the_owned_log_player_steps_as_ringer_core_replays() {
    for (line, shortcuts, stars) in [(0.0, false, false), (0.4, true, false), (0.0, false, true)] {
        let (_, log) = run_bot(line, shortcuts, None, stars);
        let want = race::replay(&log, None);
        let mut p = LogPlayer::new(Arc::new(log));
        while !p.st.finished && p.st.tick < 60 * 60 * 6 {
            p.step();
        }
        assert_eq!((p.st.finish_tick, p.st.s.to_bits(), p.st.star_count), (want.finish_tick, want.s.to_bits(), want.star_count));
    }
}

#[test]
fn touch_stick_maps_to_steer_and_throttle() {
    use ringer_game::race_mode::controls::stick_to_controls;
    let (s, t) = stick_to_controls(Vec2::new(100.0, 400.0), Vec2::new(100.0 + 0.11 * 720.0, 400.0), 720.0);
    assert!((s - 1.0).abs() < 1e-5 && t == 1.0, "full right, pushing");
    let (s, t) = stick_to_controls(Vec2::new(100.0, 400.0), Vec2::new(80.0, 470.0), 720.0);
    assert!(s < 0.0 && t == -1.0, "pulled down: brake");
}

#[test]
fn a_branch_switch_does_not_jump_on_screen() {
    // The shortcuts run takes forks; at a switch the sim's position steps sideways (~4.8 studs in
    // one tick). The drawn position must move only as fast as the marble does.
    let (_, log) = run_bot(0.4, true, None, false);
    let fps = 144.0;
    let mut app = app(fps);
    app.world_mut().write_message(EnterRace(RaceSetup { driver: Driver::Log(Arc::new(log)), countdown: 0.2, no_rival: true, ..default() }));
    let (mut last, mut switches, mut worst_raw, mut worst_drawn) = (None::<Vec3>, 0, 0.0f32, 0.0f32);
    while app.world().resource::<Got>().0.is_empty() {
        let before = app.world().get_resource::<RaceRun>().map(|r| r.cur);
        app.update();
        let run = app.world().resource::<RaceRun>();
        let now = run.render_pos();
        let switched = run.events.iter().any(|e| matches!(e, race::Event::Path(_)));
        let respawned = run.events.iter().any(|e| matches!(e, race::Event::Respawn));
        if let (Some(prev), true, false) = (last, switched, respawned) {
            switches += 1;
            // What a frame at this speed covers, with room for a tick landing in the frame.
            let pace = run.st.speed() as f32 * (1.0 / 60.0) * 1.5 + 0.5;
            let along = before.map_or(0.0, |b| b.distance(run.cur));
            worst_raw = worst_raw.max(along - pace);
            worst_drawn = worst_drawn.max(now.distance(prev) - pace);
        }
        last = Some(now);
    }
    println!("{switches} branch switches: raw step over pace {worst_raw:.2} studs, drawn over pace {worst_drawn:.2} studs");
    assert!(switches >= 2, "the shortcuts run switches paths");
    assert!(worst_raw > 2.0, "the sim really snaps (else this test proves nothing)");
    assert!(worst_drawn <= 0.0, "the drawn marble jumps {worst_drawn:.2} studs past its pace at a switch");
}
