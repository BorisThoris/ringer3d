//! The race itself, with nothing drawn: ringer-core's sim on a fixed 60 Hz tick fed one input a
//! tick (live controls, a bot, or a recorded log), the input log it records, the ghosts, splits,
//! countdown, the finish (verified, priced, saved) and the messages other systems listen to.
//! Runs under `MinimalPlugins`, so the headless test drives exactly this.

use std::sync::{Arc, OnceLock};

use bevy::prelude::*;
use ringer_core::race::{
    self, BoardEntry, Driver as BotDriver, Event, Input, InputLog, PROFILES, Splits, State, record, rival_for, split, track,
    verify,
};

use super::store::{BestRun, RaceSaves, RivalGhost};

/// One sim tick, seconds.
pub const DT: f64 = race::sim::DT;
/// Most sim ticks run in one frame (a long hitch drops time rather than spiral).
pub const MAX_STEPS: u32 = 6;

/// Where a run's inputs come from, one per tick.
#[derive(Clone, Debug, PartialEq)]
pub enum Driver {
    /// The person: keyboard, gamepad, touch ([`LiveControls`]).
    Live,
    /// A recorded log, played back tick for tick (a replay; the headless test).
    Log(Arc<InputLog>),
    /// ringer-core's bot (`race::bot`): the autoplay.
    Bot { line: f64, shortcuts: bool, stars: bool },
}

/// How to start a run.
#[derive(Clone, Debug)]
pub struct RaceSetup {
    /// The racer's marble id (`premium::look_for`).
    pub marble: String,
    pub driver: Driver,
    /// Seconds of 3-2-1 before the clock starts (outside the sim: it never changes a result).
    pub countdown: f64,
    /// Race your best run's ghost (and take splits against it).
    pub best_ghost: bool,
    /// A rival ghost: `Some` uses that, `None` asks the store, then picks a built-in bot rival.
    pub rival: Option<RivalGhost>,
    /// No rival ghost at all.
    pub no_rival: bool,
}

impl Default for RaceSetup {
    fn default() -> Self {
        RaceSetup { marble: "ember".into(), driver: Driver::Live, countdown: 3.0, best_ghost: true, rival: None, no_rival: false }
    }
}

/// Start (or restart) a race. Another screen sends this to open race mode.
#[derive(Message, Clone, Debug)]
pub struct EnterRace(pub RaceSetup);

/// Run the same race again (the results card's button).
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct RaceAgain;

/// Leave race mode: everything it spawned goes; [`RaceLeft`] tells the host to show its menu.
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct LeaveRace;

#[derive(Message, Clone, Copy, Debug, Default)]
pub struct RaceLeft;

/// The marble hit a barrier hard (wall `Event::Bump` at [`IMPACT_MIN_SPEED`] or more into it):
/// for cosmetic trackside props (breakables) to react. Presentation only; nothing reads it back
/// into the sim.
#[derive(Message, Clone, Copy, Debug)]
pub struct RaceImpact {
    pub course_version: u32,
    pub tick: u32,
    /// Where the marble met the barrier (world, on the wall's inner face at marble height).
    pub pos: Vec3,
    /// Out of the wall, into the track.
    pub normal: Vec3,
    /// The marble's speed into the wall (studs/s) before the bounce.
    pub speed: f32,
    /// Impulse on a unit-mass marble: speed x (1 + WALL_BOUNCE).
    pub impulse: f32,
}

/// Wall hits slower than this (studs/s into the wall) are rubbing, not impacts.
pub const IMPACT_MIN_SPEED: f32 = 8.0;

/// A run reached the finish (sent once per run): what a leaderboard submits. The log replays to
/// exactly this run (`race::verify` checks it), so a server can re-verify it.
#[derive(Message, Clone, Debug)]
pub struct RaceFinished {
    pub course_version: u32,
    /// Seconds.
    pub time: f64,
    pub finish_tick: u32,
    pub stars: u32,
    pub star_total: u32,
    /// "Gold", "Silver", "Bronze" or none.
    pub medal: Option<&'static str>,
    pub coins: u32,
    /// Today's share cut the coins (past the day's full-pay finishes).
    pub reduced: bool,
    pub respawns: u32,
    pub new_best: bool,
    pub log: Arc<InputLog>,
    /// A rival ghost ran and had not finished when this run did (ghosts step in lockstep).
    pub beat_rival: bool,
}

