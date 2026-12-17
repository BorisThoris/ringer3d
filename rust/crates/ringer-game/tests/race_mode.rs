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

#[test]
fn race_sounds_follow_the_table() {
    use ringer_audio::{Chime, ContactKind, Sfx, Surface, UiSound};
    use ringer_game::race_mode::{
        RaceImpact,
        audio::{countdown_cue, race_cues, surface_for},
    };
    // Countdown: a tick passing 3, 2, 1; GO at 0; nothing in between.
    let beeps: Vec<_> = [(3.2, 2.9), (2.9, 2.5), (2.01, 1.99), (1.02, 0.98), (0.4, 0.0)].iter().map(|&(a, b)| countdown_cue(a, b)).collect();
    assert_eq!(beeps, [Some(Sfx::Ui(UiSound::Tick)), None, Some(Sfx::Ui(UiSound::Tick)), Some(Sfx::Ui(UiSound::Tick)), Some(Sfx::Chime(Chime::Turn))]);
    // Events: a bump is silent unless it's a hard impact; back onto main is silent.
    let ev = [race::Event::Bump, race::Event::Star(3), race::Event::Path(race::PathId::Main), race::Event::Finish];
    assert_eq!(race_cues(&ev, &[], true), [Sfx::Ui(UiSound::Coin), Sfx::Ui(UiSound::Fanfare)]);
    let hit = RaceImpact { course_version: 2, tick: 10, pos: Vec3::ZERO, normal: Vec3::X, speed: 10.0, impulse: 13.5 };
    assert_eq!(race_cues(&[race::Event::Bump], &[hit], false), [Sfx::Clack { strength: 270.0, kind: ContactKind::Kerb }]);
    assert_eq!(race_cues(&[race::Event::Finish], &[], false), [Sfx::Chime(Chime::Win)]);
    assert_eq!((surface_for("Snowcap Esses"), surface_for("Ice Bridge"), surface_for("Pine Canyon"), surface_for("Glow Tunnel")), (Surface::Ice, Surface::Ice, Surface::Gravel, Surface::Concrete));
}

#[test]
fn the_course_has_its_words() {
    use ringer_game::race_mode::{course, signs};
    let mut cg = course::CourseGeo::default();
    course::build_course(&mut cg);
    let texts: Vec<&str> = cg.labels.iter().map(|l| l.text.as_str()).collect();
    let c = race::Course::get();
    let mut want = vec!["START".to_string(), "FINISH".to_string()];
    want.extend((1..c.checkpoints.len()).map(|k| format!("CHECKPOINT {k}")));
    // A sign for every section of every path (bar the finish straight).
    for f in race::PathId::ORDER.iter().flat_map(|&id| c.path(id).frames.iter()) {
        if f.section != "Finish" && !want.iter().any(|w| w == f.section) {
            want.push(f.section.to_string());
        }
    }
    for w in &want {
        assert!(texts.contains(&w.as_str()), "no label {w:?} (have {texts:?})");
    }
    for l in &cg.labels {
        // Upright, readable from the oncoming side, sized to the text.
        assert!(l.up == Vec3::Y && l.right.y.abs() < 1e-5 && l.half.x > 0.0 && l.half.y > 0.0);
        assert!((l.half.x / l.half.y - signs::aspect(&l.text)).abs() < 1e-3, "{} is stretched", l.text);
    }
    // The font: "T" is a bar over a stem; gaps between letters are clear.
    assert!((0..5).all(|x| signs::lit("T", x, 0)) && signs::lit("T", 2, 6) && !signs::lit("T", 0, 6));
    assert!(!signs::lit("AA", 5, 3) && signs::lit("AA", 6, 3));
    println!("{} labels: {texts:?}", cg.labels.len());
}

