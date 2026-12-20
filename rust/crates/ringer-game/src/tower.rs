//! The Tower (story.tsx, App.tsx storyMatch): choose a fighter, climb the ladder of
//! `story::build_tower` (seven challengers on their home fields, then the Black Taw), a versus
//! card before each floor, best-of series on ice and for the Black Taw, the floor's aim-guide
//! cap, coins for a first clear (`progression::tower_floor_pay`), and the ending.
//!
//! What is saved (`save::Progress`, as the TS did): choosing a fighter starts or keeps
//! `run {fighter, stage}`; a won floor moves `run` on (none after the last), raises
//! `best[fighter]`, unlocks the beaten fighter (not the Black Taw) and, on the last floor, adds
//! the fighter to `cleared`; a lost floor saves nothing. The rules of that are the pure
//! [`floor_won`]; the economy's `Economy.progress` is the record when the collection module
//! runs, else the saves directly ([`TowerWriter`]).

use bevy::{ecs::system::SystemParam, prelude::*};
use ringer_core::{
    Phase,
    arenas::arena,
    bot::bot_profile,
    economy::{Wallet, fresh_wallet},
    progression::tower_floor_pay,
    save::{GuideMode, PROGRESS_KEY, Progress, TowerRun, WALLET_KEY},
    story::{FIGHTERS, TowerStage, build_tower, fighter},
};

use crate::persist::{GameSettings, read_record, write_record};
use crate::platform::Saves;
use crate::screens::{Go, MatchKind, Screen, begin_match};
use crate::session::{BOT, HUMAN, MatchSetup, Session};
use crate::ui::{OverlayRoot, UiEvent, UiKit, UiValue, ink};

/// One floor being played: who climbs, which floor, games won so far [you, them].
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TowerGame {
    pub fighter: String,
    pub stage: usize,
    pub series: (u32, u32),
}

/// The match for a floor: your fighter's marble against the floor's, on its field and course.
pub fn stage_setup(me: &str, st: &TowerStage) -> MatchSetup {
    let opp = fighter(st.opponent);
    MatchSetup {
        hotseat: false,
        seed: st.map_seed,
        arena: st.arena,
        difficulty: st.difficulty,
        human_marble: fighter(me).marble.to_string(),
        bot_marble: opp.marble.to_string(),
        bot_profile: bot_profile(st.bot).map(|p| p.id).unwrap_or("casual"),
        bot_name: Some(opp.name.to_string()),
    }
}

/// How a game ended for the Tower.
#[derive(Clone, Debug, PartialEq)]
pub enum FloorOutcome {
    /// A best-of floor goes on.
    NextGame { series: (u32, u32), mine: bool, drawn: bool },
    Won { series: (u32, u32), coins: u32, unlocked: Option<&'static str>, last: bool },
    Lost { series: (u32, u32), drawn: bool },
}

/// Fold one game's winners into the floor (App.tsx results): the series tally, and on a win
/// the progress it saves and the coins it pays. A loss changes nothing.
pub fn floor_won(progress: &mut Progress, g: &TowerGame, winners: &[usize]) -> FloorOutcome {
    let st = build_tower(&g.fighter)[g.stage];
    let need = st.wins;
    let mut tally = g.series;
    let drawn = winners.len() != 1;
    let mine = winners == [HUMAN];
    if !drawn {
        if mine { tally.0 += 1 } else { tally.1 += 1 }
    }
    if need > 1 && tally.0 < need && tally.1 < need {
        return FloorOutcome::NextGame { series: tally, mine, drawn };
    }
    let won = if need > 1 { tally.0 >= need } else { mine };
    if !won {
        return FloorOutcome::Lost { series: tally, drawn };
    }
    let next = g.stage + 1;
    let last = g.stage == 7;
    // Pays the first time this fighter clears the floor (before `best` records it).
    let best = progress.best.get(&g.fighter).copied().unwrap_or(0);
    let coins = tower_floor_pay(g.stage, best);
    progress.run = if last { None } else { Some(TowerRun { fighter: g.fighter.clone(), stage: next }) };
    progress.best.insert(g.fighter.clone(), best.max(next));
    let unlocked = (st.opponent != "obsidian" && !progress.unlocked.iter().any(|u| u == st.opponent)).then_some(st.opponent);
    if let Some(u) = unlocked {
        progress.unlocked.push(u.to_string());
    }
    if last && !progress.cleared.contains(&g.fighter) {
        progress.cleared.push(g.fighter.clone());
    }
    FloorOutcome::Won { series: tally, coins, unlocked, last }
}

/// The Tower's view of the progress save (refreshed from the economy on each Tower screen).
#[derive(Resource, Clone, Debug, Default)]
pub struct TowerRecords {
    pub progress: Progress,
}

/// The marbles the player holds: the eight named shooters (TS PLAYABLE_MARBLES), then the
/// collection, newest first.
#[derive(Resource, Clone, Debug, Default)]
pub struct Held(pub Vec<String>);

pub const PLAYABLE: [&str; 8] = ["ember", "tide", "pip", "jade", "volt", "rime", "ironside", "nova"];

impl Held {
    pub fn from_wallet(w: &Wallet) -> Held {
        let mut out: Vec<String> = PLAYABLE.iter().map(|s| s.to_string()).collect();
        for id in w.owned.iter().rev().map(|o| o.id.clone()).chain(w.named.clone().unwrap_or_default()) {
            if !out.contains(&id) {
                out.push(id);
            }
        }
        Held(out)
    }
    pub fn looks(&self) -> Vec<String> {
        if self.0.is_empty() { PLAYABLE.iter().map(|s| s.to_string()).collect() } else { self.0.clone() }
    }
    /// `want` if it is held, else Ember.
    pub fn pick(&self, want: &str) -> String {
        if self.looks().iter().any(|m| m == want) { want.to_string() } else { "ember".into() }
    }
}

/// Reads and writes the Tower's records: through the economy when it runs, else the saves.
#[derive(SystemParam)]
pub struct TowerWriter<'w> {
    pub records: ResMut<'w, TowerRecords>,
    pub held: ResMut<'w, Held>,
    pub saves: ResMut<'w, Saves>,
    pub eco: Option<ResMut<'w, crate::collection::Economy>>,
}