/// What the person is pressing this frame (devices write it; the tick reads it).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct LiveControls {
    /// -1 left .. 1 right.
    pub steer: f32,
    /// > 0 push, < 0 brake.
    pub throttle: f32,
    /// Jump held.
    pub jump: bool,
    /// Pressed this frame (latched until a tick takes them, so a tap between ticks counts).
    pub jump_pressed: bool,
    pub respawn_pressed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RacePhase {
    Countdown,
    Racing,
    Finished,
}

/// A ghost: its own sim fed its logged inputs (exactly the run it recorded).
pub struct Ghost {
    pub name: String,
    pub marble: String,
    pub best: bool,
    pub p: LogPlayer,
    pub prev: Vec3,
    pub cur: Vec3,
    pub offset: Vec3,
}

/// [`race::Player`] with its log owned (so it can live in a resource). Steps identically.
#[derive(Clone, Debug)]
pub struct LogPlayer {
    pub st: State,
    log: Arc<InputLog>,
    i: usize,
    cur: Input,
}

impl LogPlayer {
    pub fn new(log: Arc<InputLog>) -> Self {
        LogPlayer { st: State::new(), log, i: 0, cur: Input::default() }
    }
    /// This tick's input from the log (and advance the cursor), as `race::Player::step` reads it.
    pub fn input(&mut self) -> Input {
        if let Some(e) = self.log.get(self.i) {
            if e.tick == self.st.tick {
                self.cur = Input { steer: e.steer, throttle: e.throttle, jump: e.jump, respawn: e.respawn };
                self.i += 1;
            }
        }
        let now = self.cur;
        self.cur.respawn = false;
        now
    }
    pub fn step(&mut self) {
        let i = self.input();
        self.st.advance(&i);
    }
}

/// The result shown on the card.
#[derive(Clone, Debug)]
pub struct RaceResult {
    pub time: f64,
    pub medal: Option<&'static str>,
    pub coins: u32,
    pub reduced: bool,
    pub stars: u32,
    pub star_total: u32,
    pub new_best: bool,
    /// Your best before this run.
    pub prev_best: Option<f64>,
    pub finish_split: Option<f64>,
}

/// A split just shown (checkpoint or finish).
#[derive(Clone, Debug)]
pub struct SplitShown {
    pub label: String,
    /// Time at the gate, seconds.
    pub at: f64,
    /// Against your best: negative = ahead.
    pub delta: Option<f64>,
    pub when: f64,
}

/// The run in progress. Present while race mode is open.
#[derive(Resource)]
pub struct RaceRun {
    pub setup: RaceSetup,
    pub phase: RacePhase,
    pub st: State,
    pub log: InputLog,
    /// Bumped on every (re)start: the view resets its per-run entities.
    pub generation: u32,
    /// Seconds left of the countdown.
    pub countdown_left: f64,
    /// Wall seconds since the run (countdown included) began; frozen while paused.
    pub clock: f64,
    acc: f64,
    /// Marble centre before and after the last tick (track-origin space, studs), and a visual
    /// offset that hides the few-stud snap of a branch switch, eased away.
    pub prev: Vec3,
    pub cur: Vec3,
    pub offset: Vec3,
    pub ghosts: Vec<Ghost>,
    pub splits: Option<Splits>,
    pub best: Option<BestRun>,
    /// Sim events of this frame's ticks (for the view, HUD and sounds).
    pub events: Vec<Event>,
    /// Ticks run this frame.
    pub ticks_this_frame: u32,
    /// Hold the sim (screenshots): never changes a result.
    pub paused: bool,
    pub last_split: Option<SplitShown>,
    pub result: Option<RaceResult>,
    log_cursor: Option<LogPlayer>,
    jump_latch: bool,
    respawn_latch: bool,
}

