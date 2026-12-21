//! The screen flow: Boot -> Home -> (Quick match setup | Tower | Settings | added screens) ->
//! Match (pause menu, result card) -> back. A Bevy `States` machine ([`Screen`]) with a back
//! stack ([`Nav`]); every screen is drawn with the UI kit (`crate::ui`) over the live field.
//!
//! # Adding a screen (other modules)
//! ```ignore
//! use crate::screens::{HomeEntry, Screen, ScreenAppExt};
//! app.add_screen("race", build_race_menu)            // OnEnter(Screen::Ext("race"))
//!    .add_home_entry(HomeEntry::new("race", "Marble Mountain", "Race down the mountain", "volt", 30));
//! fn build_race_menu(mut ui: UiKit) {
//!     let body = ui.screen_root(Screen::Ext("race"), "Marble Mountain", true); // back button
//!     ui.button(body, "Start", "race.start");
//! }
//! ```
//! - The build system runs on entering the screen; everything spawned under `screen_root` (or
//!   any entity given `DespawnOnExit(Screen::Ext(id))`) goes when the screen is left.
//! - Widgets send `ui::UiEvent { action, value }`; react in your own systems (gate them with
//!   `in_state(Screen::Ext(id))`). Action "nav.back" and Esc / gamepad east go back.
//! - Go elsewhere with `MessageWriter<Go>`: `Go::push(Screen::Ext("race"))`, `Go::replace(..)`,
//!   `Go::home()`, `Go::back()`. A home entry pushes its screen.
//! - To start a ring match from your screen: [`begin_match`] then `Go::push(Screen::Match)`.
//!   Off `Screen::Match` the session is paused (the field stays as a backdrop).

pub mod home;
pub mod play;
pub mod race;
pub mod settings;
pub mod table;

use bevy::{ecs::system::ScheduleSystem, prelude::*};
use ringer_core::Phase;

use crate::session::{MatchSetup, Session, SessionSet};
use crate::ui::{NavBack, UiEvent, UiFocus, UiSet};

#[derive(States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Screen {
    #[default]
    Boot,
    Home,
    /// Quick match setup.
    Play,
    Match,
    Settings,
    /// Tower: choose your fighter.
    TowerSelect,
    /// Tower: the ladder.
    Tower,
    /// Tower: the versus card before a floor.
    Versus,
    /// Tower: the ending.
    Ending,
    /// A screen another module added with [`ScreenAppExt::add_screen`].
    Ext(&'static str),
}

/// The back stack (the top is the current screen).
#[derive(Resource, Debug)]
pub struct Nav(pub Vec<Screen>);

impl Default for Nav {
    fn default() -> Self {
        Nav(vec![Screen::Home])
    }
}

/// Go to a screen: push it, replace the top, reset to [Home, ..], or step back.
#[derive(Message, Clone, Debug)]
pub enum Go {
    Push(Screen),
    Replace(Screen),
    Reset(Vec<Screen>),
    Back,
}

impl Go {
    pub fn push(s: Screen) -> Go {
        Go::Push(s)
    }
    pub fn replace(s: Screen) -> Go {
        Go::Replace(s)
    }
    pub fn home() -> Go {
        Go::Reset(Vec::new())
    }
    pub fn back() -> Go {
        Go::Back
    }
}

/// A card on the home screen.
#[derive(Clone, Debug)]
pub struct HomeEntry {
    pub id: &'static str,
    pub title: &'static str,
    pub sub: &'static str,
    /// Marble look id drawn as the card's icon.
    pub icon: &'static str,
    /// Cards sort by this (Tower 0, Quick match 10, Settings 100).
    pub order: i32,
    pub target: Screen,
}

impl HomeEntry {
    /// A card that pushes `Screen::Ext(id)`.
    pub fn new(id: &'static str, title: &'static str, sub: &'static str, icon: &'static str, order: i32) -> Self {
        HomeEntry { id, title, sub, icon, order, target: Screen::Ext(id) }
    }
}

#[derive(Resource, Default, Clone)]
pub struct HomeEntries(pub Vec<HomeEntry>);

pub trait ScreenAppExt {
    /// Run `build` on entering `Screen::Ext(id)`.
    fn add_screen<M>(&mut self, id: &'static str, build: impl IntoScheduleConfigs<ScheduleSystem, M>) -> &mut Self;
    /// Put a card on the home screen.
    fn add_home_entry(&mut self, e: HomeEntry) -> &mut Self;
}

impl ScreenAppExt for App {
    fn add_screen<M>(&mut self, id: &'static str, build: impl IntoScheduleConfigs<ScheduleSystem, M>) -> &mut Self {
        self.add_systems(OnEnter(Screen::Ext(id)), build)
    }
    fn add_home_entry(&mut self, e: HomeEntry) -> &mut Self {
        self.init_resource::<HomeEntries>();
        self.world_mut().resource_mut::<HomeEntries>().0.push(e);
        self
    }
}

/// What kind of match is on: the result screen and the Tower read it.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub enum MatchKind {
    #[default]
    Quick,
    Tower(crate::tower::TowerGame),
}

/// Replace the session with a fresh match for `setup` (the view and HUD rebuild).
pub fn begin_match(s: &mut Session, setup: MatchSetup) {
    let generation = s.generation + 1;
    let (steps, budget, think) = (s.steps_per_tick, s.bot_budget_ms, s.bot_min_think);
    *s = Session::new(setup);
    s.generation = generation;
    s.steps_per_tick = steps;
    s.bot_budget_ms = budget;
    s.bot_min_think = think;
}

