//! `--mode race --autoplay` (web: `?mode=race&autoplay=1`): ringer-core's bot drives two runs
//! through the race's own tick (synthetic input, never the desktop): the expert down both
//! shortcuts (a gold, your best), then "Race again" by an injected touch on the results card and
//! a clean main-route run against that best's ghost (splits) and a rival. It holds the sim for a
//! screenshot at each moment (start/countdown, a banked turn, the River Leap in the air, ghost and
//! splits, the tunnel, both results), measures frame times while racing, checks each finish
//! against ringer-core's `run_bot` to the tick and the bit, and exits when done (offscreen).

use std::collections::VecDeque;

use bevy::{
    input::touch::{TouchInput, TouchPhase},
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
    ui::{ComputedNode, UiGlobalTransform},
};
use ringer_core::race::{Course, run_bot};

use super::controls::RaceButton;
use super::core::{Driver, RaceFinished, RacePhase, RaceRun, RaceSet};

pub fn first_driver() -> Driver {
    Driver::Bot { line: 0.4, shortcuts: true, stars: false }
}

pub fn second_driver() -> Driver {
    Driver::Bot { line: 0.0, shortcuts: false, stars: false }
}

#[derive(Resource, Default)]
struct Auto {
    took: Vec<String>,
    /// A held moment: (name, shoot at, release at, shot taken).
    hold: Option<(String, f64, f64, bool)>,
    roof_ticks: u32,
    touches: VecDeque<TouchInput>,
    tapped_gen: Option<u32>,
    /// Frame times while racing: (run generation, ms).
    frames: Vec<(u32, f64)>,
    last_frame: Option<f64>,
    done_at: Option<f64>,
    checks: Vec<String>,
}

pub struct RaceAutoplayPlugin;

impl Plugin for RaceAutoplayPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Auto::default())
            .add_systems(PreUpdate, inject)
            .add_systems(Update, (plan, measure).chain().after(RaceSet::Tick).before(RaceSet::View));
    }
}

fn inject(mut a: ResMut<Auto>, mut out: MessageWriter<TouchInput>) {
    if let Some(t) = a.touches.pop_front() {
        out.write(t);
    }
}

