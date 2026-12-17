//! One Tower floor through the game's own systems, headless: Ember's first floor (Pip on the
//! lawn, the floor's own course and bot), the person scripted with the autopilot. The match
//! must be ringer-core's bit for bit, and the result must move the Tower save the way the TS
//! game does (pay once, run to floor 2, best raised; nothing on a loss).

use std::time::Duration;

use bevy::{prelude::*, time::TimeUpdateStrategy};
use ringer_core::{
    Phase,
    bot::{bot_rng, plan_bot_shot},
    maps::ArenaId,
    save::{Progress, TowerRun},
    story::build_tower,
};
use ringer_game::session::{BOT, HUMAN, Session, SessionPlugin, SessionSet, ShotIntent, autopilot_shot, bot_context, build_match};
use ringer_game::tower::{FloorOutcome, TowerGame, floor_won, stage_setup};

fn scripted_person(s: Res<Session>, mut out: MessageWriter<ShotIntent>) {
    if s.human_to_aim() {
        out.write(ShotIntent { seat: HUMAN, shot: autopilot_shot(&s.m) });
    }
}

#[test]
fn a_tower_floor_plays_through_the_game_and_saves_like_the_ts() {
    let st = build_tower("ember")[0];
    let setup = stage_setup("ember", &st);
    assert_eq!((setup.arena, setup.seed, setup.bot_name.as_deref()), (ArenaId::Grass, st.map_seed, Some("Pip")));

    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
        .add_plugins(SessionPlugin { setup: setup.clone() })
        .add_systems(Update, scripted_person.before(SessionSet));
    app.world_mut().resource_mut::<Session>().bot_budget_ms = 0.0;
    let mut frames = 0u64;
    while app.world().resource::<Session>().m.phase != Phase::GameOver {
        app.update();
        frames += 1;
        assert!(frames < 2_000_000, "floor never ended");
    }
    let s = app.world().resource::<Session>();

    // The same floor played straight through ringer-core.
    let (mut m, _) = build_match(&setup);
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
    assert_eq!(s.m.hash(), m.hash(), "the floor in the game is ringer-core's");
    println!("floor 1: winners {:?}, scores {:?}, {frames} frames", s.m.winners, s.m.scores);

    let mut p = Progress { run: Some(TowerRun { fighter: "ember".into(), stage: 0 }), ..Progress::default() };
    let before = p.clone();
    let g = TowerGame { fighter: "ember".into(), stage: 0, series: (0, 0) };
    match floor_won(&mut p, &g, &s.m.winners) {
        FloorOutcome::Won { coins, last, .. } => {
            assert_eq!((coins, last), (60, false));
            assert_eq!(p.run, Some(TowerRun { fighter: "ember".into(), stage: 1 }));
            assert_eq!(p.best.get("ember"), Some(&1));
        }
        FloorOutcome::Lost { .. } => assert_eq!(p, before, "a lost floor saves nothing"),
        other => panic!("floor 1 is a single game: {other:?}"),
    }
    // Whatever this seed gave, check the other branch too with the same floor.
    let mut q = before.clone();
    let flipped: Vec<usize> = if s.m.winners == [HUMAN] { vec![BOT] } else { vec![HUMAN] };
    let o = floor_won(&mut q, &g, &flipped);
    assert!(matches!(o, FloorOutcome::Won { .. } | FloorOutcome::Lost { .. }));
}