impl TowerWriter<'_> {
    /// Pull the latest records (the economy may have changed them).
    pub fn refresh(&mut self) {
        let (progress, wallet) = match &self.eco {
            Some(e) => (e.progress.clone(), e.wallet.clone()),
            None => (read_record::<Progress>(&self.saves, PROGRESS_KEY), self.wallet_from_saves()),
        };
        self.records.progress = progress;
        *self.held = Held::from_wallet(&wallet);
    }
    fn wallet_from_saves(&self) -> Wallet {
        if self.saves.read(WALLET_KEY).is_some() { read_record(&self.saves, WALLET_KEY) } else { fresh_wallet() }
    }
    /// Save the records, paying `coins` into the wallet.
    pub fn commit(&mut self, coins: u32) {
        let p = self.records.progress.clone();
        let wallet = match self.eco.as_mut() {
            Some(e) => {
                e.progress.run = p.run.clone();
                e.progress.best = p.best.clone();
                e.progress.unlocked = p.unlocked.clone();
                e.progress.cleared = p.cleared.clone();
                e.wallet.coins += coins as u64;
                e.version += 1;
                write_record(&mut self.saves, PROGRESS_KEY, &e.progress);
                e.wallet.clone()
            }
            None => {
                let mut on_disk: Progress = read_record(&self.saves, PROGRESS_KEY);
                on_disk.run = p.run;
                on_disk.best = p.best;
                on_disk.unlocked = p.unlocked;
                on_disk.cleared = p.cleared;
                write_record(&mut self.saves, PROGRESS_KEY, &on_disk);
                let mut w = self.wallet_from_saves();
                w.coins += coins as u64;
                w
            }
        };
        if coins > 0 {
            write_record(&mut self.saves, WALLET_KEY, &wallet);
        }
    }
    /// Settings' "Reset Tower progress": climb, cleared and unlocked start over.
    pub fn reset(&mut self) {
        let d = Progress::default();
        let p = &mut self.records.progress;
        p.unlocked = d.unlocked;
        p.cleared.clear();
        p.best.clear();
        p.run = None;
        self.commit(0);
    }
}

/// Which fighter is highlighted on the select screen.
#[derive(Resource, Clone, Debug, Default)]
pub struct TowerPick(pub usize);

#[derive(Component)]
struct FighterInfo;
/// The select screen's big marble (follows the pick; a mystery marble while locked).
#[derive(Component)]
struct FighterIcon;
/// The select screen's climb button (its label follows the pick).
#[derive(Component)]
struct ClimbButton;

