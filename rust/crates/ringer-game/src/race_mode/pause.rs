//! Pause and the race's focusable cards.
//!
//! Start (the race set's `pause`), Esc, or the HUD's Pause button during the countdown or the race
//! freezes the run (`RaceRun::paused`: no tick, no clock) and opens the pause card: Resume /
//! Leave. The pause card and the results card (Race again / Leave) are focus scope 1, so while one
//! is up the controls are in the Menu set and the pad drives the focus ring: A (Confirm)
//! activates the focused button, B (Back) resumes or, on the results, leaves; Start resumes too.
//! Mouse and touch press the same buttons through `controls::read_devices`.

use bevy::prelude::*;

use super::controls::RaceButton;
use super::core::{LeaveRace, RaceAgain, RacePhase, RaceRun, RaceSet};
use crate::controls::{Action, ActionState, FocusActivated, FocusBack};

/// Open (true) or close (false) the pause card.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PauseRace(pub bool);

/// Whether the pause card is up.
#[derive(Resource, Default, Debug)]
pub struct RacePause {
    pub open: bool,
}

/// The pause card's overlay (hud.rs builds it).
#[derive(Component)]
pub struct PauseCard;

pub struct RacePausePlugin;

impl Plugin for RacePausePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RacePause>()
            .add_message::<PauseRace>()
            .add_systems(Update, apply_pause.after(RaceSet::Input).before(RaceSet::Tick))
            .add_systems(Update, show_card.in_set(RaceSet::View))
            // Only with the focus layer (controls::ControlsPlugin) in the app.
            .add_systems(Update, focus_buttons.before(apply_pause).run_if(resource_exists::<Messages<FocusActivated>>).run_if(resource_exists::<Messages<FocusBack>>));
    }
}

/// Pause requests in, the run frozen or released. A run that ends or restarts takes the card
/// down.
fn apply_pause(mut msgs: MessageReader<PauseRace>, run: Option<ResMut<RaceRun>>, mut p: ResMut<RacePause>) {
    let Some(mut run) = run else {
        msgs.clear();
        if p.open {
            p.open = false;
        }
        return;
    };
    for m in msgs.read() {
        if m.0 && !p.open && run.phase != RacePhase::Finished {
            p.open = true;
            run.paused = true;
            info!("ringer: race paused at {:.2} s", run.race_time());
        } else if !m.0 && p.open {
            p.open = false;
            run.paused = false;
            info!("ringer: race resumed");
        }
    }
    // Race again or a new race: a fresh run is never paused by us.
    if p.open && !run.paused {
        p.open = false;
    }
}

/// The focus layer's Confirm and Back on the race's cards.
#[allow(clippy::too_many_arguments)]
fn focus_buttons(
    mut act: MessageReader<FocusActivated>,
    mut back: MessageReader<FocusBack>,
    buttons: Query<&RaceButton>,
    run: Option<Res<RaceRun>>,
    p: Res<RacePause>,
    actions: Option<Res<ActionState>>,
    mut again: MessageWriter<RaceAgain>,
    mut leave: MessageWriter<LeaveRace>,
    mut pause: MessageWriter<PauseRace>,
) {
    let Some(run) = run else {
        act.clear();
        back.clear();
        return;
    };
    let finished = run.phase == RacePhase::Finished;
    for a in act.read() {
        match buttons.get(a.0) {
            Ok(RaceButton::RaceAgain) if finished => {
                info!("ringer: race again (focus)");
                again.write(RaceAgain);
            }
            Ok(RaceButton::Leave) if finished || p.open => {
                info!("ringer: race leave (focus)");
                leave.write(LeaveRace);
            }
            Ok(RaceButton::Resume) if p.open => {
                pause.write(PauseRace(false));
            }
            _ => {}
        }
    }
    if back.read().count() > 0 {
        if finished {
            info!("ringer: race leave (back)");
            leave.write(LeaveRace);
        } else if p.open {
            pause.write(PauseRace(false));
        }
    }
    if p.open && actions.is_some_and(|a| a.just_pressed(Action::Pause)) {
        pause.write(PauseRace(false));
    }
}

fn show_card(p: Res<RacePause>, mut q: Query<&mut Visibility, With<PauseCard>>) {
    let want = if p.open { Visibility::Inherited } else { Visibility::Hidden };
    for mut v in &mut q {
        if *v != want {
            *v = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::race_mode::{Driver, EnterRace, RaceCorePlugin, RaceSetup};

    #[test]
    fn pause_freezes_the_run_and_resume_releases_it() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, RaceCorePlugin, RacePausePlugin));
        app.world_mut().write_message(EnterRace(RaceSetup { driver: Driver::Live, ..default() }));
        app.update();
        app.update();
        assert!(app.world().contains_resource::<RaceRun>());
        app.world_mut().write_message(PauseRace(true));
        app.update();
        assert!(app.world().resource::<RacePause>().open);
        assert!(app.world().resource::<RaceRun>().paused);
        let at = |app: &App| {
            let r = app.world().resource::<RaceRun>();
            (r.st.tick, r.clock)
        };
        let before = at(&app);
        for _ in 0..5 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.update();
        }
        assert_eq!(at(&app), before, "no ticks and no clock while paused");
        app.world_mut().write_message(PauseRace(false));
        app.update();
        assert!(!app.world().resource::<RacePause>().open);
        assert!(!app.world().resource::<RaceRun>().paused);
        // Leaving while paused takes the card down.
        app.world_mut().write_message(PauseRace(true));
        app.update();
        app.world_mut().write_message(LeaveRace);
        app.update();
        app.update();
        assert!(!app.world().contains_resource::<RaceRun>());
        assert!(!app.world().resource::<RacePause>().open);
    }
}
