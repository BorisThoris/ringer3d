//! Quick match setup (screens.tsx `quick`): the opponent (a fighter and a bot skill, all eight
//! profiles), the field (all seven arenas) and its map difficulty, your shooter (the marbles you
//! hold), and "Play". The field behind the screen follows the pick.

use bevy::prelude::*;
use ringer_core::{
    arenas::ARENAS,
    bot::BOT_PROFILES,
    maps::{ArenaId, Difficulty},
    story::FIGHTERS,
};

use super::{Go, MatchKind, Screen, begin_match};
use crate::persist::GameSettings;
use crate::session::{MatchSetup, Session};
use crate::ui::{UiEvent, UiKit, UiValue};

/// The setup being chosen (kept while the app runs).
#[derive(Resource, Clone, Debug)]
pub struct PlayChoice {
    pub fighter: usize,
    pub skill: usize,
    pub arena: usize,
    pub difficulty: usize,
    pub seed: u32,
}

impl Default for PlayChoice {
    /// screens.tsx: Tide, Casual, the Cul-de-sac, Medium.
    fn default() -> Self {
        PlayChoice { fighter: 1, skill: 2, arena: 1, difficulty: 1, seed: 1 }
    }
}

pub const DIFFS: [Difficulty; 3] = [Difficulty::Easy, Difficulty::Medium, Difficulty::Hard];

/// Fighters you can face: everyone but the Black Taw.
pub fn opponents() -> Vec<&'static ringer_core::story::Fighter> {
    FIGHTERS.iter().filter(|f| f.id != "obsidian").collect()
}

pub fn short_arena(name: &str) -> &str {
    name.strip_prefix("The ").unwrap_or(name)
}

/// A marble's display name: a fighter's, else the id.
pub fn marble_name(id: &str) -> String {
    FIGHTERS.iter().find(|f| f.marble == id).map(|f| f.name.to_string()).unwrap_or_else(|| id.chars().take(10).collect())
}

impl PlayChoice {
    pub fn setup(&self, marble: &str) -> MatchSetup {
        let mut f = opponents()[self.fighter.min(opponents().len() - 1)];
        // Never your own marble across the ring (screens.tsx filters them out).
        if f.marble == marble {
            f = opponents().into_iter().find(|o| o.marble != marble).unwrap_or(f);
        }
        let prof = &BOT_PROFILES[self.skill];
        MatchSetup {
            seed: self.seed,
            arena: ARENAS[self.arena].id,
            difficulty: DIFFS[self.difficulty],
            human_marble: marble.to_string(),
            bot_marble: f.marble.to_string(),
            bot_profile: prof.id,
            bot_name: Some(format!("{} · {}", f.name, prof.label)),
        }
    }
}

#[derive(Component)]
struct ArenaInfo;

pub struct PlayPlugin;

impl Plugin for PlayPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayChoice>().add_systems(OnEnter(Screen::Play), (preview, build).chain()).add_systems(Update, react.run_if(in_state(Screen::Play)));
    }
}

fn arena_line(i: usize) -> String {
    let a = &ARENAS[i];
    format!("{} · {}", a.surface_label, a.tagline)
}

/// The field behind the setup screen shows the chosen arena (paused, never played).
fn preview(mut s: ResMut<Session>, c: Res<PlayChoice>, gs: Res<GameSettings>, held: Res<crate::tower::Held>) {
    let marble = held.pick(&gs.s.marble);
    let setup = c.setup(&marble);
    if s.setup.arena != setup.arena || s.setup.difficulty != setup.difficulty || s.m.phase != ringer_core::Phase::Aim || s.m.shots_taken > 0 {
        begin_match(&mut s, setup);
    }
}

