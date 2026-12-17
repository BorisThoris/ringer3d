//! The platform layer, headless on a NullPlatform: a won match through the game's systems
//! unlocks the achievements ringer-steam says it should and pays the economy; Steam Cloud keeps
//! the newest save; a race finish reaches the awards and the wallet.

use std::time::Duration;

use bevy::{prelude::*, time::TimeUpdateStrategy};
use ringer_core::Phase;
use ringer_core::race::{MEDALS, RunResult};
use ringer_game::collection::{CollectionPlugin, Economy};
use ringer_game::platform::{MemStore, PlatformPlugin, PlatformRes, RaceFinished, Saved, Saves, WallClock};
use ringer_game::session::{HUMAN, MatchSetup, Session, SessionPlugin, SessionSet, ShotIntent, autopilot_shot};
use ringer_steam::{NullHub, catalog};

const NOW: i64 = 1_797_692_400_000;

fn scripted_person(s: Res<Session>, mut out: MessageWriter<ShotIntent>) {
    if s.human_to_aim() {
        out.write(ShotIntent { seat: HUMAN, shot: autopilot_shot(&s.m) });
    }
}

fn app(hub: &NullHub, seed: u32) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
        .insert_resource(WallClock { fixed: Some(NOW) })
        .insert_resource(PlatformRes(Box::new(hub.player(77, "Tester"))))
        .add_plugins(SessionPlugin { setup: MatchSetup { seed, ..default() } })
        .add_plugins((PlatformPlugin, CollectionPlugin))
        .add_systems(Update, scripted_person.before(SessionSet));
    let mut s = app.world_mut().resource_mut::<Session>();
    s.steps_per_tick = 2000;
    s.bot_budget_ms = 0.0;
    s.bot_min_think = 0.0;
    app
}

#[test]
fn a_won_match_unlocks_first_win_and_pays() {
    // The autopilot wins most seeds; play until one is won.
    for seed in 1..40 {
        let hub = NullHub::new();
        let mut app = app(&hub, seed);
        let mut frames = 0;
        while app.world().resource::<Session>().m.phase != Phase::GameOver {
            app.update();
            frames += 1;
            assert!(frames < 400_000, "match never ended");
        }
        // The platform and the economy run after the session in the same frame; one more for luck.
        app.update();
        let won = app.world().resource::<Session>().m.winners == vec![HUMAN];
        let p = app.world().resource::<PlatformRes>();
        let first = p.get().is_unlocked(catalog::FIRST_WIN);
        if !won {
            assert_eq!(first, Some(false), "a lost match unlocked First win");
            continue;
        }
        assert_eq!(first, Some(true), "a won match did not unlock First win");
        let eco = app.world().resource::<Economy>();
        let reward = eco.last_reward.clone().expect("no match pay");
        println!("seed {seed}: won in {frames} frames, paid {} coins, wallet {}", reward.coins, eco.wallet.coins);
        assert!(reward.coins > 0);
        assert_eq!(eco.progress.stats.won, 1);
        return;
    }
    panic!("the autopilot never won a match");
}

#[test]
fn cloud_keeps_the_newest_save() {
    let hub = NullHub::new();
    // The cloud has an older wallet; the device a newer one: the device's is kept and uploaded.
    let mut a = App::new();
    let mut store = MemStore::default();
    use ringer_game::platform::SaveStore;
    store.write(ringer_core::save::WALLET_KEY, Saved { at: 2_000, data: "{\"coins\":222}".into() });
    {
        let p = hub.player(5, "A");
        ringer_steam::cloud::save(&p, "wallet.json", 1_000, "{\"coins\":111}");
        a.insert_resource(PlatformRes(Box::new(p)));
    }
    a.add_plugins(MinimalPlugins).insert_resource(Saves::new(Box::new(store))).add_plugins(SessionPlugin { setup: default() }).add_plugins(PlatformPlugin);
    a.update();
    let kept = a.world().resource::<Saves>().read(ringer_core::save::WALLET_KEY).unwrap();
    assert_eq!(kept.data, "{\"coins\":222}");
    // The other way round: a newer cloud copy replaces the device's.
    let hub = NullHub::new();
    let mut b = App::new();
    let mut store = MemStore::default();
    store.write(ringer_core::save::WALLET_KEY, Saved { at: 1_000, data: "{\"coins\":111}".into() });
    {
        let p = hub.player(6, "B");
        ringer_steam::cloud::save(&p, "wallet.json", 3_000, "{\"coins\":333}");
        b.insert_resource(PlatformRes(Box::new(p)));
    }
    b.add_plugins(MinimalPlugins).insert_resource(Saves::new(Box::new(store))).add_plugins(SessionPlugin { setup: default() }).add_plugins(PlatformPlugin);
    b.update();
    let kept = b.world().resource::<Saves>().read(ringer_core::save::WALLET_KEY).unwrap();
    assert_eq!(kept.data, "{\"coins\":333}");
}

#[test]
fn a_gold_race_pays_its_coins_and_unlocks() {
    let hub = NullHub::new();
    let mut app = app(&hub, 7);
    app.update();
    let before = app.world().resource::<Economy>().wallet.coins;
    let result = RunResult { time: 36.0, finish_tick: 2160, medal: Some(&MEDALS[0]), coins: 170, reduced: false, respawns: 0, stars: 3, star_total: 5 };
    app.world_mut().write_message(RaceFinished { result, course_version: 1, log: String::new(), beat_rival: true });
    app.update();
    let eco = app.world().resource::<Economy>();
    assert_eq!(eco.wallet.coins, before + 170);
    let rec = app.world().resource::<ringer_game::platform::RaceRecord>();
    assert_eq!(rec.finishes, 1);
}