pub struct TowerPlugin;

impl Plugin for TowerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TowerRecords>()
            .init_resource::<Held>()
            .init_resource::<TowerPick>()
            .add_systems(Startup, |mut w: TowerWriter| w.refresh())
            .add_systems(OnEnter(Screen::Home), |mut w: TowerWriter| w.refresh())
            .add_systems(OnEnter(Screen::Play), |mut w: TowerWriter| w.refresh())
            .add_systems(OnEnter(Screen::TowerSelect), (|mut w: TowerWriter| w.refresh(), build_select).chain())
            .add_systems(OnEnter(Screen::Tower), (|mut w: TowerWriter| w.refresh(), ladder_backdrop, build_ladder).chain())
            .add_systems(OnEnter(Screen::Versus), build_versus)
            .add_systems(OnEnter(Screen::Ending), build_ending)
            .add_systems(Update, react)
            .add_systems(Update, result.run_if(in_state(Screen::Match)));
    }
}

/// Fighters you can climb as (everyone but the Black Taw).
fn climbers() -> Vec<&'static ringer_core::story::Fighter> {
    FIGHTERS.iter().filter(|f| f.id != "obsidian").collect()
}

fn guide_words(g: GuideMode) -> &'static str {
    match g {
        GuideMode::Full => "full aim guide",
        GuideMode::Short => "short aim guide",
        GuideMode::Off => "no aim guide",
    }
}

/// "{Arena} · {Bot} · {diff} map · {guide}[ · best of N]" (story.tsx).
pub fn floor_line(st: &TowerStage) -> String {
    let mut s = format!("{} · {} · {} map · {}", arena(st.arena).name, bot_profile(st.bot).map(|p| p.label).unwrap_or(st.bot), st.difficulty.id(), guide_words(st.guide));
    if st.wins > 1 {
        s += &format!(" · best of {}", st.wins * 2 - 1);
    }
    s
}

fn select_line(p: &Progress, i: usize) -> String {
    let f = climbers()[i];
    let locked = !p.unlocked.iter().any(|u| u == f.id);
    if locked {
        "???  ·  Beat them in the Tower to unlock".into()
    } else {
        let cleared = if p.cleared.iter().any(|c| c == f.id) { "  ·  Cleared" } else { "" };
        format!("{}{}\n{}", f.title, cleared, f.bio)
    }
}

fn select_icon(p: &Progress, i: usize) -> &'static str {
    let f = climbers()[i];
    if p.unlocked.iter().any(|u| u == f.id) { f.marble } else { "mib" }
}

fn build_select(mut ui: UiKit, w: Res<TowerRecords>, mut pick: ResMut<TowerPick>, mut icons: ResMut<crate::screens::home::Icons>, mut images: ResMut<Assets<Image>>) {
    let p = &w.progress;
    let list = climbers();
    // The run's fighter, else the first unlocked one (story.tsx).
    pick.0 = p.run.as_ref().and_then(|r| list.iter().position(|f| f.id == r.fighter)).or_else(|| list.iter().position(|f| p.unlocked.iter().any(|u| u == f.id))).unwrap_or(0);
    let body = ui.screen_root(Screen::TowerSelect, "Choose your marble", true);
    // One card: the marble, a stepper through the fighters, who they are.
    let panel = ui.panel(body);
    ui.commands.entity(panel).insert(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(14.0), align_items: AlignItems::Center, width: Val::Px(560.0), padding: UiRect::new(Val::Px(30.0), Val::Px(30.0), Val::Px(22.0), Val::Px(26.0)), ..default() });
    let icon = icons.marble(select_icon(p, pick.0), &mut images);
    let m = ui.image(panel, icon, 120.0);
    ui.commands.entity(m).insert(FighterIcon);
    let names: Vec<String> = list.iter().map(|f| if p.unlocked.iter().any(|u| u == f.id) { f.name.to_string() } else { format!("{} · locked", f.name) }).collect();
    let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    ui.stepper(panel, "", &refs, pick.0, "tower.pick");
    let info = ui.text(panel, &select_line(p, pick.0), 19.0, false, ink());
    ui.commands.entity(info).insert((FighterInfo, Node { max_width: Val::Px(500.0), min_height: Val::Px(84.0), ..default() }, TextLayout::justify(Justify::Center)));
    let b = ui.button(body, &climb_label(p, pick.0), "tower.climb");
    ui.commands.entity(b).insert(ClimbButton);
}

