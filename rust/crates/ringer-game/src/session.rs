//! The match, as the game runs it: every rule, shot and bot decision is ringer-core's. This
//! module only schedules them: shots arrive as `ShotIntent` messages (from the pointer, the bot
//! or a test), the in-flight sim advances on a fixed 60 Hz tick, and the bot thinks a slice per
//! frame. No rendering here, so a headless app (tests/headless_match.rs) runs the same systems.

use bevy::prelude::*;
use ringer_core::{
    Match, MatchConfig, MatchEvent, Phase, PlayerInfo, PlayerKind, Shot,
    arenas::arena,
    bot::{BotContext, BotPlanner, BotProfile, bot_profile, bot_rng},
    maps::{ArenaId, Difficulty, MapDef, MapSpec, generate_map},
    physics::placement_point,
    world,
};

/// The display tick the sim is replayed on. ringer-core steps at 120 Hz, so each tick runs
/// `steps_per_tick` sim steps (2 = real time).
pub const TICK_HZ: f64 = 60.0;

/// Seat 0 is the person, seat 1 the bot.
pub const HUMAN: usize = 0;
pub const BOT: usize = 1;

#[derive(Clone, Debug)]
pub struct MatchSetup {
    pub seed: u32,
    pub arena: ArenaId,
    pub difficulty: Difficulty,
    pub human_marble: String,
    pub bot_marble: String,
    pub bot_profile: &'static str,
    /// Pass and play: seat 1 is a second person on this device (`bot_marble` is theirs, no bot
    /// thinks, nothing is paid or awarded).
    pub hotseat: bool,
    /// The bot's display name (a Tower fighter, the opponent picked in Quick match); None =
    /// "{profile label} Bot".
    pub bot_name: Option<String>,
}

impl Default for MatchSetup {
    fn default() -> Self {
        MatchSetup {
            seed: 7,
            arena: ArenaId::Desk,
            difficulty: Difficulty::Easy,
            human_marble: "ember".into(),
            bot_marble: "nova".into(),
            bot_profile: "casual",
            bot_name: None,
            hotseat: false,
        }
    }
}

impl MatchSetup {
    pub fn profile(&self) -> &'static BotProfile {
        bot_profile(self.bot_profile).expect("known bot profile")
    }
}

/// The field and a fresh match for a setup: what both the game and a direct ringer-core run use.
pub fn build_match(setup: &MatchSetup) -> (Match, MapDef) {
    let map = generate_map(MapSpec { arena: setup.arena, difficulty: setup.difficulty, seed: setup.seed });
    let a = arena(setup.arena);
    let prof = setup.profile();
    let players = if setup.hotseat {
        vec![
            PlayerInfo { id: "p1".into(), name: "Player 1".into(), marble: setup.human_marble.clone(), kind: PlayerKind::Human, bot_profile: None },
            PlayerInfo { id: "p2".into(), name: "Player 2".into(), marble: setup.bot_marble.clone(), kind: PlayerKind::Human, bot_profile: None },
        ]
    } else {
        vec![
        PlayerInfo { id: "you".into(), name: "You".into(), marble: setup.human_marble.clone(), kind: PlayerKind::Human, bot_profile: None },
        PlayerInfo {
            id: "bot".into(),
            name: setup.bot_name.clone().unwrap_or_else(|| format!("{} Bot", prof.label)),
            marble: setup.bot_marble.clone(),
            kind: PlayerKind::Bot,
            bot_profile: Some(prof.id.into()),
        },
        ]
    };
    let mut m = Match::new(MatchConfig { players, seed: setup.seed, surface: a.surface, pieces: map.pieces.clone(), target_score: None });
    m.start();
    (m, map)
}

/// What the bot sees: the table, nothing else (bot.rs plays fair).
pub fn bot_context(m: &Match) -> BotContext {
    BotContext {
        layout: m.layout.clone(),
        first_shot_of_turn: m.first_shot_of_turn,
        seat_angle: m.seat_angle(m.current),
        surface: m.config.surface,
        pieces: m.config.pieces.clone(),
    }
}

pub fn new_planner(m: &Match, profile: &BotProfile) -> BotPlanner {
    BotPlanner::new(bot_context(m), *profile, bot_rng(m.config.seed, m.shots_taken, m.current))
}

/// Where the shooter sits for the next shot: its rest spot, or the lag line at `place_angle`.
pub fn shooter_spot(m: &Match, place_angle: f64) -> (f64, f64) {
    m.shooter_rest_position().unwrap_or_else(|| placement_point(place_angle))
}