fn build(mut ui: UiKit, c: Res<PlayChoice>, gs: Res<GameSettings>, held: Res<crate::tower::Held>) {
    let body = ui.screen_root(Screen::Play, "Quick match", true);
    let cols = ui.row(body, 18.0);
    ui.commands.entity(cols).insert(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(18.0), align_items: AlignItems::FlexStart, ..default() });

    let left = ui.panel(cols);
    ui.commands.entity(left).insert(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(10.0), width: Val::Px(520.0), padding: UiRect::new(Val::Px(28.0), Val::Px(30.0), Val::Px(18.0), Val::Px(24.0)), ..default() });
    ui.heading(left, "Opponent");
    let names: Vec<&str> = opponents().iter().map(|f| f.name).collect();
    ui.chips(left, &names, c.fighter, "play.fighter");
    ui.heading(left, "Skill");
    let skills: Vec<&str> = BOT_PROFILES.iter().map(|p| p.label).collect();
    ui.chips(left, &skills, c.skill, "play.skill");
    let note = ui.text(left, "Bots see only what you see and flick with a shaky thumb like anyone else. Higher skill means a steadier hand and better planning.", 18.0, false, crate::ui::ink().with_alpha(0.75));
    ui.commands.entity(note).insert(Node { max_width: Val::Px(460.0), ..default() });

    let right = ui.panel(cols);
    ui.commands.entity(right).insert(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(10.0), width: Val::Px(560.0), padding: UiRect::new(Val::Px(28.0), Val::Px(30.0), Val::Px(18.0), Val::Px(24.0)), ..default() });
    ui.heading(right, "Field & map");
    let arenas: Vec<&str> = ARENAS.iter().map(|a| short_arena(a.name)).collect();
    ui.chips(right, &arenas, c.arena, "play.arena");
    let info = ui.text(right, &arena_line(c.arena), 18.0, false, crate::ui::ink());
    ui.commands.entity(info).insert((ArenaInfo, Node { max_width: Val::Px(500.0), ..default() }));
    ui.chips(right, &["Easy", "Medium", "Hard"], c.difficulty, "play.diff");
    ui.heading(right, "Your shooter");
    let looks = held.looks();
    let shown: Vec<String> = looks.iter().take(12).map(|id| marble_name(id)).collect();
    let refs: Vec<&str> = shown.iter().map(|s| s.as_str()).collect();
    let sel = looks.iter().position(|m| *m == gs.s.marble).unwrap_or(0);
    ui.chips(right, &refs, sel, "play.marble");

    ui.button(body, "Play", "play.go");
}

#[allow(clippy::too_many_arguments)]
fn react(
    mut ev: MessageReader<UiEvent>,
    mut c: ResMut<PlayChoice>,
    mut gs: ResMut<GameSettings>,
    held: Res<crate::tower::Held>,
    mut s: ResMut<Session>,
    mut kind: ResMut<MatchKind>,
    mut go: MessageWriter<Go>,
    mut info: Query<&mut Text, With<ArenaInfo>>,
    time: Res<Time<Real>>,
) {
    for e in ev.read() {
        let pick = match e.value {
            UiValue::Choice(i) => i,
            UiValue::Pressed => 0,
            _ => continue,
        };
        match e.action.as_str() {
            "play.fighter" => c.fighter = pick,
            "play.skill" => c.skill = pick,
            "play.arena" => {
                c.arena = pick;
                for mut t in &mut info {
                    t.0 = arena_line(pick);
                }
            }
            "play.diff" => c.difficulty = pick,
            "play.marble" => {
                if let Some(id) = held.looks().get(pick) {
                    gs.s.marble = id.clone();
                    gs.changed();
                }
            }
            "play.go" => {
                // A new course every match (the TS Math.random seed); `--seed` fixes the first.
                c.seed = c.seed.wrapping_mul(747796405).wrapping_add(2891336453 ^ (time.elapsed_secs_f64() * 1000.0) as u32) % 1_000_000;
                let setup = c.setup(&held.pick(&gs.s.marble));
                info!("ringer: quick match {:?} {:?} vs {} ({}) seed {}", setup.arena, setup.difficulty, setup.bot_marble, setup.bot_profile, setup.seed);
                begin_match(&mut s, setup);
                *kind = MatchKind::Quick;
                go.write(Go::push(Screen::Match));
                continue;
            }
            _ => continue,
        }
        if matches!(e.action.as_str(), "play.arena" | "play.diff") {
            let setup = c.setup(&held.pick(&gs.s.marble));
            begin_match(&mut s, setup);
        }
    }
}

/// The arena index of an id.
pub fn arena_index(id: ArenaId) -> usize {
    ARENAS.iter().position(|a| a.id == id).unwrap_or(0)
}