fn climb_label(p: &Progress, i: usize) -> String {
    let f = climbers()[i];
    match &p.run {
        _ if !p.unlocked.iter().any(|u| u == f.id) => "Locked".into(),
        Some(r) if r.fighter == f.id => format!("Continue · stage {}", r.stage + 1),
        _ => format!("Climb as {}", f.name),
    }
}

/// The field behind the ladder is the next floor's.
fn ladder_backdrop(w: Res<TowerRecords>, mut s: ResMut<Session>) {
    let Some(run) = &w.progress.run else { return };
    let st = build_tower(&run.fighter)[run.stage.min(7)];
    if s.setup.arena != st.arena {
        begin_match(&mut s, stage_setup(&run.fighter, &st));
    }
}

fn build_ladder(mut ui: UiKit, w: Res<TowerRecords>, mut icons: ResMut<crate::screens::home::Icons>, mut images: ResMut<Assets<Image>>) {
    let Some(run) = w.progress.run.clone() else { return };
    let me = fighter(&run.fighter);
    let body = ui.screen_root(Screen::Tower, &format!("{}'s climb", me.name), true);
    let panel = ui.panel(body);
    ui.commands.entity(panel).insert(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(4.0), width: Val::Px(900.0), padding: UiRect::new(Val::Px(26.0), Val::Px(26.0), Val::Px(14.0), Val::Px(18.0)), ..default() });
    let tower = build_tower(&run.fighter);
    // Top floor first, as a tower reads.
    for (i, st) in tower.iter().enumerate().rev() {
        let row = ui.node(panel, Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(12.0), align_items: AlignItems::Center, padding: UiRect::axes(Val::Px(10.0), Val::Px(3.0)), ..default() });
        if i == run.stage {
            ui.commands.entity(row).insert(BackgroundColor(crate::ui::rgb(crate::ui::SUN).with_alpha(0.55)));
        }
        ui.text(row, &format!("{}", i + 1), 24.0, true, ink());
        let opp = fighter(st.opponent);
        // The boss stays a mystery until you are one floor away.
        let hidden = st.opponent == "obsidian" && i > run.stage + 1;
        let icon = icons.marble(if hidden { "mib" } else { opp.marble }, &mut images);
        ui.image(row, icon, 34.0);
        let col = ui.col(row, 0.0);
        ui.text(col, if hidden { "???" } else { opp.name }, 21.0, true, ink());
        // Only the floor you fight next spells out its rules: the rest is a name and a marble.
        if i == run.stage {
            ui.text(col, &floor_line(st), 18.0, false, ink().with_alpha(0.8));
        }
        let pill = if i < run.stage { "Beaten" } else if i == run.stage { "Next" } else { "" };
        if !pill.is_empty() {
            let spacer = ui.node(row, Node { flex_grow: 1.0, ..default() });
            let _ = spacer;
            ui.text(row, pill, 18.0, true, if i < run.stage { crate::ui::rgb(0x14a05c) } else { ink() });
        }
    }
    let row = ui.row(body, 14.0);
    ui.button(row, "Fight", "tower.fight");
}

fn build_versus(mut ui: UiKit, kind: Res<MatchKind>, mut icons: ResMut<crate::screens::home::Icons>, mut images: ResMut<Assets<Image>>) {
    let MatchKind::Tower(g) = &*kind else { return };
    let st = build_tower(&g.fighter)[g.stage];
    let (me, opp) = (fighter(&g.fighter), fighter(st.opponent));
    let body = ui.screen_root(Screen::Versus, "", true);
    let row = ui.row(body, 40.0);
    for (f, left) in [(me, true), (opp, false)] {
        let col = ui.col(row, 6.0);
        ui.commands.entity(col).insert(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(6.0), width: Val::Px(320.0), ..default() });
        let icon = icons.marble(f.marble, &mut images);
        ui.image(col, icon, 150.0);
        ui.title(col, f.name, 52.0);
        ui.title(col, f.title, 22.0);
        if left {
            let vs = ui.title(row, "vs", 64.0);
            let _ = vs;
        }
    }
    let p = ui.panel(body);
    let q = ui.text(p, &format!("\u{201c}{}\u{201d}", opp.intro), 24.0, true, ink());
    ui.commands.entity(q).insert(Node { max_width: Val::Px(760.0), ..default() });
    let line = format!("Stage {} · {}", g.stage + 1, floor_line(&st));
    ui.label(p, &line);
    ui.button(body, "Begin", "tower.begin");
}