/// A plain, deterministic "person": knuckle down at the seat, aim at the nearest target, firm
/// shot. Used by the scripted test and the input-injecting autoplay (which turns it into a drag).
pub fn autopilot_shot(m: &Match) -> Shot {
    let place = m.seat_angle(m.current);
    let (sx, sz) = shooter_spot(m, place);
    let near = m
        .layout
        .targets
        .iter()
        .min_by(|a, b| {
            let da = (a.x - sx).hypot(a.z - sz);
            let db = (b.x - sx).hypot(b.z - sz);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|t| (t.x, t.z))
        .unwrap_or((0.0, 0.0));
    let d = (near.0 - sx).hypot(near.1 - sz);
    let aim = (near.1 - sz).atan2(near.0 - sx);
    let power = (0.42 + d / world::RING_RADIUS * 0.4).min(0.95);
    Shot { place_angle: place, aim_angle: aim, power, spin: 0.0 }
}

/// A shot someone wants to take now (seat = who is asking).
#[derive(Message, Clone, Copy, Debug)]
pub struct ShotIntent {
    pub seat: usize,
    pub shot: Shot,
}

/// Start a new match (the result screen's "play again").
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct Restart;

/// Physics steps per bot-thinking slice (one imagined shot is a few hundred).
pub const BOT_SLICE: usize = 24;

pub struct BotThink {
    pub planner: BotPlanner,
    pub started: f64,
    pub shot: Option<Shot>,
    pub imagined: u32,
    /// The longest single slice (ms): BOT_SLICE physics steps of an imagined shot.
    pub worst_ms: f64,
}

#[derive(Resource)]
pub struct Session {
    pub setup: MatchSetup,
    pub m: Match,
    pub map: MapDef,
    /// The person's chosen spot on the lag line (first shot of a turn).
    pub place_angle: f64,
    pub bot: Option<BotThink>,
    /// Sim steps per 60 Hz tick (2 = real time).
    pub steps_per_tick: u32,
    /// Hold the replay (the autoplay pauses mid-shot for a screenshot). Never changes a result.
    pub paused: bool,
    /// Minimum cosmetic think time (s) and the per-frame thinking budget (ms of wall time).
    pub bot_min_think: f64,
    pub bot_budget_ms: f64,
    /// Events drained from the match this frame (for the view, HUD and autoplay).
    pub events: Vec<MatchEvent>,
    /// Bumped on every new match, so the view rebuilds.
    pub generation: u32,
    /// Every shot the match took, in order (quantized): the replay record.
    pub shots: Vec<(usize, Shot)>,
}

impl Session {
    pub fn new(setup: MatchSetup) -> Self {
        let (m, map) = build_match(&setup);
        let place_angle = m.seat_angle(m.current);
        Session {
            setup,
            m,
            map,
            place_angle,
            bot: None,
            steps_per_tick: 2,
            paused: false,
            bot_min_think: 0.8,
            bot_budget_ms: 5.0,
            events: Vec::new(),
            generation: 0,
            shots: Vec::new(),
        }
    }

    pub fn human_to_aim(&self) -> bool {
        self.m.phase == Phase::Aim && self.local_turn()
    }

    /// Whether the seat to play is a person on this device (seat 0; either seat in pass and play).
    pub fn local_turn(&self) -> bool {
        self.m.current == HUMAN || (self.setup.hotseat && self.m.current == BOT)
    }

    pub fn can_place(&self) -> bool {
        self.human_to_aim() && self.m.first_shot_of_turn
    }

    /// The person's shot as the input would send it.
    pub fn human_shot(&self, aim_angle: f64, power: f64) -> Shot {
        Shot { place_angle: self.place_angle, aim_angle, power, spin: 0.0 }
    }
}

pub struct SessionPlugin {
    pub setup: MatchSetup,
}

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Session::new(self.setup.clone()))
            .insert_resource(Time::<Fixed>::from_hz(TICK_HZ))
            .add_message::<ShotIntent>()
            .add_message::<Restart>()
            .add_systems(FixedUpdate, step_sim)
            .add_systems(PreUpdate, (restart, collect_events, hotseat_seat).chain())
            .add_systems(Update, (bot_think, apply_shots).chain().in_set(SessionSet));
    }
}

/// Systems that may start a shot; the view and HUD run after them.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SessionSet;

fn restart(mut msgs: MessageReader<Restart>, mut s: ResMut<Session>) {
    if msgs.read().last().is_none() {
        return;
    }
    let mut setup = s.setup.clone();
    setup.seed = (setup.seed + 1) % ringer_core::maps::CODE_SEEDS; // the next map, still shareable by code
    let generation = s.generation + 1;
    let (steps, budget, think) = (s.steps_per_tick, s.bot_budget_ms, s.bot_min_think);
    *s = Session::new(setup);
    s.generation = generation;
    s.steps_per_tick = steps;
    s.bot_budget_ms = budget;
    s.bot_min_think = think;
}

/// Pass and play hands the device to whoever is up: the controls, coach, rumble and prompts all
/// follow `PlayContext::local_seat`. Offline matches otherwise play seat 0.
fn hotseat_seat(s: Res<Session>, ctx: Option<ResMut<crate::platform::PlayContext>>) {
    let Some(mut ctx) = ctx else { return };
    if ctx.online {
        return;
    }
    let want = if s.setup.hotseat { s.m.current } else { HUMAN };
    if ctx.local_seat != want {
        ctx.local_seat = want;
    }
}