#[test]
fn a_gamepad_drives_the_race() {
    // Bevy's own gamepad pipeline (what gilrs feeds on a real pad, a Deck included): connect a
    // pad, move its stick and triggers, press A; the race reads steer, push / brake and jump.
    use bevy::input::{
        InputPlugin,
        gamepad::{GamepadAxis, GamepadButton, GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent, RawGamepadButtonChangedEvent, RawGamepadEvent},
    };
    use ringer_game::race_mode::{LiveControls, RaceActions, controls::RaceControlsPlugin};
    let mut app = app(60.0);
    app.add_plugins((InputPlugin, RaceControlsPlugin)).add_message::<bevy::window::CursorMoved>();
    app.world_mut().write_message(EnterRace(RaceSetup { countdown: 0.3, no_rival: true, ..default() }));
    app.update();
    let pad = app.world_mut().spawn_empty().id();
    app.world_mut().write_message(GamepadConnectionEvent::new(pad, GamepadConnection::Connected { name: "Test pad".into(), vendor_id: None, product_id: None }));
    app.update();
    let axis = |app: &mut App, a: GamepadAxis, v: f32| {
        app.world_mut().write_message(RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(pad, a, v)));
    };
    let button = |app: &mut App, b: GamepadButton, v: f32| {
        app.world_mut().write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(pad, b, v)));
    };
    let live = |app: &App| {
        let l = app.world().resource::<LiveControls>();
        (l.steer, l.throttle)
    };
    // Stick right, right trigger: steer right, push.
    axis(&mut app, GamepadAxis::LeftStickX, 0.8);
    button(&mut app, GamepadButton::RightTrigger2, 1.0);
    app.update();
    let (steer, throttle) = live(&app);
    assert!(steer > 0.6 && throttle == 1.0, "stick and trigger: steer {steer}, throttle {throttle}");
    // Left trigger too: the brake wins.
    button(&mut app, GamepadButton::LeftTrigger2, 1.0);
    app.update();
    assert_eq!(live(&app).1, -1.0);
    // Let go (the stick inside its dead zone): coast, straight.
    axis(&mut app, GamepadAxis::LeftStickX, 0.05);
    button(&mut app, GamepadButton::RightTrigger2, 0.0);
    button(&mut app, GamepadButton::LeftTrigger2, 0.0);
    app.update();
    assert_eq!(live(&app), (0.0, 0.0));
    // The action layer (Steam Input) owns the pad: the raw pad is ignored, its intent drives.
    axis(&mut app, GamepadAxis::LeftStickX, -0.9);
    {
        let mut a = app.world_mut().resource_mut::<RaceActions>();
        a.owns_gamepad = true;
        a.intent.steer = 0.5;
        a.intent.push = 1.0;
    }
    app.update();
    assert_eq!(live(&app), (0.5, 1.0));
    app.world_mut().resource_mut::<RaceActions>().owns_gamepad = false;
    axis(&mut app, GamepadAxis::LeftStickX, 0.0);
    // Racing: A jumps.
    while app.world().resource::<RaceRun>().phase == RacePhase::Countdown {
        app.update();
    }
    for _ in 0..10 {
        app.update();
    }
    button(&mut app, GamepadButton::South, 1.0);
    let mut jumped = false;
    for _ in 0..4 {
        app.update();
        jumped |= app.world().resource::<RaceRun>().events.iter().any(|e| matches!(e, race::Event::Jump));
    }
    assert!(jumped, "A on the pad jumps");
}

#[test]
fn the_hud_and_controls_systems_have_no_query_conflicts() {
    // Bevy checks system parameters for conflicting access (B0001) when a schedule initializes:
    // do that for the HUD and controls without a renderer (a conflict here once crashed the exe).
    let mut app = app(60.0);
    app.add_plugins((ringer_game::race_mode::hud::RaceHudPlugin, ringer_game::race_mode::controls::RaceControlsPlugin));
    let world = app.world_mut();
    let mut schedules = world.remove_resource::<Schedules>().expect("schedules");
    schedules.get_mut(Update).expect("an Update schedule").initialize(world).expect("the Update schedule builds");
    world.insert_resource(schedules);
}