fn build_ending(mut ui: UiKit, kind: Res<MatchKind>, mut icons: ResMut<crate::screens::home::Icons>, mut images: ResMut<Assets<Image>>) {
    let MatchKind::Tower(g) = &*kind else { return };
    let f = fighter(&g.fighter);
    let body = ui.screen_root(Screen::Ending, &format!("{} takes the Black Taw", f.name), false);
    let icon = icons.marble("obsidian", &mut images);
    ui.image(body, icon, 140.0);
    let p = ui.panel(body);
    let t = ui.text(p, f.ending, 22.0, false, ink());
    ui.commands.entity(t).insert(Node { max_width: Val::Px(760.0), ..default() });
    ui.button(body, "Back to the menu", "tower.menu");
}

/// Start (or retry) a floor's game.
fn play_floor(s: &mut Session, kind: &mut MatchKind, g: TowerGame, gs: &GameSettings) -> GuideMode {
    let st = build_tower(&g.fighter)[g.stage];
    begin_match(s, stage_setup(&g.fighter, &st));
    let guide = ringer_core::save::cap_guide(gs.s.guide, Some(st.guide));
    info!("ringer: tower {} floor {} vs {} on {:?}, series {:?}, guide {:?}", g.fighter, g.stage + 1, st.opponent, st.arena, g.series, guide);
    *kind = MatchKind::Tower(g);
    guide
}

#[allow(clippy::too_many_arguments)]
fn react(
    mut ev: MessageReader<UiEvent>,
    mut w: TowerWriter,
    mut pick: ResMut<TowerPick>,
    mut kind: ResMut<MatchKind>,
    mut s: ResMut<Session>,
    gs: Res<GameSettings>,
    mut go: MessageWriter<Go>,
    mut info: Query<&mut Text, With<FighterInfo>>,
    mut guide: ResMut<crate::view::GuideCap>,
    state: Res<State<Screen>>,
    mut commands: Commands,
    overlays: Query<Entity, With<OverlayRoot>>,
    (mut icons, mut images, mut big, climb, children, mut texts): (
        ResMut<crate::screens::home::Icons>,
        ResMut<Assets<Image>>,
        Query<&mut ImageNode, With<FighterIcon>>,
        Query<&Children, With<ClimbButton>>,
        Query<&Children>,
        Query<&mut Text, Without<FighterInfo>>,
    ),
) {
    for e in ev.read() {
        match (e.action.as_str(), &e.value) {
            ("tower.pick", UiValue::Choice(i)) => {
                pick.0 = *i;
                let p = &w.records.progress;
                for mut t in &mut info {
                    t.0 = select_line(p, *i);
                }
                for mut img in &mut big {
                    img.image = icons.marble(select_icon(p, *i), &mut images);
                }
                // The button's label is a text under its title node.
                let label = climb_label(p, *i);
                for kids in &climb {
                    for k in kids.iter().flat_map(|k| std::iter::once(k).chain(children.get(k).into_iter().flat_map(|c| c.iter()))) {
                        if let Ok(mut t) = texts.get_mut(k) {
                            t.0 = label.clone();
                        }
                    }
                }
            }
            ("tower.climb", UiValue::Pressed) => {
                let f = climbers()[pick.0];
                if !w.records.progress.unlocked.iter().any(|u| u == f.id) {
                    continue;
                }
                // A fighter with no run (or another fighter's) starts at the bottom.
                if w.records.progress.run.as_ref().is_none_or(|r| r.fighter != f.id) {
                    w.records.progress.run = Some(TowerRun { fighter: f.id.into(), stage: 0 });
                    w.commit(0);
                }
                go.write(Go::Reset(vec![Screen::Tower]));
            }
            ("tower.fight", UiValue::Pressed) => {
                if let Some(r) = &w.records.progress.run {
                    *kind = MatchKind::Tower(TowerGame { fighter: r.fighter.clone(), stage: r.stage, series: (0, 0) });
                    go.write(Go::push(Screen::Versus));
                }
            }
            ("tower.begin", UiValue::Pressed) => {
                if let MatchKind::Tower(g) = kind.clone() {
                    guide.0 = Some(play_floor(&mut s, &mut kind, g, &gs));
                    go.write(Go::replace(Screen::Match));
                }
            }
            ("tower.next_game" | "tower.retry", UiValue::Pressed) => {
                if let MatchKind::Tower(g) = kind.clone() {
                    let g = if e.action == "tower.retry" { TowerGame { series: (0, 0), ..g } } else { g };
                    guide.0 = Some(play_floor(&mut s, &mut kind, g, &gs));
                    for o in &overlays {
                        commands.entity(o).despawn();
                    }
                }
            }
            ("tower.next", UiValue::Pressed) => {
                if let MatchKind::Tower(g) = kind.clone() {
                    *kind = MatchKind::Tower(TowerGame { fighter: g.fighter, stage: g.stage + 1, series: (0, 0) });
                    go.write(Go::Reset(vec![Screen::Tower, Screen::Versus]));
                }
            }
            ("tower.ladder", UiValue::Pressed) => {
                go.write(Go::Reset(vec![Screen::Tower]));
            }
            ("tower.ending", UiValue::Pressed) => {
                go.write(Go::Reset(vec![Screen::Ending]));
            }
            ("tower.menu", UiValue::Pressed) => {
                go.write(Go::home());
            }
            _ => {}
        }
    }
    // Leaving a match clears the floor's guide cap.
    if !matches!(*state.get(), Screen::Match) && guide.0.is_some() && !matches!(*kind, MatchKind::Tower(_)) {
        guide.0 = None;
    }
}

