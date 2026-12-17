//! The economy screens' actions change the wallet exactly as ringer-core says: a bag, a melt, a
//! trade-up, the daily reward (and the welcome-back gift), quests (and the all-three bonus), and
//! a match's pay. Then the same through a Bevy app: an `EcoAction` message in, the wallet saved
//! and announced (`WalletChanged`) out.

use std::time::Duration;

use bevy::{prelude::*, time::TimeUpdateStrategy};
use ringer_core::economy::{self, BAG_PRICE, Owned};
use ringer_core::flex;
use ringer_core::forge::{TRADE_UP_COUNT, Tier, local_uid, mint_collectible};
use ringer_core::progression as prog;
use ringer_core::save::WALLET_KEY;
use ringer_game::collection::{CollectionPlugin, EcoAction, Economy, Outcome, QUEST_PARTS, Uids, apply, pay_match};
use ringer_game::platform::{MatchFinished, PlatformPlugin, Saves, WalletChanged, WallClock};

const NOW: i64 = 1_797_692_400_000;
const DAY: i64 = NOW.div_euclid(86_400_000);

fn rich() -> Economy {
    let mut e = Economy::default();
    e.wallet.coins = 5_000;
    e
}

#[test]
fn opening_a_bag_is_ringer_cores_open_bag() {
    let mut eco = rich();
    let before = eco.wallet.clone();
    let mut uids = Uids { salt: 7, n: 0 };
    let out = apply(&mut eco, &EcoAction::OpenBag, NOW, &mut uids);
    let (want, c) = economy::open_bag(&before, &local_uid(7, 1), NOW as f64).unwrap();
    assert_eq!(out, Outcome::Opened(c.clone()));
    assert_eq!(eco.wallet.coins, want.coins);
    assert_eq!(eco.wallet.coins, before.coins - BAG_PRICE);
    assert_eq!(eco.wallet.owned, want.owned);
    assert_eq!(eco.wallet.bags_opened, want.bags_opened);
    // The bag counts toward a "open bags" quest only if one was drawn; either way the quests exist.
    assert!(eco.wallet.quests.is_some());
    // Too poor: refused, nothing changes.
    let mut poor = Economy::default();
    poor.wallet.coins = BAG_PRICE - 1;
    let w = poor.wallet.clone();
    assert!(matches!(apply(&mut poor, &EcoAction::OpenBag, NOW, &mut uids), Outcome::Refused(_)));
    assert_eq!(poor.wallet.coins, w.coins);
    assert_eq!(poor.wallet.owned, w.owned);
}

#[test]
fn melting_pays_melt_value() {
    let mut eco = rich();
    let mut uids = Uids { salt: 9, n: 0 };
    let Outcome::Opened(c) = apply(&mut eco, &EcoAction::OpenBag, NOW, &mut uids) else { panic!() };
    let before = eco.wallet.clone();
    let (want, coins) = economy::melt(&before, &c.id).unwrap();
    assert_eq!(coins, economy::melt_value(c.tier, c.wear, c.shiny, c.effect));
    assert_eq!(apply(&mut eco, &EcoAction::Melt(c.id.clone()), NOW, &mut uids), Outcome::Melted(coins));
    assert_eq!(eco.wallet.coins, want.coins);
    assert!(eco.wallet.owned.iter().all(|o| o.id != c.id));
}

#[test]
fn five_of_a_tier_trade_up_to_the_next() {
    let mut eco = rich();
    for i in 0..TRADE_UP_COUNT as u32 {
        let c = mint_collectible(&local_uid(0x51, i + 1), Some(Tier::Rare));
        eco.wallet.owned.push(Owned { id: c.id, tier: Tier::Rare, at: 0.0, tally: None });
    }
    let ids: Vec<String> = eco.wallet.owned.iter().map(|o| o.id.clone()).collect();
    let before = eco.wallet.clone();
    let mut uids = Uids { salt: 3, n: 10 };
    let out = apply(&mut eco, &EcoAction::TradeUp(ids.clone()), NOW, &mut uids);
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let (want, c) = economy::trade_up(&before, &refs, &local_uid(3, 11), NOW as f64).unwrap();
    assert_eq!(c.tier, Tier::Epic);
    assert_eq!(out, Outcome::TradedUp(c));
    assert_eq!(eco.wallet.owned, want.owned);
    assert_eq!(eco.wallet.coins, want.coins);
    // Four, or mixed tiers: refused.
    let mut eco2 = rich();
    eco2.wallet.owned = before.owned[..4].to_vec();
    let four: Vec<String> = eco2.wallet.owned.iter().map(|o| o.id.clone()).collect();
    assert!(matches!(apply(&mut eco2, &EcoAction::TradeUp(four), NOW, &mut uids), Outcome::Refused(_)));
}

