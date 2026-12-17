//! The economy in the game: the wallet and its screens. Every rule is ringer-core's (economy,
//! premium, flex, progression, forge); this module holds the state, applies actions, pays the
//! match rewards, saves, and tells the platform (achievements, stats, boards).
//!
//! - [`Economy`]: the wallet and the progress save, loaded from and written to `Saves`.
//! - [`EcoAction`] -> [`apply`]: one function per action, used by the buttons and the tests.
//! - After each match: `economy::match_reward × flex::coin_multiplier` coins, aura from
//!   `flex::for_shot` (each local shot) and `flex::for_game`, quest counts, stats, the captures
//!   tally on the marble played, and earned named marbles (Golden Taw for a 13-0 sweep, and
//!   whatever `premium::earned_now` says).
//! - Race finishes (`platform::RaceFinished`): the run's coins, aura from `flex::for_race`, quests.
//!
//! Nothing here is sold for money or random-for-money: bags cost coins earned in play and show
//! their odds; the Premium Collection and shop auras are coins only.

pub mod kit;
pub mod nav;
pub mod shell;
pub mod thumb;
pub mod tour;
pub mod ui;

use bevy::prelude::*;
use ringer_core::economy::{self, Wallet};
use ringer_core::flex::{self, Prize};
use ringer_core::forge::{Collectible, Effect, Tier, collectible_from_id, local_uid};
use ringer_core::premium;
use ringer_core::progression::{self as prog, QuestNeed, QuestStat, QuestState};
use ringer_core::save::{self, Progress};

use crate::platform::{MatchFinished, ProgressChanged, RaceFinished, Saves, ShotResolved, TradedUp, WallClock, WalletChanged};

/// Parts of the game this build has, for the quest draw.
pub const QUEST_PARTS: [QuestNeed; 1] = [QuestNeed::Race];

#[derive(Resource, Clone, Debug)]
pub struct Economy {
    pub wallet: Wallet,
    pub progress: Progress,
    /// Collectibles held outside the wallet (Steam items), for the Book and the board.
    pub held: Vec<Collectible>,
    /// The marble the player plays with (an owned collectible's id, or a named marble).
    pub equipped: String,
    /// Steam friends at the table this match (the friend boost).
    pub friends_at_table: u32,
    /// Aura gains of the match so far (local shots).
    pub match_aura: Vec<flex::Gain>,
    /// The last match's pay, for the result card.
    pub last_reward: Option<MatchReward>,
    /// Bumped on every change (screens rebuild).
    pub version: u64,
}