/// Set while the shell runs (the HUD's own result card stays hidden).
pub struct ShellPlugin;

impl Plugin for ShellPlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<Screen>()
            .init_resource::<Nav>()
            .init_resource::<HomeEntries>()
            .init_resource::<MatchKind>()
            .insert_resource(crate::hud::ShellResult)
            .add_message::<Go>()
            .add_systems(OnEnter(Screen::Boot), |mut next: ResMut<NextState<Screen>>| next.set(Screen::Home))
            // The match screen's pause menu answers PauseRequest (focus lost, overlay, Start/Esc)
            // and holds the session while it is open (modal_state), with pad/keyboard focus on
            // its buttons: the controls layer only sends the request.
            .add_systems(Startup, |fp: Option<ResMut<crate::controls::deck::FocusPause>>| {
                if let Some(mut fp) = fp {
                    fp.adopted = true;
                }
            })
            .add_systems(Update, (navigate, modal_state).chain().before(UiSet))
            .add_systems(Update, hud_follow.after(SessionSet))
            .add_systems(Update, crate::ui::chip_visuals.after(UiSet))
            .add_plugins((home::HomePlugin, play::PlayPlugin, settings::SettingsPlugin, table::TablePlugin, crate::tower::TowerPlugin, race::RaceScreenPlugin));
    }
}

/// Back (Esc, east button, "nav.back") and `Go` messages to the state machine.
fn navigate(
    mut go: MessageReader<Go>,
    mut back: MessageReader<NavBack>,
    mut ui: MessageReader<UiEvent>,
    state: Res<State<Screen>>,
    mut nav: ResMut<Nav>,
    mut next: ResMut<NextState<Screen>>,
    overlays: Query<(), With<crate::ui::OverlayRoot>>,
) {
    let mut wants: Vec<Go> = go.read().cloned().collect();
    // The match screen handles its own back (the pause menu); an open overlay closes first.
    let backs = back.read().count() + ui.read().filter(|e| e.action == "nav.back").count();
    // The race has its own way out (its Leave, B on its results card).
    if backs > 0 && *state.get() != Screen::Match && *state.get() != race::RACE && overlays.is_empty() {
        wants.push(Go::Back);
    }
    if wants.is_empty() {
        return;
    }
    for g in wants {
        match g {
            Go::Push(s) => nav.0.push(s),
            Go::Replace(s) => {
                nav.0.pop();
                nav.0.push(s);
            }
            Go::Reset(v) => {
                nav.0 = vec![Screen::Home];
                nav.0.extend(v);
            }
            Go::Back => {
                if nav.0.len() > 1 {
                    nav.0.pop();
                }
            }
        }
    }
    let top = *nav.0.last().unwrap_or(&Screen::Home);
    if top != *state.get() {
        info!("ringer: screen {:?} -> {:?} (stack {:?})", state.get(), top, nav.0);
        next.set(top);
    }
}

/// Off the match screen, or with an overlay up, pointer input belongs to the UI only; the
/// session is paused off the match screen.
fn modal_state(
    state: Res<State<Screen>>,
    mut f: ResMut<UiFocus>,
    mut s: ResMut<Session>,
    mut rig: ResMut<crate::view::CamRig>,
    overlays: Query<(), With<crate::ui::OverlayRoot>>,
    set: Option<ResMut<crate::controls::ActiveActionSet>>,
    table: Option<Res<crate::scene_ready::SceneReady>>,
) {
    let in_match = *state.get() == Screen::Match;
    // Menus everywhere but the match (the focus layer adds Menu over a match's overlays).
    let want = if in_match {
        crate::controls::ActionSetKind::Match
    } else if *state.get() == race::RACE {
        crate::controls::ActionSetKind::Race
    } else {
        crate::controls::ActionSetKind::Menu
    };
    if let Some(mut set) = set {
        if set.requested != want {
            set.requested = want;
        }
    }
    if rig.orbit == in_match {
        rig.orbit = !in_match;
    }
    f.modal = !in_match || !overlays.is_empty();
    // Also held until the table can be seen (scene_ready.rs: pipelines still compiling).
    let unseen = !crate::scene_ready::SceneReady::is_ready(table.as_deref());
    let want_paused = !in_match || (!overlays.is_empty() || unseen) && s.m.phase != Phase::GameOver;
    if s.paused != want_paused {
        s.paused = want_paused;
    }
}

/// The HUD follows the session: rebuilt for each new match, shown only on the match screen.
fn hud_follow(
    mut commands: Commands,
    s: Res<Session>,
    state: Res<State<Screen>>,
    mut built: Local<Option<u32>>,
    roots: Query<Entity, With<crate::hud::HudRoot>>,
    mut vis: Query<&mut Visibility, With<crate::hud::HudRoot>>,
    photo: Query<(), With<crate::photo::PhotoOverlay>>,
) {
    if *built != Some(s.generation) {
        if built.is_some() {
            for e in &roots {
                commands.entity(e).despawn();
            }
            commands.run_system_cached(crate::hud::setup_hud);
        }
        *built = Some(s.generation);
    }
    // Photo mode hides it too (photo.rs).
    let want = if *state.get() == Screen::Match && photo.is_empty() { Visibility::Inherited } else { Visibility::Hidden };
    for mut v in &mut vis {
        if *v != want {
            *v = want;
        }
    }
}