fn collect_events(mut s: ResMut<Session>) {
    let ev = s.m.drain_events();
    for e in &ev {
        if let MatchEvent::TurnStart { player } = e {
            let a = s.m.seat_angle(*player);
            s.place_angle = a;
        }
    }
    s.events = ev;
}

/// The fixed 60 Hz replay of the in-flight shot.
fn step_sim(mut s: ResMut<Session>) {
    if s.paused || s.m.phase != Phase::Rolling {
        return;
    }
    for _ in 0..s.steps_per_tick {
        if s.m.phase != Phase::Rolling {
            break;
        }
        s.m.step();
    }
}

/// The bot thinks a slice per frame (no threads on the web): BOT_SLICE physics steps of an
/// imagined shot at a time until the frame's budget is spent (a whole imagined shot was the
/// ~150 ms web hitch). The slicing never changes the shot it picks.
fn bot_think(mut s: ResMut<Session>, time: Res<Time>, mut out: MessageWriter<ShotIntent>) {
    let s = &mut *s;
    if s.m.phase != Phase::Aim || s.m.current != BOT || s.setup.hotseat {
        s.bot = None;
        return;
    }
    // A paused match (pause menu, a screen over it) does not think either.
    if s.paused {
        return;
    }
    let now = time.elapsed_secs_f64();
    if s.bot.is_none() {
        let planner = new_planner(&s.m, s.setup.profile());
        s.bot = Some(BotThink { planner, started: now, shot: None, imagined: 0, worst_ms: 0.0 });
    }
    let budget = s.bot_budget_ms;
    let min_think = s.bot_min_think;
    let think = s.bot.as_mut().unwrap();
    if think.shot.is_none() {
        let t0 = crate::now_ms();
        loop {
            think.imagined += 1;
            let t1 = crate::now_ms();
            let got = think.planner.think_steps(BOT_SLICE);
            think.worst_ms = think.worst_ms.max(crate::now_ms() - t1);
            if let Some(shot) = got {
                think.shot = Some(shot);
                info!("ringer: bot thought {} slices, longest {:.1} ms", think.imagined, think.worst_ms);
                break;
            }
            if crate::now_ms() - t0 >= budget {
                break;
            }
        }
    }
    if let Some(shot) = think.shot {
        // Knuckle down where the bot chose while it "thinks".
        if s.m.first_shot_of_turn {
            s.place_angle = shot.place_angle;
        }
        if now - think.started >= min_think {
            out.write(ShotIntent { seat: BOT, shot });
        }
    }
}

fn apply_shots(mut msgs: MessageReader<ShotIntent>, mut s: ResMut<Session>) {
    for i in msgs.read() {
        if i.seat != s.m.current || s.m.phase != Phase::Aim {
            continue;
        }
        if s.m.shoot(&i.shot) {
            let q = s.m.last_shot.expect("shot taken");
            s.shots.push((i.seat, q));
            s.bot = None;
            info!("ringer: shot {} seat {} place {:.4} aim {:.4} power {:.4} spin {:.4}", s.shots.len(), i.seat, q.place_angle, q.aim_angle, q.power, q.spin);
        }
    }
}

/// Play the same shots through ringer-core directly, with nothing of the game in between.
pub fn replay_direct(setup: &MatchSetup, shots: &[(usize, Shot)]) -> Match {
    let (mut m, _) = build_match(setup);
    for (seat, shot) in shots {
        assert_eq!(*seat, m.current, "shot from the wrong seat");
        assert!(m.shoot(shot), "illegal shot in replay");
        m.finish_shot();
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_and_play_hands_both_seats_to_people() {
        let setup = MatchSetup { hotseat: true, ..default() };
        let mut s = Session::new(setup.clone());
        assert!(s.m.config.players.iter().all(|p| p.kind == PlayerKind::Human));
        assert_eq!(s.m.config.players[1].marble, setup.bot_marble);
        // Play until seat 1 is up: it is a local turn too, so the person there can shoot.
        let mut shots = Vec::new();
        for _ in 0..40 {
            if s.m.phase == Phase::GameOver {
                break;
            }
            assert!(s.human_to_aim(), "seat {} should be a local turn", s.m.current);
            let shot = autopilot_shot(&s.m);
            let seat = s.m.current;
            assert!(s.m.shoot(&shot));
            s.m.finish_shot();
            shots.push((seat, shot));
        }
        assert!(shots.iter().any(|(seat, _)| *seat == BOT), "seat 1 never played");
        // And the same shots replay to the same result.
        let again = replay_direct(&setup, &shots);
        assert_eq!(again.scores, s.m.scores);
    }

    #[test]
    fn against_a_bot_only_seat_zero_is_local() {
        let s = Session::new(MatchSetup::default());
        assert_eq!(s.m.config.players[1].kind, PlayerKind::Bot);
        assert!(s.m.current != BOT || !s.local_turn());
    }
}