impl Default for Economy {
    fn default() -> Self {
        Economy { wallet: economy::fresh_wallet(), progress: Progress::default(), held: Vec::new(), equipped: "ember".into(), friends_at_table: 0, match_aura: Vec::new(), last_reward: None, version: 0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchReward {
    pub coins: u64,
    pub multiplier: f64,
    pub aura: Vec<flex::Gain>,
    pub granted: Vec<&'static str>,
}

impl Economy {
    pub fn level(&self) -> u32 {
        let s = &self.progress.stats;
        prog::player_level(s.played, s.won, s.captured).level
    }
    /// Today's quests (drawn if the saved ones are another day's).
    pub fn quests(&mut self, day: i64, uids: &mut Uids) -> QuestState {
        let seed = *self.wallet.quest_seed.get_or_insert_with(|| uids.salt as i64 % 100_000);
        let q = prog::quests_for(self.wallet.quests.as_ref(), day, seed, &QUEST_PARTS);
        self.wallet.quests = Some(q.clone());
        q
    }
    fn count(&mut self, day: i64, uids: &mut Uids, stat: QuestStat, amount: u32, key: Option<&str>) {
        let q = self.quests(day, uids);
        self.wallet.quests = Some(prog::count_quest(&q, stat, amount, key));
    }
    pub fn owned_collectibles(&self) -> Vec<Collectible> {
        self.wallet.owned.iter().filter_map(|o| collectible_from_id(&o.id)).chain(self.held.iter().cloned()).collect()
    }
    fn grant_earned(&mut self) -> Vec<&'static str> {
        let has_fx = self.owned_collectibles().iter().any(|c| c.effect != Effect::None);
        let due = premium::earned_now(&self.wallet, self.level(), has_fx);
        for id in &due {
            if let Some(w) = premium::grant_named(&self.wallet, id) {
                self.wallet = w;
            }
        }
        due
    }
}

/// Fresh ids for minted marbles. `salt` is per install (random in play, fixed in tests).
#[derive(Resource, Clone, Debug)]
pub struct Uids {
    pub salt: u32,
    pub n: u32,
}

impl Uids {
    pub fn next(&mut self) -> String {
        self.n = self.n.wrapping_add(1);
        local_uid(self.salt, self.n)
    }
}

impl FromWorld for Uids {
    fn from_world(world: &mut World) -> Self {
        let t = world.get_resource::<WallClock>().map(|c| c.now_ms()).unwrap_or(0);
        Uids { salt: (t as u32) ^ ((t >> 32) as u32).rotate_left(13) ^ 0x9e37_79b9, n: 0 }
    }
}

#[derive(Message, Clone, Debug, PartialEq)]
pub enum EcoAction {
    OpenBag,
    Melt(String),
    TradeUp(Vec<String>),
    ClaimSet(String),
    ClaimDaily,
    Spin,
    ClaimQuest(String),
    BuyNamed(String),
    BuyAura(String),
    PickAura(String),
    Equip(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Opened(Collectible),
    Melted(u64),
    TradedUp(Collectible),
    SetClaimed(u64),
    Daily { coins: u64, streak: u32, welcome_back: u64 },
    Spun { slot: usize, prize: Prize, bag: Option<Collectible> },
    Quest { coins: u64, all_bonus: u64 },
    Bought(String),
    Picked(String),
    Equipped(String),
    Refused(String),
}

impl Outcome {
    /// The marble to show in the bag reveal, if this outcome minted one.
    pub fn reveal(&self) -> Option<&Collectible> {
        match self {
            Outcome::Opened(c) | Outcome::TradedUp(c) => Some(c),
            Outcome::Spun { bag: Some(c), .. } => Some(c),
            _ => None,
        }
    }
}

/// Apply one action to the economy, as ringer-core rules it. `now_ms` = ms since the epoch.
pub fn apply(eco: &mut Economy, a: &EcoAction, now_ms: i64, uids: &mut Uids) -> Outcome {
    let day = now_ms.div_euclid(86_400_000);
    let now = now_ms as f64;
    let w = eco.wallet.clone();
    let out = match a {
        EcoAction::OpenBag => match economy::open_bag(&w, &uids.next(), now) {
            Ok((w, c)) => {
                eco.wallet = w;
                eco.count(day, uids, QuestStat::Bags, 1, None);
                Outcome::Opened(c)
            }
            Err(e) => Outcome::Refused(e.into()),
        },
        EcoAction::Melt(id) => match economy::melt(&w, id) {
            Ok((w, coins)) => {
                eco.wallet = w;
                if eco.equipped == *id {
                    eco.equipped = "ember".into();
                }
                Outcome::Melted(coins)
            }
            Err(e) => Outcome::Refused(e.into()),
        },
        EcoAction::TradeUp(ids) => {
            let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
            match economy::trade_up(&w, &refs, &uids.next(), now) {
                Ok((w, c)) => {
                    eco.wallet = w;
                    Outcome::TradedUp(c)
                }
                Err(e) => Outcome::Refused(e),
            }
        }
        EcoAction::ClaimSet(id) => match economy::claim_set(&w, id, &eco.held) {
            Ok((w, coins)) => {
                eco.wallet = w;
                Outcome::SetClaimed(coins)
            }
            Err(e) => Outcome::Refused(e),
        },
        EcoAction::ClaimDaily => {
            let back = flex::comeback_bonus(w.last_daily, day);
            match economy::claim_daily(&w, day) {
                Ok((w, coins, streak)) => {
                    eco.wallet = economy::earn(&w, back as f64);
                    Outcome::Daily { coins, streak, welcome_back: back }
                }
                Err(e) => Outcome::Refused(e.into()),
            }
        }
        EcoAction::Spin => match flex::spin(&w, day, now_ms.div_euclid(1000)) {
            Ok((w, slot)) => {
                eco.wallet = w;
                let prize = flex::WHEEL[slot].1;
                let bag = if prize == Prize::Bag {
                    match economy::free_bag(&eco.wallet, &uids.next(), now) {
                        Ok((w, c)) => {
                            eco.wallet = w;
                            eco.count(day, uids, QuestStat::Bags, 1, None);
                            Some(c)
                        }
                        Err(_) => None,
                    }
                } else {
                    None
                };
                Outcome::Spun { slot, prize, bag }
            }
            Err(e) => Outcome::Refused(e.into()),
        },
        EcoAction::ClaimQuest(id) => {
            let q = eco.quests(day, uids);
            match prog::claim_quest(&q, id, day) {
                Ok((q, coins)) => {
                    // The bonus is paid by the claim that finishes the list (claims are once only).
                    let bonus = if prog::all_claimed(&q) { prog::ALL_QUESTS_BONUS as u64 } else { 0 };
                    eco.wallet.quests = Some(q);
                    eco.wallet = economy::earn(&eco.wallet, (coins as u64 + bonus) as f64);
                    Outcome::Quest { coins: coins as u64, all_bonus: bonus }
                }
                Err(e) => Outcome::Refused(e.into()),
            }
        }
        EcoAction::BuyNamed(id) => match premium::buy_named(&w, id) {
            Ok(w) => {
                eco.wallet = w;
                Outcome::Bought(id.clone())
            }
            Err(e) => Outcome::Refused(e),
        },
        EcoAction::BuyAura(name) => match flex::buy_aura(&w, name) {
            Ok(w) => {
                eco.wallet = w;
                Outcome::Bought(name.clone())
            }
            Err(e) => Outcome::Refused(e),
        },
        EcoAction::PickAura(name) => match flex::pick_aura(&w, eco.level(), name) {
            Ok(w) => {
                eco.wallet = w;
                Outcome::Picked(name.clone())
            }
            Err(e) => Outcome::Refused(e.into()),
        },
        EcoAction::Equip(id) => {
            let ok = w.owned.iter().any(|o| o.id == *id) || premium::holds(&w, id) || ringer_core::forge::named_marble(id).is_some();
            if ok {
                eco.equipped = id.clone();
                Outcome::Equipped(id.clone())
            } else {
                Outcome::Refused("You don't have that marble.".into())
            }
        }
    };
    if !matches!(out, Outcome::Refused(_)) {
        eco.grant_earned();
        eco.version += 1;
    }
    out
}

/// One finished match's pay: coins (× the multiplier), aura, quests, stats, tally, earned marbles.
pub fn pay_match(eco: &mut Economy, f: &MatchFinished, now_ms: i64, uids: &mut Uids) -> MatchReward {
    let day = now_ms.div_euclid(86_400_000);
    let mult = flex::coin_multiplier(&eco.wallet, eco.friends_at_table, now_ms.div_euclid(1000));
    let coins = (economy::match_reward(f.won, f.mine as u64) as f64 * mult).floor() as u64;
    eco.wallet = economy::earn(&eco.wallet, coins as f64);
    let mut aura = std::mem::take(&mut eco.match_aura);
    aura.extend(flex::for_game(f.won, f.mine, f.theirs, f.behind_by, f.vs_player));
    eco.wallet.aura = Some(flex::apply(eco.wallet.aura.unwrap_or(0), &aura));
    eco.wallet = economy::add_tally(&eco.wallet, &eco.equipped.clone(), f.mine as u64);
    eco.count(day, uids, QuestStat::Played, 1, None);
    eco.count(day, uids, QuestStat::Wins, f.won as u32, None);
    eco.count(day, uids, QuestStat::Captured, f.mine, None);
    eco.count(day, uids, QuestStat::Fields, 1, Some(&f.arena));
    let s = &mut eco.progress.stats;
    s.played += 1;
    s.won += f.won as u64;
    s.captured += f.mine as u64;
    let streak = if f.won { s.streak.unwrap_or(0) + 1 } else { 0 };
    s.streak = Some(streak);
    s.best_streak = Some(s.best_streak.unwrap_or(0).max(streak));
    let mut granted = Vec::new();
    // "Win a match 13 to 0": the Golden Taw.
    if f.won && f.theirs == 0 && f.mine >= ringer_core::TARGET_COUNT as u32 {
        if let Some(w) = premium::grant_named(&eco.wallet, "gold") {
            eco.wallet = w;
            granted.push("gold");
        }
    }
    granted.extend(eco.grant_earned());
    eco.version += 1;
    let r = MatchReward { coins, multiplier: mult, aura, granted };
    eco.last_reward = Some(r.clone());
    r
}

/// A verified race finish: its coins, aura and the race quests.
pub fn pay_race(eco: &mut Economy, r: &RaceFinished, new_best: bool, now_ms: i64, uids: &mut Uids) {
    let day = now_ms.div_euclid(86_400_000);
    eco.wallet = economy::earn(&eco.wallet, r.result.coins as f64);
    let gold = r.result.medal.is_some_and(|m| m.name == ringer_core::race::MEDALS[0].name);
    let aura = flex::for_race(gold, new_best, r.beat_rival);
    eco.wallet.aura = Some(flex::apply(eco.wallet.aura.unwrap_or(0), &aura));
    eco.count(day, uids, QuestStat::Races, 1, None);
    eco.version += 1;
}

/// The last outcome, for the screens (and the reveal).
#[derive(Resource, Default, Debug)]
pub struct LastOutcome {
    pub outcome: Option<Outcome>,
    pub at: f64,
}

/// The economy's per-frame work (the screens run after it).
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CollectionSet;

pub struct CollectionPlugin;

impl Plugin for CollectionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Economy>()
            .init_resource::<Uids>()
            .init_resource::<LastOutcome>()
            .add_message::<EcoAction>()
            .add_systems(Startup, load)
            .add_systems(Update, (on_actions, on_match, on_race).chain().in_set(CollectionSet).after(crate::session::SessionSet).after(crate::platform::PlatformSet));
    }
}

/// Load the wallet and progress saves (after the platform's cloud sync).
pub fn load(mut eco: ResMut<Economy>, saves: Res<Saves>, clock: Res<WallClock>, mut uids: ResMut<Uids>) {
    if let Some(s) = saves.read(save::WALLET_KEY) {
        eco.wallet = save::load(Some(&s.data));
    }
    if let Some(s) = saves.read(save::PROGRESS_KEY) {
        eco.progress = save::load(Some(&s.data));
    }
    eco.quests(clock.day(), &mut uids);
    eco.version += 1;
}

/// Save both stores and tell the platform.
fn commit(eco: &Economy, saves: &mut Saves, at: i64, wallet: &mut MessageWriter<WalletChanged>, progress: Option<&mut MessageWriter<ProgressChanged>>) {
    if let Ok(j) = serde_json::to_string(&eco.wallet) {
        saves.put(save::WALLET_KEY, j, at);
    }
    wallet.write(WalletChanged { wallet: eco.wallet.clone(), held: eco.held.clone() });
    if let Some(pw) = progress {
        if let Ok(j) = serde_json::to_string(&eco.progress) {
            saves.put(save::PROGRESS_KEY, j, at);
        }
        pw.write(ProgressChanged(eco.progress.clone()));
    }
}

#[allow(clippy::too_many_arguments)]
fn on_actions(
    mut eco: ResMut<Economy>,
    mut uids: ResMut<Uids>,
    mut saves: ResMut<Saves>,
    clock: Res<WallClock>,
    time: Res<Time>,
    mut last: ResMut<LastOutcome>,
    mut acts: MessageReader<EcoAction>,
    mut wallet: MessageWriter<WalletChanged>,
    mut traded: MessageWriter<TradedUp>,
) {
    for a in acts.read() {
        let out = apply(&mut eco, a, clock.now_ms(), &mut uids);
        info!("ringer: economy {a:?} -> {}", match &out {
            Outcome::Refused(e) => format!("refused: {e}"),
            o => format!("{o:?}").chars().take(120).collect(),
        });
        if !matches!(out, Outcome::Refused(_)) {
            commit(&eco, &mut saves, clock.now_ms(), &mut wallet, None);
        }
        if matches!(out, Outcome::TradedUp(_)) {
            traded.write(TradedUp);
        }
        last.outcome = Some(out);
        last.at = time.elapsed_secs_f64();
    }
}

#[allow(clippy::too_many_arguments)]
fn on_match(
    mut eco: ResMut<Economy>,
    mut uids: ResMut<Uids>,
    mut saves: ResMut<Saves>,
    clock: Res<WallClock>,
    ctx: Res<crate::platform::PlayContext>,
    mut shots: MessageReader<ShotResolved>,
    mut done: MessageReader<MatchFinished>,
    mut wallet: MessageWriter<WalletChanged>,
    mut progress: MessageWriter<ProgressChanged>,
) {
    for s in shots.read() {
        if s.seat == ctx.local_seat {
            if let Some(g) = flex::for_shot(s.took, s.shooter_out) {
                eco.match_aura.push(g);
            }
        }
    }
    for f in done.read() {
        let r = pay_match(&mut eco, f, clock.now_ms(), &mut uids);
        info!("ringer: match pay {} coins (x{:.2}), aura {:?}, earned {:?}", r.coins, r.multiplier, r.aura.iter().map(|g| g.amount).collect::<Vec<_>>(), r.granted);
        commit(&eco, &mut saves, clock.now_ms(), &mut wallet, Some(&mut progress));
    }
}

fn on_race(
    mut eco: ResMut<Economy>,
    mut uids: ResMut<Uids>,
    mut saves: ResMut<Saves>,
    clock: Res<WallClock>,
    record: Res<crate::platform::RaceRecord>,
    mut races: MessageReader<RaceFinished>,
    mut wallet: MessageWriter<WalletChanged>,
) {
    for r in races.read() {
        // The platform has already folded this run into the record (it runs first).
        let new_best = record.best_time.is_some_and(|b| b >= r.result.time);
        pay_race(&mut eco, r, new_best, clock.now_ms(), &mut uids);
        commit(&eco, &mut saves, clock.now_ms(), &mut wallet, None);
    }
}

/// Tier colours (TS collection.tsx TIER_COLOR).
pub fn tier_color(t: Tier) -> u32 {
    match t {
        Tier::Common => 0xb9c1d0,
        Tier::Rare => 0x4f9dff,
        Tier::Epic => 0xb45cff,
        Tier::Legendary => 0xffaa1e,
        Tier::Mythic => 0xff46be,
    }
}

/// The reveal's tier colours (TS reveal.tsx TIER_COLOUR).
pub fn reveal_color(t: Tier) -> u32 {
    match t {
        Tier::Common => 0xcfd6e4,
        Tier::Rare => 0x3d9bff,
        Tier::Epic => 0xb05cff,
        Tier::Legendary => 0xffb81f,
        Tier::Mythic => 0xff3d7f,
    }
}