#[test]
fn the_daily_reward_streak_and_welcome_back() {
    // Came back the next day: the streak's next step.
    let mut eco = Economy::default();
    eco.wallet.last_daily = DAY - 1;
    eco.wallet.streak = 2;
    let before = eco.wallet.clone();
    let (want, coins, streak) = economy::claim_daily(&before, DAY).unwrap();
    let out = apply(&mut eco, &EcoAction::ClaimDaily, NOW, &mut Uids { salt: 1, n: 0 });
    assert_eq!(out, Outcome::Daily { coins, streak, welcome_back: 0 });
    assert_eq!(eco.wallet.coins, want.coins);
    assert_eq!((eco.wallet.streak, eco.wallet.last_daily), (want.streak, DAY));
    // Twice the same day: refused.
    let c = eco.wallet.coins;
    assert!(matches!(apply(&mut eco, &EcoAction::ClaimDaily, NOW, &mut Uids { salt: 1, n: 0 }), Outcome::Refused(_)));
    assert_eq!(eco.wallet.coins, c);
    // Away for ten days: the reward plus the welcome-back gift.
    let mut eco = Economy::default();
    eco.wallet.last_daily = DAY - 10;
    let back = flex::comeback_bonus(eco.wallet.last_daily, DAY);
    assert!(back > 0);
    let before = eco.wallet.coins;
    let Outcome::Daily { coins, welcome_back, .. } = apply(&mut eco, &EcoAction::ClaimDaily, NOW, &mut Uids { salt: 1, n: 0 }) else { panic!() };
    assert_eq!(welcome_back, back);
    assert_eq!(eco.wallet.coins, before + coins + back);
}

#[test]
fn quests_pay_and_all_three_pay_a_bonus() {
    let mut eco = Economy::default();
    let mut q = prog::quests_for(None, DAY, 5, &QUEST_PARTS);
    for e in &mut q.list {
        e.progress = prog::quest_def(&e.id).unwrap().goal;
    }
    eco.wallet.quests = Some(q.clone());
    eco.wallet.quest_seed = Some(5);
    let mut uids = Uids { salt: 1, n: 0 };
    for (i, e) in q.list.iter().enumerate() {
        let reward = prog::quest_def(&e.id).unwrap().reward as u64;
        let before = eco.wallet.coins;
        let out = apply(&mut eco, &EcoAction::ClaimQuest(e.id.clone()), NOW, &mut uids);
        let last = i == q.list.len() - 1;
        let bonus = if last { prog::ALL_QUESTS_BONUS as u64 } else { 0 };
        assert_eq!(out, Outcome::Quest { coins: reward, all_bonus: bonus }, "quest {i}");
        assert_eq!(eco.wallet.coins, before + reward + bonus);
    }
    // Claimed already: refused.
    assert!(matches!(apply(&mut eco, &EcoAction::ClaimQuest(q.list[0].id.clone()), NOW, &mut uids), Outcome::Refused(_)));
}

#[test]
fn a_match_pays_match_reward_times_the_multiplier() {
    let mut eco = Economy::default();
    let f = MatchFinished { won: true, mine: 7, theirs: 3, behind_by: 2, online: false, vs_player: false, arena: "desk".into() };
    let mult = flex::coin_multiplier(&eco.wallet, 0, NOW.div_euclid(1000));
    let want = (economy::match_reward(true, 7) as f64 * mult).floor() as u64;
    let before = eco.wallet.coins;
    let r = pay_match(&mut eco, &f, NOW, &mut Uids { salt: 1, n: 0 });
    assert_eq!(r.coins, want);
    assert_eq!(eco.wallet.coins, before + want);
    assert!(eco.wallet.aura.unwrap_or(0) > 0, "a won game earns aura");
    assert_eq!(eco.progress.stats.won, 1);
}

#[derive(Resource, Default)]
struct Seen(Vec<WalletChanged>);

#[test]
fn an_action_through_the_app_saves_and_announces_the_wallet() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
        .insert_resource(WallClock { fixed: Some(NOW) })
        .add_plugins(ringer_game::session::SessionPlugin { setup: default() })
        .add_plugins(PlatformPlugin)
        .add_plugins(CollectionPlugin)
        .init_resource::<Seen>()
        .add_systems(Last, |mut r: MessageReader<WalletChanged>, mut s: ResMut<Seen>| s.0.extend(r.read().cloned()));
    app.update();
    app.world_mut().resource_mut::<Economy>().wallet.coins = 1_000;
    app.world_mut().write_message(EcoAction::OpenBag);
    app.update();
    let coins = app.world().resource::<Economy>().wallet.coins;
    assert_eq!(coins, 1_000 - BAG_PRICE);
    let seen = &app.world().resource::<Seen>().0;
    assert_eq!(seen.last().map(|w| w.wallet.coins), Some(coins));
    let saved = app.world().resource::<Saves>().read(WALLET_KEY).expect("the wallet was not saved");
    let w: economy::Wallet = serde_json::from_str(&saved.data).unwrap();
    assert_eq!(w.coins, coins);
    assert_eq!(w.owned.len(), 1);
}
