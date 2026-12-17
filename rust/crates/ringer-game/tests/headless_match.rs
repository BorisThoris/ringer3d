//! A whole match through the game's own systems, headless (no window, no renderer): a scripted
//! person sends shots the way the input does, the bot thinks a slice per frame, the sim replays
//! on the fixed 60 Hz tick. The final match must be bit-for-bit what ringer-core gives when the
//! same match is played directly (plan_bot_shot in one go, finish_shot in one go).

use std::time::Duration;

use bevy::{prelude::*, time::TimeUpdateStrategy};
use ringer_core::{Match, Phase, bot::plan_bot_shot, bot::bot_rng};
use ringer_game::input::pull_to_shot;
use ringer_game::session::{
    BOT, HUMAN, MatchSetup, Session, SessionPlugin, SessionSet, ShotIntent, autopilot_shot, bot_context, build_match, replay_direct,
};

/// The scripted person: the autopilot's shot, sent once per chance to aim.
fn scripted_person(s: Res<Session>, mut out: MessageWriter<ShotIntent>) {
    if s.human_to_aim() {
        out.write(ShotIntent { seat: HUMAN, shot: autopilot_shot(&s.m) });
    }
}

fn play_in_app(setup: &MatchSetup) -> (String, Vec<(usize, ringer_core::Shot)>, u64) {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
        .add_plugins(SessionPlugin { setup: setup.clone() })
        .add_systems(Update, scripted_person.before(SessionSet));
    // Think in small slices, as the web build must.
    app.world_mut().resource_mut::<Session>().bot_budget_ms = 0.0;
    let mut frames = 0u64;
    while app.world().resource::<Session>().m.phase != Phase::GameOver {
        app.update();
        frames += 1;
        assert!(frames < 2_000_000, "match never ended");
    }
    let s = app.world().resource::<Session>();
    (s.m.hash(), s.shots.clone(), frames)
}

fn play_direct(setup: &MatchSetup) -> Match {
    let (mut m, _) = build_match(setup);
    while m.phase != Phase::GameOver {
        let shot = if m.current == HUMAN {
            autopilot_shot(&m)
        } else {
            assert_eq!(m.current, BOT);
            plan_bot_shot(bot_context(&m), setup.profile(), bot_rng(m.config.seed, m.shots_taken, m.current))
        };
        assert!(m.shoot(&shot));
        m.finish_shot();
    }
    m
}

#[test]
fn scripted_match_through_the_game_matches_ringer_core() {
    let setup = MatchSetup::default();
    let (hash, shots, frames) = play_in_app(&setup);
    let direct = play_direct(&setup);
    println!("in-app: {} shots in {frames} frames, hash {hash}", shots.len());
    println!("direct: {} shots, scores {:?}, winners {:?}", direct.shot_log.len(), direct.scores, direct.winners);
    assert_eq!(shots.len(), direct.shot_log.len(), "different number of shots");
    for (i, ((seat, a), b)) in shots.iter().zip(&direct.shot_log).enumerate() {
        assert_eq!((*seat, *a), (b.player, b.shot), "shot {i} differs");
    }
    assert_eq!(hash, direct.hash());
    // And the game's own record replays to the same table.
    assert_eq!(replay_direct(&setup, &shots).hash(), hash);
}

#[test]
fn pull_back_maps_to_aim_and_power() {
    // Pressed at the origin, pulled toward -X by 100 px of a 500 px view: shoot +X.
    let (aim, power) = pull_to_shot(Vec2::ZERO, Vec2::new(-1.0, 0.0), 100.0, 500.0).unwrap();
    assert!(aim.abs() < 1e-9);
    assert!((power - 100.0 / (ringer_game::input::FULL_PULL as f64 * 500.0)).abs() < 1e-6);
    // Pulled toward -Z: shoot +Z (aim pi/2), and long drags cap at full power.
    let (aim, power) = pull_to_shot(Vec2::ZERO, Vec2::new(0.0, -2.0), 5000.0, 500.0).unwrap();
    assert!((aim - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    assert_eq!(power, 1.0);
    assert!(pull_to_shot(Vec2::ONE, Vec2::ONE, 0.0, 500.0).is_none());
}

/// Cross-target check: `RINGER_REPLAY_LOG=<a run's log>` replays that run's shot log (say, from
/// the WebGL2 build) through ringer-core here and checks the run's final hash. Run with `--ignored`.
#[test]
#[ignore = "needs RINGER_REPLAY_LOG=<run log>"]
fn replay_a_logged_run() {
    let path = std::env::var("RINGER_REPLAY_LOG").expect("set RINGER_REPLAY_LOG to a run's log");
    let log = std::fs::read_to_string(&path).expect("read the run log");
    let after = |key: &str| log.lines().find_map(|l| l.find(key).map(|i| l[i + key.len()..].to_string())).expect(key);
    let want = after("ringer: final hash ").split_whitespace().next().unwrap().to_string();
    let line = after("ringer: shot log ");
    let list = &line[line.find('[').unwrap()..=line.rfind(']').unwrap()];
    let nums: Vec<f64> = list.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e')).filter(|s| !s.is_empty()).map(|s| s.parse().unwrap()).collect();
    assert_eq!(nums.len() % 5, 0, "shot log is not [seat, place, aim, power, spin] tuples");
    let shots: Vec<(usize, ringer_core::Shot)> = nums
        .chunks(5)
        .map(|c| (c[0] as usize, ringer_core::Shot { place_angle: c[1], aim_angle: c[2], power: c[3], spin: c[4] }))
        .collect();
    let seed = std::env::var("RINGER_REPLAY_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(7);
    let (mut m, _) = build_match(&MatchSetup { seed, ..MatchSetup::default() });
    for (i, (seat, shot)) in shots.iter().enumerate() {
        println!("shot {}: seat {seat}, table before {}", i + 1, m.hash());
        assert_eq!(*seat, m.current, "the logged run and this replay disagree on whose shot {} is", i + 1);
        assert!(m.shoot(shot));
        m.finish_shot();
    }
    println!("replayed {} shots from {path}: {} (run said {want})", shots.len(), m.hash());
    assert_eq!(m.hash(), want);
}
