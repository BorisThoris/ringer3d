//! The process exit code: an app's own `AppExit::error()` reaches `main`, and a clean exit after a
//! noted failure (a replay MISMATCH) becomes an error. Its own test binary: the failure count is
//! process-wide.

use bevy::prelude::*;
use ringer_game::outcome;

fn app_exiting_with(exit: AppExit) -> AppExit {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).add_systems(Update, move |mut w: MessageWriter<AppExit>| {
        w.write(exit.clone());
    });
    outcome::finish(app.run())
}

#[test]
fn failures_reach_the_exit_code() {
    assert_eq!(app_exiting_with(AppExit::Success), AppExit::Success);
    assert_eq!(app_exiting_with(AppExit::error()), AppExit::error());
    outcome::note_failure("a test MISMATCH");
    assert_eq!(outcome::failures(), 1);
    assert_eq!(app_exiting_with(AppExit::Success), AppExit::error());
}
