//! The process exit code. Bevy's `App::run` returns the first `AppExit::Error` any system wrote
//! (a tour stuck, a pad tour FAILED, a refused render adapter); some failures are found by checks
//! that must not stop the app (a race replay MISMATCH in a normal run, an autoplay hash
//! MISMATCH before its result shot). Those call [`note_failure`]; every `run` entry point hands
//! its `AppExit` to [`finish`], which turns a clean exit with noted failures into an error, so a
//! scripted run that went wrong never exits 0.

use std::sync::atomic::{AtomicU32, Ordering};

use bevy::prelude::*;

static FAILURES: AtomicU32 = AtomicU32::new(0);

/// A check failed: the run goes on, the process will exit non-zero.
pub fn note_failure(what: &str) {
    let n = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    error!("ringer: failure {n} noted, the run will exit non-zero: {what}");
}

/// Failures noted so far in this process.
pub fn failures() -> u32 {
    FAILURES.load(Ordering::Relaxed)
}

/// The exit to report: the app's own error wins; a clean exit with noted failures is an error.
pub fn settle(exit: AppExit, failures: u32) -> AppExit {
    match exit {
        AppExit::Success if failures > 0 => AppExit::error(),
        e => e,
    }
}

/// Call with `App::run`'s result; return it from `main`.
pub fn finish(exit: AppExit) -> AppExit {
    let n = failures();
    let out = settle(exit.clone(), n);
    if !out.is_success() {
        error!("ringer: exiting with {out:?} (app exit {exit:?}, {n} noted failures)");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_exit_with_failures_is_an_error() {
        assert_eq!(settle(AppExit::Success, 0), AppExit::Success);
        assert_eq!(settle(AppExit::Success, 1), AppExit::error());
        assert_eq!(settle(AppExit::error(), 0), AppExit::error());
        let code = AppExit::from_code(7);
        assert_eq!(settle(code.clone(), 3), code);
    }
}