impl RaceRun {
    /// The interpolation factor between the last two ticks.
    pub fn alpha(&self) -> f32 {
        if self.phase == RacePhase::Racing { (self.acc / DT).clamp(0.0, 1.0) as f32 } else { 1.0 }
    }
    /// The marble's centre to draw this frame.
    pub fn render_pos(&self) -> Vec3 {
        self.prev.lerp(self.cur, self.alpha()) + self.offset
    }
    /// Race clock, seconds (0 in the countdown, the finish time once over).
    pub fn race_time(&self) -> f64 {
        match self.phase {
            RacePhase::Countdown => 0.0,
            RacePhase::Racing => self.st.tick as f64 * DT,
            RacePhase::Finished => self.st.finish_time(),
        }
    }
}

fn v3(p: [f64; 3]) -> Vec3 {
    Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32)
}

/// The built-in board: bot drivers of ringer-core's playthrough profiles, each one run once
/// (fastest first). Rivals come from here when storage has none.
pub fn bot_board() -> &'static [(BoardEntry, String, Arc<InputLog>)] {
    static BOARD: OnceLock<Vec<(BoardEntry, String, Arc<InputLog>)>> = OnceLock::new();
    BOARD.get_or_init(|| {
        let picks = [("expert", "Ace", "nova"), ("risk-taker", "Zip", "comet"), ("good", "Pip", "lavalamp"), ("average", "Moss", "ember")];
        let mut out = Vec::new();
        for (k, (prof, name, marble)) in picks.iter().enumerate() {
            let Some(p) = PROFILES.iter().find(|p| p.name == *prof) else { continue };
            let mut d = BotDriver::new(*p, 1);
            let mut st = State::new();
            let mut log = InputLog::new();
            while !st.finished && st.tick < race::bot::BOT_MAX_TICKS {
                let i = record(&mut log, st.tick, &d.input(&st));
                st.advance(&i);
            }
            if st.finished {
                out.push((BoardEntry { user_id: 1000 + k as u64, name: name.to_string(), time: st.finish_time() }, marble.to_string(), Arc::new(log)));
            }
        }
        out.sort_by(|a, b| a.0.time.total_cmp(&b.0.time));
        out
    })
}

/// The rival for a racer whose best is `best` (`verify::rival_for` over the bot board).
pub fn builtin_rival(best: Option<f64>) -> Option<RivalGhost> {
    let board = bot_board();
    let top: Vec<BoardEntry> = board.iter().map(|b| b.0.clone()).collect();
    let pick = rival_for(&top, 0, best)?;
    let (e, marble, log) = board.iter().find(|b| b.0.user_id == pick.user_id)?;
    Some(RivalGhost { name: e.name.clone(), marble: marble.clone(), time: e.time, log: log.clone() })
}

fn new_run(setup: RaceSetup, generation: u32, saves: &RaceSaves) -> RaceRun {
    let st = State::new();
    let start = v3(st.position());
    let best = saves.0.best(track::VERSION);
    let mut ghosts = Vec::new();
    let mut splits = None;
    if setup.best_ghost {
        if let Some(b) = &best {
            splits = Some(Splits::of(&b.log));
            ghosts.push(Ghost { name: "YOUR BEST".into(), marble: setup.marble.clone(), best: true, p: LogPlayer::new(b.log.clone()), prev: start, cur: start, offset: Vec3::ZERO });
        }
    }
    if !setup.no_rival {
        let rival = setup.rival.clone().or_else(|| saves.0.rival(track::VERSION)).or_else(|| builtin_rival(best.as_ref().map(|b| b.time)));
        if let Some(r) = rival {
            // No best yet: the splits are against the rival.
            if splits.is_none() {
                splits = Some(Splits::of(&r.log));
            }
            ghosts.push(Ghost { name: r.name.to_uppercase(), marble: r.marble.clone(), best: false, p: LogPlayer::new(r.log.clone()), prev: start, cur: start, offset: Vec3::ZERO });
        }
    }
    let log_cursor = match &setup.driver {
        Driver::Log(l) => Some(LogPlayer::new(l.clone())),
        _ => None,
    };
    let countdown = setup.countdown.max(0.0);
    RaceRun {
        phase: if countdown > 0.0 { RacePhase::Countdown } else { RacePhase::Racing },
        countdown_left: countdown,
        setup,
        st,
        log: InputLog::new(),
        generation,
        clock: 0.0,
        acc: 0.0,
        prev: start,
        cur: start,
        offset: Vec3::ZERO,
        ghosts,
        splits,
        best,
        events: Vec::new(),
        ticks_this_frame: 0,
        paused: false,
        last_split: None,
        result: None,
        log_cursor,
        jump_latch: false,
        respawn_latch: false,
    }
}

