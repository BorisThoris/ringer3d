//! Marble Mountain from the shell: a Home card ("home:race", focusable like every card) opens
//! race mode (`race_mode::RaceModePlugin`) with the marble you play with. The race draws itself
//! with its own camera, HUD and results card (pad: A races again, B leaves); while it runs the
//! table's camera is off and its field hidden, and leaving the race comes back to Home.

use bevy::prelude::*;

use super::{Go, HomeEntry, Screen, ScreenAppExt};
use crate::race_mode::{Driver, EnterRace, LeaveRace, RaceLeft, RaceModePlugin, RaceRun, RaceSetup};
use crate::view::MainCam;

pub const RACE: Screen = Screen::Ext("race");

/// What the table looked like before the race (restored when it ends).
#[derive(Resource)]
struct Stashed {
    clear: Option<ClearColor>,
    target: Option<Handle<Image>>,
}

pub struct RaceScreenPlugin;

impl Plugin for RaceScreenPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<RaceModePlugin>() {
            app.add_plugins(RaceModePlugin::default());
        }
        app.add_home_entry(HomeEntry::new("race", "Marble Mountain", "Race down the mountain against your ghost", "volt", 30))
            .add_systems(OnEnter(RACE), enter)
            .add_systems(OnExit(RACE), leave)
            .add_systems(Update, back_home.run_if(in_state(RACE)));
    }
}

#[allow(clippy::too_many_arguments)]
fn enter(
    mut commands: Commands,
    mut w: MessageWriter<EnterRace>,
    eco: Option<Res<crate::collection::Economy>>,
    clear: Option<Res<ClearColor>>,
    stats: Option<Res<crate::Stats>>,
    mut cams: Query<&mut Camera, With<MainCam>>,
    mut field: Query<&mut Visibility, With<crate::arena_look::FieldEntity>>,
) {
    let marble = eco.map(|e| e.equipped.clone()).filter(|m| !m.is_empty()).unwrap_or_else(|| "ember".into());
    info!("ringer: race from the shell with {marble}");
    commands.insert_resource(Stashed { clear: clear.map(|c| c.clone()), target: stats.and_then(|s| s.target.clone()) });
    for mut c in &mut cams {
        c.is_active = false;
    }
    // The field's sun would light the mountain too.
    for mut v in &mut field {
        *v = Visibility::Hidden;
    }
    w.write(EnterRace(RaceSetup { marble, driver: Driver::Live, ..default() }));
}

fn back_home(mut left: MessageReader<RaceLeft>, mut go: MessageWriter<Go>) {
    if left.read().count() > 0 {
        go.write(Go::back());
    }
}

#[allow(clippy::too_many_arguments)]
fn leave(
    mut commands: Commands,
    run: Option<Res<RaceRun>>,
    mut out: MessageWriter<LeaveRace>,
    stash: Option<Res<Stashed>>,
    stats: Option<ResMut<crate::Stats>>,
    mut cams: Query<&mut Camera, With<MainCam>>,
    mut field: Query<&mut Visibility, With<crate::arena_look::FieldEntity>>,
) {
    // Left some other way than the race's own Leave (a Go from elsewhere): close the race.
    if run.is_some() {
        out.write(LeaveRace);
    }
    for mut c in &mut cams {
        c.is_active = true;
    }
    for mut v in &mut field {
        *v = Visibility::Inherited;
    }
    if let Some(s) = stash {
        if let Some(c) = &s.clear {
            commands.insert_resource(c.clone());
        }
        if let (Some(mut st), Some(t)) = (stats, s.target.clone()) {
            st.target = Some(t);
        }
        commands.remove_resource::<Stashed>();
    }
}