/// The floor's result card (App.tsx storyMatch results), once per game.
#[allow(clippy::too_many_arguments)]
fn result(
    mut ui: UiKit,
    s: Res<Session>,
    mut kind: ResMut<MatchKind>,
    mut w: TowerWriter,
    time: Res<Time>,
    mut done: Local<Option<(u32, f64, bool)>>,
    mut icons: ResMut<crate::screens::home::Icons>,
    mut images: ResMut<Assets<Image>>,
) {
    let MatchKind::Tower(g) = kind.clone() else { return };
    if s.m.phase != Phase::GameOver {
        return;
    }
    let now = time.elapsed_secs_f64();
    match *done {
        Some((gen_, _, _)) if gen_ == s.generation => {}
        _ => *done = Some((s.generation, now, false)),
    }
    let (gen_, at, shown) = done.unwrap();
    if shown || now - at < 1.6 {
        return;
    }
    *done = Some((gen_, at, true));
    let st = build_tower(&g.fighter)[g.stage];
    let opp = fighter(st.opponent);
    let m = &s.m;
    let outcome = floor_won(&mut w.records.progress, &g, &m.winners);
    let best_of = format!("Best of {}", st.wins * 2 - 1);
    let card = ui.overlay(Screen::Match);
    let score = format!("You {} : {} {}", m.scores[HUMAN], m.scores[BOT], opp.name);
    let quote_icon = icons.marble(opp.marble, &mut images);
    let (title, sub, quote, primary, secondary): (String, String, Option<&str>, (&str, &str), (&str, &str)) = match &outcome {
        FloorOutcome::NextGame { series, mine, drawn } => {
            *kind = MatchKind::Tower(TowerGame { series: *series, ..g.clone() });
            (
                if *drawn { "Drawn game".into() } else if *mine { "Game to you".into() } else { format!("Game to {}", opp.name) },
                format!("{best_of} · you {}, {} {}", series.0, opp.name, series.1),
                None,
                ("Next game", "tower.next_game"),
                ("Back to the Tower", "tower.ladder"),
            )
        }
        FloorOutcome::Won { series, coins, unlocked, last } => {
            w.commit(*coins);
            info!("ringer: tower floor {} won, +{} coins, run now {:?}", g.stage + 1, coins, w.records.progress.run);
            let mut parts = Vec::new();
            if st.wins > 1 {
                parts.push(format!("{best_of} · {} to {}", series.0, series.1));
            }
            if *coins > 0 {
                parts.push(format!("Floor {} cleared: +{} coins", g.stage + 1, coins));
            }
            if unlocked.is_some() {
                parts.push(format!("{} can now be chosen in the Tower.", opp.name));
            }
            (
                if *last { "The Black Taw falls".into() } else { format!("{} is beaten", opp.name) },
                parts.join(" · "),
                Some(opp.defeat),
                if *last { ("See the ending", "tower.ending") } else { ("Next challenger", "tower.next") },
                ("Back to the Tower", "tower.ladder"),
            )
        }
        FloorOutcome::Lost { series, drawn } => (
            if st.wins > 1 { format!("{} takes the series", opp.name) } else if *drawn { "Draw \u{2014} try again".into() } else { format!("{} wins", opp.name) },
            if st.wins > 1 { format!("{best_of} · {} to {}", series.0, series.1) } else { String::new() },
            Some(opp.taunt),
            ("Try again", "tower.retry"),
            ("Back to the Tower", "tower.ladder"),
        ),
    };
    let won = matches!(outcome, FloorOutcome::Won { .. }) || matches!(outcome, FloorOutcome::NextGame { mine: true, .. });
    let icon = if won { icons.trophy.clone() } else { icons.crack.clone() };
    ui.image(card, icon, 96.0);
    ui.text(card, &title, 54.0, true, ink());
    if !sub.is_empty() {
        ui.label(card, &sub);
    }
    if let Some(q) = quote {
        let row = ui.row(card, 10.0);
        ui.image(row, quote_icon, 36.0);
        let t = ui.text(row, &format!("{}: \u{201c}{}\u{201d}", opp.name, q), 19.0, false, ink());
        ui.commands.entity(t).insert(Node { max_width: Val::Px(520.0), ..default() });
    }
    ui.label(card, &score);
    let row = ui.row(card, 14.0);
    ui.button(row, primary.0, primary.1);
    ui.button_quiet(row, secondary.0, secondary.1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(stage: usize) -> TowerGame {
        TowerGame { fighter: "ember".into(), stage, series: (0, 0) }
    }

    #[test]
    fn a_won_floor_moves_the_run_pays_once_and_unlocks() {
        let mut p = Progress::default();
        p.run = Some(TowerRun { fighter: "ember".into(), stage: 0 });
        // Floor 1 (pip on the lawn, single game): won.
        assert_eq!(floor_won(&mut p, &game(0), &[HUMAN]), FloorOutcome::Won { series: (1, 0), coins: 60, unlocked: None, last: false });
        assert_eq!(p.run, Some(TowerRun { fighter: "ember".into(), stage: 1 }));
        assert_eq!(p.best["ember"], 1);
        // Clearing it again pays nothing.
        let mut again = p.clone();
        assert!(matches!(floor_won(&mut again, &game(0), &[HUMAN]), FloorOutcome::Won { coins: 0, .. }));
        // Volt (floor 4) is locked at the start: beating him unlocks him.
        let mut q = p.clone();
        assert!(matches!(floor_won(&mut q, &game(3), &[HUMAN]), FloorOutcome::Won { unlocked: Some("volt"), coins: 130, .. }));
        assert!(q.unlocked.iter().any(|u| u == "volt"));
    }

    #[test]
    fn a_lost_floor_saves_nothing_and_ice_is_best_of_three() {
        let mut p = Progress::default();
        p.run = Some(TowerRun { fighter: "ember".into(), stage: 5 });
        let before = p.clone();
        assert_eq!(floor_won(&mut p, &game(0), &[BOT]), FloorOutcome::Lost { series: (0, 1), drawn: false });
        assert_eq!(p, before);
        // Floor 6 is Rime on ice: two wins to take it.
        let g = game(5);
        assert_eq!(floor_won(&mut p, &g, &[HUMAN]), FloorOutcome::NextGame { series: (1, 0), mine: true, drawn: false });
        assert_eq!(p, before);
        let g2 = TowerGame { series: (1, 1), ..g };
        assert!(matches!(floor_won(&mut p, &g2, &[HUMAN]), FloorOutcome::Won { series: (2, 1), coins: 200, .. }));
        assert_eq!(p.run.as_ref().unwrap().stage, 6);
    }

    #[test]
    fn the_black_taw_ends_the_run_and_clears_the_fighter() {
        let mut p = Progress::default();
        let g = TowerGame { fighter: "ember".into(), stage: 7, series: (2, 0) };
        assert!(matches!(floor_won(&mut p, &g, &[HUMAN]), FloorOutcome::Won { last: true, unlocked: None, coins: 500, .. }));
        assert_eq!(p.run, None);
        assert!(p.cleared.contains(&"ember".to_string()));
        assert!(!p.unlocked.iter().any(|u| u == "obsidian"));
    }
}