/// The race's systems, in order: start/leave, read devices (view plugin), tick, then the view.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub enum RaceSet {
    Control,
    Input,
    Tick,
    View,
}

/// The race without anything drawn (sim, ghosts, splits, store, messages).
pub struct RaceCorePlugin;

impl Plugin for RaceCorePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<RaceSaves>() {
            app.insert_resource(RaceSaves::default());
        }
        app.init_resource::<LiveControls>()
            .add_message::<EnterRace>()
            .add_message::<RaceAgain>()
            .add_message::<LeaveRace>()
            .add_message::<RaceLeft>()
            .add_message::<RaceFinished>()
            .add_message::<RaceImpact>()
            .configure_sets(Update, (RaceSet::Control, RaceSet::Input, RaceSet::Tick, RaceSet::View).chain())
            .add_systems(Update, control.in_set(RaceSet::Control))
            .add_systems(Update, tick.in_set(RaceSet::Tick));
    }
}

/// A retry's countdown, seconds: one "go" beat instead of the full count (players asked other
/// racers for no forced countdown before a retry).
pub const RETRY_COUNTDOWN: f64 = 1.0;

/// The setup for "Race again": the same race, with the countdown cut to [`RETRY_COUNTDOWN`].
pub fn retry_setup(s: &RaceSetup) -> RaceSetup {
    RaceSetup { countdown: s.countdown.min(RETRY_COUNTDOWN), ..s.clone() }
}

#[cfg(test)]
mod retry_tests {
    use super::*;

    #[test]
    fn retry_cuts_the_countdown_only() {
        let first = RaceSetup::default();
        assert_eq!(first.countdown, 3.0);
        let again = retry_setup(&first);
        assert_eq!(again.countdown, RETRY_COUNTDOWN);
        assert_eq!(again.marble, first.marble);
        assert_eq!(retry_setup(&RaceSetup { countdown: 0.0, ..first }).countdown, 0.0);
    }
}

/// Open race mode from a `&mut World` (a menu's button handler, a test).
pub fn enter_race(world: &mut World, setup: RaceSetup) {
    world.write_message(EnterRace(setup));
}

#[allow(clippy::too_many_arguments)]
fn control(
    mut commands: Commands,
    mut enter: MessageReader<EnterRace>,
    mut again: MessageReader<RaceAgain>,
    mut leave: MessageReader<LeaveRace>,
    mut left: MessageWriter<RaceLeft>,
    run: Option<ResMut<RaceRun>>,
    saves: Res<RaceSaves>,
    mut gen_counter: Local<u32>,
) {
    let entered = enter.read().last().cloned();
    let again = again.read().last().is_some();
    if leave.read().last().is_some() {
        if run.is_some() {
            commands.remove_resource::<RaceRun>();
            left.write(RaceLeft);
            info!("ringer: race left");
        }
        return;
    }
    let setup = match (entered, &run) {
        (Some(EnterRace(s)), _) => s,
        (None, Some(r)) if again => retry_setup(&r.setup),
        _ => return,
    };
    *gen_counter += 1;
    info!("ringer: race start {} (generation {}, driver {:?})", setup.marble, *gen_counter, match &setup.driver {
        Driver::Live => "live".to_string(),
        Driver::Log(l) => format!("log of {}", l.len()),
        Driver::Bot { line, shortcuts, stars } => format!("bot line {line} shortcuts {shortcuts} stars {stars}"),
    });
    let fresh = new_run(setup, *gen_counter, &saves);
    match run {
        Some(mut r) => *r = fresh,
        None => commands.insert_resource(fresh),
    }
}

