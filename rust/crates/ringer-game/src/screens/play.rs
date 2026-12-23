//! Quick match setup (screens.tsx `quick`): the opponent (a fighter and a bot skill, all eight
//! profiles), the field (all seven arenas) and its map difficulty, your shooter (the marbles you
//! hold), and "Play". The field behind the screen follows the pick.

use bevy::{input::keyboard::KeyboardInput, prelude::*};
use ringer_core::{
    arenas::ARENAS,
    bot::BOT_PROFILES,
    maps::{ArenaId, Difficulty, MapSpec},
    story::FIGHTERS,
};

use super::{Go, MatchKind, Screen, begin_match, settings::typed};
use crate::persist::GameSettings;
use crate::session::{MatchSetup, Session};
use crate::ui::{UiEvent, UiFocus, UiKit, UiValue, Widget, WidgetKind};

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
    /// The map came from a typed code: Play uses `seed` as it is instead of drawing a new one.
    pub pinned: bool,
}

impl Default for PlayChoice {
    /// screens.tsx: Tide, Casual, the Cul-de-sac, Medium.
    fn default() -> Self {
        PlayChoice { fighter: 1, skill: 2, arena: 1, difficulty: 1, seed: 1, hotseat: false, pinned: false }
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
    pub fn spec(&self) -> MapSpec {
        MapSpec { arena: ARENAS[self.arena].id, difficulty: DIFFS[self.difficulty], seed: self.seed }
    }

    /// Picks the map a code names. False (and nothing changes) when it names none.
    pub fn take_code(&mut self, code: &str) -> bool {
        let Some(m) = MapSpec::from_code(code) else { return false };
        self.arena = arena_index(m.arena);
        self.difficulty = DIFFS.iter().position(|d| *d == m.difficulty).unwrap_or(self.difficulty);
        self.seed = m.seed;
        self.pinned = true;
        true
    }

    /// What the code row says: the code in use, or that the map is drawn at random.
    fn code_text(&self) -> String {
        self.pinned.then(|| self.spec().code()).flatten().unwrap_or_else(|| "Random".into())
    }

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
        app.init_resource::<PlayChoice>().add_systems(OnEnter(Screen::Play), (preview, build).chain()).add_systems(Update, (react, code_field, bot_rows).chain().after(crate::ui::UiSet).run_if(in_state(Screen::Play)))
            .add_systems(OnExit(Screen::Play), |mut f: ResMut<UiFocus>| f.editing = false);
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
    if s.setup.arena != setup.arena || s.setup.difficulty != setup.difficulty || (c.pinned && s.setup.seed != setup.seed) || s.m.phase != ringer_core::Phase::Aim || s.m.shots_taken > 0 {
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
    // A friend's map: the code from their pause menu or result card. Field and Map follow it.
    let row = ui.row(card, 14.0);
    let l = ui.label(row, "Map code");
    ui.commands.entity(l).insert(Node { min_width: Val::Px(190.0), ..default() });
    let t = ui.text(row, &c.code_text(), 22.0, true, crate::ui::ink());
    ui.commands.entity(t).insert((CodeField(None), Node { flex_grow: 1.0, min_width: Val::Px(130.0), ..default() }, TextLayout::justify(Justify::Center)));
    let enter = ui.button_quiet(row, "Enter", "play.code");
    // Confirming it from a pad on a Deck brings up Steam's floating keyboard (controls/deck.rs).
    ui.commands.entity(enter).insert(crate::controls::TextField { mode: ringer_steam::input::KeyboardMode::SingleLine });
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
                c.pinned = false;
                for mut t in &mut info {
                    t.0 = arena_line(pick);
                }
            }
            "play.diff" => {
                c.difficulty = pick;
                c.pinned = false;
            }
            "play.marble" => {
                if let Some(id) = held.looks().get(pick) {
                    gs.s.marble = id.clone();
                    gs.changed();
                }
            }
            "play.go" => {
                // A new course every match (the TS Math.random seed), unless a code picked the map.
                if !c.pinned {
                    c.seed = c.seed.wrapping_mul(747796405).wrapping_add(2891336453 ^ (time.elapsed_secs_f64() * 1000.0) as u32) % 1_000_000;
                }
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

/// The code being typed (None = not editing).
#[derive(Component)]
struct CodeField(Option<String>);

/// The map code row: "Enter" starts typing, Enter / A / "Enter" takes the code, Esc / B leaves it as
/// it was. Finishing with nothing typed goes back to random maps.
#[allow(clippy::too_many_arguments)]
fn code_field(
    mut ev: MessageReader<UiEvent>,
    mut keys: MessageReader<KeyboardInput>,
    actions: Option<Res<crate::controls::ActionState>>,
    last: Option<Res<crate::controls::LastDevice>>,
    mut focus: ResMut<UiFocus>,
    mut c: ResMut<PlayChoice>,
    (gs, held): (Res<GameSettings>, Res<crate::tower::Held>),
    mut s: ResMut<Session>,
    mut field: Query<(&mut CodeField, &mut Text), Without<ArenaInfo>>,
    mut info: Query<&mut Text, With<ArenaInfo>>,
    mut widgets: Query<&mut Widget>,
) {
    let Ok((mut f, mut text)) = field.single_mut() else { return };
    let (mut finish, mut started) = (None, false);
    for e in ev.read() {
        match e.action.as_str() {
            "play.code" if f.0.is_none() => {
                f.0 = Some(String::new());
                focus.editing = true;
                started = true;
            }
            "play.code" => finish = Some(true),
            _ => {}
        }
    }
    let mut shown = c.code_text();
    if let Some(code) = f.0.as_mut() {
        finish = finish.or(typed(code, &mut keys, actions.as_deref(), last.as_deref(), started));
        shown = format!("{}_", code.to_uppercase());
    } else {
        keys.clear();
        // "No such map" stays up until something else is picked or typed.
        if text.0 == NO_MAP && !c.is_changed() {
            return;
        }
    }
    if let Some(keep) = finish {
        let code = f.0.take().unwrap_or_default();
        focus.editing = false;
        if keep && code.trim().is_empty() {
            c.pinned = false;
        } else if keep && !c.take_code(&code) {
            text.0 = NO_MAP.into();
            return;
        } else if keep {
            for mut w in &mut widgets {
                let to = match w.action.as_str() {
                    "play.arena" => c.arena,
                    "play.diff" => c.difficulty,
                    _ => continue,
                };
                if let WidgetKind::Stepper { idx, .. } = &mut w.kind {
                    *idx = to;
                }
            }
            for mut t in &mut info {
                t.0 = arena_line(c.arena);
            }
            begin_match(&mut s, c.setup(&held.pick(&gs.s.marble)));
        }
        shown = c.code_text();
    }
    if text.0 != shown {
        text.0 = shown;
    }
}

const NO_MAP: &str = "No such map";

/// The arena index of an id.
pub fn arena_index(id: ArenaId) -> usize {
    ARENAS.iter().position(|a| a.id == id).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_picks_the_very_map_it_was_read_from() {
        let theirs = PlayChoice { arena: 4, difficulty: 2, seed: 123_456, ..default() };
        let code = theirs.spec().code().unwrap();
        let mut mine = PlayChoice::default();
        assert_eq!(mine.code_text(), "Random");
        assert!(!mine.take_code("nope"));
        assert!(!mine.pinned);
        assert!(mine.take_code(&code.to_lowercase()));
        assert_eq!((mine.spec(), mine.code_text()), (theirs.spec(), code));
        let (a, b) = (mine.setup("ember"), theirs.setup("ember"));
        assert_eq!(crate::session::build_match(&a).1, crate::session::build_match(&b).1);
    }

    #[test]
    fn typing_a_code_sets_the_field_the_steppers_and_the_table() {
        use bevy::input::{ButtonState, keyboard::{Key, KeyCode}};
        let mut app = App::new();
        app.add_message::<UiEvent>().add_message::<KeyboardInput>();
        app.init_resource::<PlayChoice>().init_resource::<UiFocus>().init_resource::<GameSettings>().init_resource::<crate::tower::Held>();
        app.insert_resource(Session::new(PlayChoice::default().setup("ember"))).add_systems(Update, code_field);
        let field = app.world_mut().spawn((CodeField(None), Text::new("Random"))).id();
        let step = app.world_mut().spawn(Widget { kind: WidgetKind::Stepper { idx: 1, len: 7 }, action: "play.arena".into() }).id();
        let press = |app: &mut App| {
            app.world_mut().write_message(UiEvent { action: "play.code".into(), value: UiValue::Pressed, entity: field });
            app.update();
        };
        let key = |app: &mut App, k: Key| {
            app.world_mut().write_message(KeyboardInput { key_code: KeyCode::KeyA, logical_key: k, state: ButtonState::Pressed, text: None, repeat: false, window: Entity::PLACEHOLDER });
            app.update();
        };
        let shown = |app: &App| app.world().get::<Text>(field).unwrap().0.clone();

        press(&mut app);
        assert!(app.world().resource::<UiFocus>().editing);
        key(&mut app, Key::Character("dt2k8".into()));
        assert_eq!(shown(&app), "DT2K8_");
        key(&mut app, Key::Enter);
        assert_eq!(shown(&app), "DT2K8");
        assert!(!app.world().resource::<UiFocus>().editing);
        let want = MapSpec { arena: ArenaId::Ice, difficulty: Difficulty::Hard, seed: 4242 };
        assert_eq!(app.world().resource::<Session>().map.spec, want);
        assert!(matches!(app.world().get::<Widget>(step).unwrap().kind, WidgetKind::Stepper { idx, .. } if idx == arena_index(ArenaId::Ice)));

        // A code that names nothing says so and leaves the map alone; Esc puts the code back.
        press(&mut app);
        key(&mut app, Key::Character("oops".into()));
        key(&mut app, Key::Enter);
        app.update();
        assert_eq!(shown(&app), NO_MAP);
        assert_eq!(app.world().resource::<PlayChoice>().spec(), want);
        press(&mut app);
        key(&mut app, Key::Escape);
        assert_eq!(shown(&app), "DT2K8");

        // Nothing typed: random maps again.
        press(&mut app);
        key(&mut app, Key::Enter);
        assert_eq!(shown(&app), "Random");
        assert!(!app.world().resource::<PlayChoice>().pinned);
    }
}