fn wants(run: &RaceRun, a: &Auto) -> Option<&'static str> {
    let course = Course::get();
    let f = course.path(run.st.path).frame(run.st.s);
    let has = |n: &str| a.took.iter().any(|t| t == n);
    let results = run.phase == RacePhase::Finished && run.last_split.as_ref().is_some_and(|s| run.clock - s.when > 2.4);
    match run.generation {
        1 => {
            if !has("start-countdown") && run.phase == RacePhase::Countdown && run.countdown_left < 1.9 {
                Some("start-countdown")
            } else if !has("banked-turn") && run.phase == RacePhase::Racing && !run.st.air && f.bank().abs() > 0.3 {
                Some("banked-turn")
            } else if !has("river-leap") && run.st.air && f.section == "River Leap" && run.st.air_ticks > 6 {
                Some("river-leap")
            } else if !has("results-1") && results {
                Some("results-1")
            } else {
                None
            }
        }
        2 => {
            if !has("ghost-splits") && run.last_split.as_ref().is_some_and(|s| s.label.starts_with("CHECKPOINT") && run.clock - s.when > 0.3) {
                Some("ghost-splits")
            } else if !has("tunnel") && a.roof_ticks > 40 {
                Some("tunnel")
            } else if !has("results-2") && results {
                Some("results-2")
            } else {
                None
            }
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn plan(
    mut a: ResMut<Auto>,
    run: Option<ResMut<RaceRun>>,
    time: Res<Time>,
    cfg: Option<Res<crate::Config>>,
    stats: Option<Res<crate::Stats>>,
    mut finished: MessageReader<RaceFinished>,
    buttons: Query<(&RaceButton, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let t = time.elapsed_secs_f64();
    let offscreen = cfg.as_ref().is_some_and(|c| c.out.is_some());
    if let Some(d) = a.done_at {
        if offscreen && t - d > 1.5 {
            exit.write(AppExit::Success);
        }
        return;
    }
    if t > 420.0 {
        error!("ringer: race autoplay STUCK after {t:.0} s (took {:?})", a.took);
        a.done_at = Some(t);
        if offscreen {
            exit.write(AppExit::error());
        }
        return;
    }
    let Some(mut run) = run else { return };
    // Each finish against ringer-core's own bot run, to the tick and the bit.
    for f in finished.read() {
        if let Driver::Bot { line, shortcuts, stars } = run.setup.driver {
            let (st, log) = run_bot(line, shortcuts, None, stars);
            let ok = st.finish_tick == f.finish_tick && st.s.to_bits() == run.st.s.to_bits() && *log == *f.log;
            let line = format!(
                "run {}: finish tick {} s bits {:#018x} vs ringer-core run_bot tick {} s bits {:#018x}, log {} vs {} entries: {}",
                run.generation,
                f.finish_tick,
                run.st.s.to_bits(),
                st.finish_tick,
                st.s.to_bits(),
                f.log.len(),
                log.len(),
                if ok { "MATCH" } else { "MISMATCH" }
            );
            info!("ringer: race check {line}");
            if !ok {
                crate::outcome::note_failure("race check MISMATCH against ringer-core run_bot");
            }
            a.checks.push(line);
        }
    }
    a.roof_ticks = if run.phase == RacePhase::Racing && Course::get().path(run.st.path).frame(run.st.s).roof { a.roof_ticks + run.ticks_this_frame } else { 0 };

    // A held moment: shoot, then let go.
    if let Some((name, shoot_at, release_at, shot)) = a.hold.clone() {
        if !shot && t >= shoot_at {
            info!("ringer: moment {name}");
            if let (Some(cfg), Some(stats)) = (&cfg, &stats) {
                if let (Some(out), Some(target)) = (&cfg.out, &stats.target) {
                    commands.spawn(Screenshot::image(target.clone())).observe(save_to_disk(format!("{out}/{name}-native.png")));
                }
            }
            a.hold = Some((name.clone(), shoot_at, release_at, true));
        } else if shot && t >= release_at {
            a.hold = None;
            run.paused = false;
            a.took.push(name);
        }
        return;
    }
    if let Some(name) = wants(&run, &a) {
        run.paused = true;
        // The first shot waits for the GPU to finish compiling the course's pipelines.
        let wait = if name == "start-countdown" { 3.5 } else { 0.4 };
        a.hold = Some((name.to_string(), t + wait, t + wait + 1.5, false));
        return;
    }
    // After the first results: race again, by touch on the card's button.
    if run.generation == 1 && a.took.iter().any(|n| n == "results-1") && a.tapped_gen.is_none() {
        if let Some((_, node, tr, _)) = buttons.iter().find(|(b, _, _, v)| **b == RaceButton::RaceAgain && v.get()) {
            let p = tr.translation * node.inverse_scale_factor();
            info!("ringer: autoplay taps Race again by touch at {:.0},{:.0}", p.x, p.y);
            run.setup.driver = second_driver();
            a.tapped_gen = Some(run.generation);
            let w = Entity::PLACEHOLDER;
            a.touches.push_back(TouchInput { phase: TouchPhase::Started, position: p, window: w, force: None, id: 7 });
            a.touches.push_back(TouchInput { phase: TouchPhase::Ended, position: p, window: w, force: None, id: 7 });
        }
    }
    if run.generation >= 2 && a.took.iter().any(|n| n == "results-2") {
        report(&a);
        a.done_at = Some(t);
    }
}

fn measure(mut a: ResMut<Auto>, run: Option<Res<RaceRun>>) {
    let t = crate::now_ms();
    if let (Some(last), Some(run)) = (a.last_frame, &run) {
        if run.phase == RacePhase::Racing && !run.paused && a.hold.is_none() {
            let g = run.generation;
            a.frames.push((g, t - last));
        }
    }
    a.last_frame = Some(t);
}

fn report(a: &Auto) {
    for g in [1u32, 2] {
        let mut v: Vec<f64> = a.frames.iter().filter(|f| f.0 == g).map(|f| f.1).collect();
        if v.len() < 10 {
            continue;
        }
        // The first frames after a (re)start build meshes and compile shaders: skip them.
        let v2: Vec<f64> = v.split_off(v.len().min(30));
        let mut s = v2.clone();
        s.sort_by(|x, y| x.partial_cmp(y).unwrap());
        let mean = s.iter().sum::<f64>() / s.len() as f64;
        let p95 = s[((s.len() as f64 * 0.95) as usize).min(s.len() - 1)];
        info!("ringer: race fps run {g}: {:.1} (mean {:.2} ms, p95 {:.2} ms, worst {:.1} ms, {} frames)", 1000.0 / mean, mean, p95, s[s.len() - 1], s.len());
    }
    info!("ringer: race autoplay done: moments {:?}; checks {}", a.took, a.checks.len());
}