#[allow(clippy::too_many_arguments)]
fn tick(
    run: Option<ResMut<RaceRun>>,
    time: Res<Time>,
    mut live: ResMut<LiveControls>,
    mut saves: ResMut<RaceSaves>,
    mut finished: MessageWriter<RaceFinished>,
    mut impacts: MessageWriter<RaceImpact>,
) {
    let Some(mut run) = run else { return };
    let run = &mut *run;
    run.events.clear();
    run.ticks_this_frame = 0;
    // Latch this frame's presses until a tick takes them.
    run.jump_latch |= live.jump_pressed;
    run.respawn_latch |= live.respawn_pressed;
    live.jump_pressed = false;
    live.respawn_pressed = false;
    if run.paused {
        return;
    }
    let dt = time.delta_secs_f64().min(0.25);
    run.clock += dt;
    // The branch-switch offsets ease away in about a quarter second.
    let k = (-(dt as f32) * 12.0).exp();
    run.offset *= k;
    for g in &mut run.ghosts {
        g.offset *= k;
    }
    match run.phase {
        RacePhase::Countdown => {
            run.countdown_left -= dt;
            if run.countdown_left <= 0.0 {
                run.countdown_left = 0.0;
                run.phase = RacePhase::Racing;
                run.acc = 0.0;
                info!("ringer: race GO");
            }
            return;
        }
        RacePhase::Finished => {
            // Ghosts still racing roll on to their own finish.
            run.acc += dt.min(0.1);
            while run.acc >= DT {
                run.acc -= DT;
                step_ghosts(run);
            }
            return;
        }
        RacePhase::Racing => {}
    }
    run.acc += dt.min(0.1);
    let mut steps = 0;
    while run.acc >= DT && steps < MAX_STEPS && run.phase == RacePhase::Racing {
        run.acc -= DT;
        steps += 1;
        one_tick(run, &live, &mut saves, &mut finished, &mut impacts);
    }
    if steps == MAX_STEPS {
        run.acc = run.acc.min(DT);
    }
}

/// The input for this tick from the run's driver.
fn driver_input(run: &mut RaceRun, live: &LiveControls) -> Input {
    match &run.setup.driver {
        Driver::Live => {
            let jump = live.jump || run.jump_latch;
            let respawn = run.respawn_latch;
            run.jump_latch = false;
            run.respawn_latch = false;
            Input { steer: live.steer.clamp(-1.0, 1.0) as f64, throttle: live.throttle as f64, jump, respawn }
        }
        Driver::Log(_) => {
            let c = run.log_cursor.as_mut().expect("a log driver has a cursor");
            // The cursor's own state isn't stepped: it only needs the tick, which is the run's.
            c.st.tick = run.st.tick;
            c.input()
        }
        Driver::Bot { line, shortcuts, stars } => race::bot(&run.st, *line, *shortcuts, *stars),
    }
}

fn step_ghosts(run: &mut RaceRun) {
    for g in &mut run.ghosts {
        if g.p.st.finished {
            continue;
        }
        let p0 = g.cur;
        let vel = g.cur - g.prev;
        g.prev = g.cur;
        g.p.step();
        g.cur = v3(g.p.st.position());
        smooth(&g.p.st.events, p0, vel, &mut g.prev, g.cur, &mut g.offset);
    }
}

/// A branch switch moves the marble a few studs in one tick: keep the drawn marble where it
/// was heading and ease the difference away. A respawn is a real jump: no smoothing.
fn smooth(events: &[Event], p0: Vec3, vel: Vec3, prev: &mut Vec3, cur: Vec3, offset: &mut Vec3) {
    if events.contains(&Event::Respawn) {
        *prev = cur;
        *offset = Vec3::ZERO;
    } else if events.iter().any(|e| matches!(e, Event::Path(_))) {
        let predicted = p0 + vel;
        *offset += predicted - cur;
        *prev = cur - vel;
    }
}

