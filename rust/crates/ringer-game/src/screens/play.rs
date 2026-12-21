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
    /// Pass and play: the opponent's marble is player 2's, on this device.
    pub hotseat: bool,
}

impl Default for PlayChoice {
    /// screens.tsx: Tide, Casual, the Cul-de-sac, Medium.
    fn default() -> Self {
        PlayChoice { fighter: 1, skill: 2, arena: 1, difficulty: 1, seed: 1, hotseat: false }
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
            hotseat: self.hotseat,
        }
    }
}

#[derive(Component)]
struct ArenaInfo;

pub struct PlayPlugin;

impl Plugin for PlayPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayChoice>().add_systems(OnEnter(Screen::Play), (preview, build).chain()).add_systems(Update, (react, bot_rows).chain().run_if(in_state(Screen::Play)));
    }
}

/// A stepper that only matters against a bot (its row hides in pass and play).
#[derive(Component)]
struct BotRow;

/// Shows or hides the bot's rows (the stepper's parent row) for the mode picked.
fn bot_rows(c: Res<PlayChoice>, rows: Query<&ChildOf, With<BotRow>>, mut nodes: Query<(&mut Node, &mut Visibility)>) {
    for parent in &rows {
        if let Ok((mut node, mut vis)) = nodes.get_mut(parent.parent()) {
            let (d, v) = if c.hotseat { (Display::None, Visibility::Hidden) } else { (Display::Flex, Visibility::Inherited) };
            if node.display != d {
                node.display = d;
            }
            if *vis != v {
                *vis = v;
            }
        }
    }
}

/// The field's one-line flavour under its stepper.
fn arena_line(i: usize) -> String {
    ARENAS[i].surface_label.to_string()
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
    // One card of five steppers (‹ Tide ›), not rows of chips: the field shows behind it.
    let card = ui.panel(body);
    ui.commands.entity(card).insert(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), align_items: AlignItems::Stretch, padding: UiRect::new(Val::Px(34.0), Val::Px(34.0), Val::Px(22.0), Val::Px(26.0)), ..default() });
    ui.stepper(card, "Mode", &["Vs a bot", "Pass and play"], c.hotseat as usize, "play.mode");
    let names: Vec<&str> = opponents().iter().map(|f| f.name).collect();
    let opp = ui.stepper(card, "Opponent", &names, c.fighter, "play.fighter");
    let skills: Vec<&str> = BOT_PROFILES.iter().map(|p| p.label).collect();
    let skill = ui.stepper(card, "Skill", &skills, c.skill, "play.skill");
    // The bot's rows mean nothing in pass and play: hidden while it is picked.
    ui.commands.entity(opp).insert(BotRow);
    ui.commands.entity(skill).insert(BotRow);
    let arenas: Vec<&str> = ARENAS.iter().map(|a| short_arena(a.name)).collect();
    ui.stepper(card, "Field", &arenas, c.arena, "play.arena");
    let info = ui.text(card, &arena_line(c.arena), 17.0, false, crate::ui::ink().with_alpha(0.7));
    ui.commands.entity(info).insert((ArenaInfo, Node { max_width: Val::Px(506.0), margin: UiRect::top(Val::Px(-4.0)), ..default() }, TextLayout::justify(Justify::Right)));
    ui.stepper(card, "Map", &["Easy", "Medium", "Hard"], c.difficulty, "play.diff");
    let looks = held.looks();
    let shown: Vec<String> = looks.iter().take(12).map(|id| marble_name(id)).collect();
    let refs: Vec<&str> = shown.iter().map(|s| s.as_str()).collect();
    let sel = looks.iter().position(|m| *m == gs.s.marble).unwrap_or(0);
    ui.stepper(card, "Your shooter", &refs, sel, "play.marble");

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
            "play.mode" => c.hotseat = pick == 1,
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