fn one_tick(
    run: &mut RaceRun,
    live: &LiveControls,
    saves: &mut RaceSaves,
    finished: &mut MessageWriter<RaceFinished>,
    impacts: &mut MessageWriter<RaceImpact>,
) {
    let raw = driver_input(run, live);
    let q = record(&mut run.log, run.st.tick, &raw);
    let p0 = run.cur;
    let vel = run.cur - run.prev;
    run.prev = run.cur;
    run.st.advance(&q);
    run.cur = v3(run.st.position());
    run.ticks_this_frame += 1;
    let events = run.st.events.clone();
    let (mut prev, mut offset) = (run.prev, run.offset);
    smooth(&events, p0, vel, &mut prev, run.cur, &mut offset);
    run.prev = prev;
    run.offset = offset;
    step_ghosts(run);
    for e in &events {
        match e {
            Event::Checkpoint => {
                let at = run.st.tick as f64 * DT;
                let delta = run.splits.as_ref().and_then(|s| split(s.checkpoints[run.st.checkpoint], run.st.tick));
                run.last_split = Some(SplitShown { label: format!("CHECKPOINT {}", run.st.checkpoint), at, delta, when: run.clock });
                info!("ringer: checkpoint {} at {:.2}s split {:?}", run.st.checkpoint, at, delta.map(|d| (d * 100.0).round() / 100.0));
            }
            Event::Finish => finish(run, saves, finished),
            Event::Bump => {
                if let Some(hit) = impact(&run.st) {
                    impacts.write(hit);
                }
            }
            _ => {}
        }
    }
    run.events.extend(events);
}

/// The wall hit in the last step, if it was hard enough: the bounce left `vu = -vu_in x
/// WALL_BOUNCE`, so the speed into the wall is recovered exactly from the state.
pub fn impact(st: &State) -> Option<RaceImpact> {
    let speed = (st.vu.abs() / race::sim::WALL_BOUNCE) as f32;
    if speed < IMPACT_MIN_SPEED {
        return None;
    }
    let f = race::Course::get().path(st.path).frame(st.s);
    let side = st.u.signum();
    let pos = v3(f.world(side * f.w / 2.0, race::sim::R));
    let normal = (v3(f.world(0.0, race::sim::R)) - pos).normalize_or_zero();
    Some(RaceImpact { course_version: track::VERSION, tick: st.tick, pos, normal, speed, impulse: speed * (1.0 + race::sim::WALL_BOUNCE as f32) })
}

fn finish(run: &mut RaceRun, saves: &mut RaceSaves, finished: &mut MessageWriter<RaceFinished>) {
    run.phase = RacePhase::Finished;
    let tick = run.st.finish_tick;
    let finish_split = run.splits.as_ref().and_then(|s| split(s.finish, tick));
    run.last_split = Some(SplitShown { label: "FINISH".into(), at: run.st.finish_time(), delta: finish_split, when: run.clock });
    let nth = saves.0.finishes_today() + 1;
    let log = Arc::new(run.log.clone());
    // The server's check, here on the client: replay the log, price the time.
    let (time, medal, coins, reduced, stars, star_total) = match verify(&log, None, nth) {
        Ok(r) => (r.time, r.medal.map(|m| m.name), r.coins, r.reduced, r.stars, r.star_total),
        Err(e) => {
            error!("ringer: race log did not verify: {}", e.message());
            crate::outcome::note_failure("race log did not verify");
            let t = run.st.finish_time();
            (t, None, 0, false, run.st.star_count, run.st.stars.len() as u32)
        }
    };
    if (time - run.st.finish_time()).abs() > 1e-9 {
        error!("ringer: race replay MISMATCH: live {} verified {}", run.st.finish_time(), time);
        crate::outcome::note_failure("race replay MISMATCH");
    }
    saves.0.note_finish();
    let prev_best = run.best.as_ref().map(|b| b.time);
    let new_best = prev_best.is_none_or(|b| time < b);
    if new_best {
        saves.0.save_best(track::VERSION, BestRun { time, finish_tick: tick, stars, log: log.clone() });
    }
    info!(
        "ringer: race finish tick {} time {:.4}s s bits {:#018x} stars {}/{} respawns {} medal {:?} coins {} new best {} log {} entries",
        tick,
        time,
        run.st.s.to_bits(),
        stars,
        star_total,
        run.st.respawns,
        medal,
        coins,
        new_best,
        log.len()
    );
    run.result = Some(RaceResult { time, medal, coins, reduced, stars, star_total, new_best, prev_best, finish_split });
    let beat_rival = run.ghosts.iter().find(|g| !g.best).is_some_and(|g| !g.p.st.finished);
    finished.write(RaceFinished {
        beat_rival,
        course_version: track::VERSION,
        time,
        finish_tick: tick,
        stars,
        star_total,
        medal,
        coins,
        reduced,
        respawns: run.st.respawns,
        new_best,
        log,
    });
}
