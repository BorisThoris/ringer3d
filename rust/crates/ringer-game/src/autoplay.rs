//! `--autoplay` (`?autoplay=1` on the web): plays the person's side of a match by injecting
//! synthetic input messages into the app (the same `CursorMoved` / `MouseButtonInput` /
//! `TouchInput` messages the window produces), alternating mouse and touch, and never touching
//! the desktop. It takes screenshots at three moments (aiming, mid-shot, result), measures the
//! frame rate, checks the match against ringer-core run directly, then taps "Play again".

use std::collections::VecDeque;

use bevy::{
    input::{
        ButtonState,
        mouse::{MouseButton, MouseButtonInput},
        touch::{TouchInput, TouchPhase},
    },
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
    ui::{ComputedNode, UiGlobalTransform},
    window::CursorMoved,
};
use ringer_core::{Phase, Shot, physics::placement_point, world};

use crate::hud::PlayAgainButton;
use crate::input::{FULL_PULL, Gesture, ground_point};
use crate::session::{HUMAN, Session, SessionSet, replay_direct, shooter_spot};
use crate::view::MainCam;

#[derive(Clone, Copy, Debug)]
enum Step {
    Move(Vec2),
    Down(Vec2),
    Up(Vec2),
    Wait(u32),
    /// Hold for this long (s): wall-ish time, so a page screenshot lands inside it.
    Hold(f64),
    HoldUntil(f64),
    Moment(&'static str),
}

#[derive(Resource, Default)]
struct Auto {
    queue: VecDeque<Step>,
    touch: bool,
    human_turns: u32,
    /// When the person's current chance to aim began (s), and whether it has been placed.
    aim_since: Option<f64>,
    placed: bool,
    key: (usize, u32, bool),
    shots_seen: usize,
    rolling_since: Option<f64>,
    took: Vec<&'static str>,
    over_at: Option<f64>,
    checked: bool,
    tapped_at: Option<f64>,
    generation: u32,
    done_at: Option<f64>,
    frames: Vec<(u8, f64)>,
    /// Last time the match moved on (a shot, the end): the watchdog's clock.
    progress: (usize, f64),
    last_frame: Option<f64>,
    worst_bot_frame: f64,
    /// The camera's last position and how many frames it has held still: a drag is planned
    /// only on a settled camera, so the pixels still mean the same table spot at the press.
    cam_last: Option<Vec3>,
    cam_still: u32,
}

pub struct AutoplayPlugin;

impl Plugin for AutoplayPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Auto::default()).add_systems(PreUpdate, inject).add_systems(Update, (plan, measure).after(SessionSet));
    }
}

fn now(time: &Time) -> f64 {
    time.elapsed_secs_f64()
}

/// Feed one queued step per frame, as the window would.
#[allow(clippy::too_many_arguments)]
fn inject(
    mut a: ResMut<Auto>,
    mut cursor: MessageWriter<CursorMoved>,
    mut buttons: MessageWriter<MouseButtonInput>,
    mut touches: MessageWriter<TouchInput>,
    mut commands: Commands,
    cfg: Res<crate::Config>,
    stats: Res<crate::Stats>,
    time: Res<Time>,
) {
    let Some(step) = a.queue.pop_front() else { return };
    let t = now(&time);
    let w = Entity::PLACEHOLDER;
    let touch = a.touch;
    match step {
        Step::Move(p) if touch => {
            touches.write(TouchInput { phase: TouchPhase::Moved, position: p, window: w, force: None, id: 1 });
        }
        Step::Move(p) => {
            cursor.write(CursorMoved { window: w, position: p, delta: None });
        }
        Step::Down(p) if touch => {
            touches.write(TouchInput { phase: TouchPhase::Started, position: p, window: w, force: None, id: 1 });
        }
        Step::Down(_) => {
            buttons.write(MouseButtonInput { button: MouseButton::Left, state: ButtonState::Pressed, window: w });
        }
        Step::Up(p) if touch => {
            touches.write(TouchInput { phase: TouchPhase::Ended, position: p, window: w, force: None, id: 1 });
        }
        Step::Up(_) => {
            buttons.write(MouseButtonInput { button: MouseButton::Left, state: ButtonState::Released, window: w });
        }
        Step::Wait(n) => {
            if n > 1 {
                a.queue.push_front(Step::Wait(n - 1));
            }
        }
        Step::Hold(d) => a.queue.push_front(Step::HoldUntil(t + d)),
        Step::HoldUntil(end) => {
            if t < end {
                a.queue.push_front(Step::HoldUntil(end));
            }
        }
        Step::Moment(name) => {
            info!("ringer: moment {name}");
            a.took.push(name);
            if let (Some(out), Some(target)) = (&cfg.out, &stats.target) {
                commands.spawn(Screenshot::image(target.clone())).observe(save_to_disk(format!("{out}/{name}-native.png")));
            }
        }
    }
}

/// A press, a drag in `n` moves, an optional hold, a release (mouse moves first to the press).
fn drag(q: &mut VecDeque<Step>, from: Vec2, to: Vec2, n: u32, hold: u32, moment: Option<&'static str>, touch: bool) {
    if !touch {
        q.push_back(Step::Move(from));
    }
    q.push_back(Step::Down(from));
    for i in 1..=n {
        q.push_back(Step::Move(from.lerp(to, i as f32 / n as f32)));
    }
    if let Some(m) = moment {
        q.push_back(Step::Hold(0.4));
        q.push_back(Step::Moment(m));
        q.push_back(Step::Hold(1.5));
    }
    if hold > 0 {
        q.push_back(Step::Wait(hold));
    }
    q.push_back(Step::Up(to));
}

/// Where to knuckle down on the person's k-th turn: a little off the seat, both ways.
fn place_for(seat_angle: f64, k: u32) -> f64 {
    seat_angle + [0.32, -0.28, 0.18, -0.12, 0.08][k as usize % 5]
}

/// The pull-back that makes `shot`: press ahead of the shooter along the aim, drag back toward
/// the camera until the on-screen length gives the power.
fn pull_for(cam: &Camera, gt: &GlobalTransform, spot: Vec2, shot: &Shot, short: f32) -> Option<(Vec2, Vec2)> {
    let dir = Vec2::new(shot.aim_angle.cos() as f32, shot.aim_angle.sin() as f32);
    let px = |g: Vec2| cam.world_to_viewport(gt, Vec3::new(g.x, 0.0, g.y)).ok();
    let g0 = spot + dir * 1.2;
    let p0 = px(g0)?;
    let want = shot.power as f32 * FULL_PULL * short;
    let (mut lo, mut hi) = (0.0f32, 12.0f32);
    for _ in 0..40 {
        let mid = (lo + hi) * 0.5;
        let len = px(g0 - dir * mid).map(|p| p.distance(p0)).unwrap_or(f32::MAX);
        if len < want { lo = mid } else { hi = mid }
    }
    let p1 = px(g0 - dir * lo)?;
    // Re-read the drag through the same ground mapping the game uses.
    ground_point(cam, gt, p1)?;
    Some((p0, p1))
}

#[allow(clippy::too_many_arguments)]
fn plan(
    mut a: ResMut<Auto>,
    mut s: ResMut<Session>,
    g: Res<Gesture>,
    time: Res<Time>,
    cfg: Res<crate::Config>,
    cams: Query<(&Camera, &GlobalTransform), With<MainCam>>,
    play: Query<(&ComputedNode, &UiGlobalTransform), With<PlayAgainButton>>,
    mut exit: MessageWriter<AppExit>,
    table: Option<Res<crate::scene_ready::SceneReady>>,
) {
    let t = now(&time);
    if let Some(d) = a.done_at {
        if cfg.out.is_some() && t - d > 1.5 {
            exit.write(AppExit::Success);
        }
        return;
    }
    // Watchdog: no new shot for 120 s (or no end) means the autoplay is stuck. Say so and stop.
    if s.shots.len() != a.progress.0 || s.m.phase == Phase::GameOver {
        a.progress = (s.shots.len(), t);
    } else if t - a.progress.1 > 120.0 {
        error!("ringer: autoplay STUCK: phase {:?} current {} first {} shots {} queue {} gesture {}", s.m.phase, s.m.current, s.m.first_shot_of_turn, s.shots.len(), a.queue.len(), g.active());
        if cfg.out.is_some() {
            exit.write(AppExit::error());
        }
        a.done_at = Some(f64::INFINITY);
        return;
    }
    if !a.queue.is_empty() || g.active() {
        return;
    }
    let Ok((cam, gt)) = cams.single() else { return };
    let Some(view) = cam.logical_viewport_size() else { return };
    let short = view.x.min(view.y);
    let cam_pos = gt.translation();
    if a.cam_last.is_some_and(|p| p.distance(cam_pos) < 1e-4) {
        a.cam_still += 1;
    } else {
        a.cam_still = 0;
    }
    a.cam_last = Some(cam_pos);

    // A restart (the "Play again" tap) ends the run.
    if a.tapped_at.is_some() && s.generation != a.generation {
        info!("ringer: play again ok (new match, generation {})", s.generation);
        a.done_at = Some(t);
        report(&a);
        return;
    }

    let key = (s.m.current, s.m.shots_taken, s.m.first_shot_of_turn);
    if key != a.key || s.m.phase != Phase::Aim {
        a.aim_since = None;
        if key != a.key {
            a.placed = false;
        }
        a.key = key;
    }

    match s.m.phase {
        Phase::GameOver => {
            let over = *a.over_at.get_or_insert(t);
            if !a.checked {
                a.checked = true;
                let direct = replay_direct(&s.setup, &s.shots);
                let ok = direct.hash() == s.m.hash();
                info!("ringer: final hash {}", s.m.hash());
                info!("ringer: core replay hash {} ({})", direct.hash(), if ok { "MATCH" } else { "MISMATCH" });
                if !ok {
                    crate::outcome::note_failure("autoplay core replay hash MISMATCH");
                }
                info!("ringer: scores {:?} winners {:?} shots {}", s.m.scores, s.m.winners, s.shots.len());
                let log: Vec<String> = s.shots.iter().map(|(seat, q)| format!("[{seat},{},{},{},{}]", q.place_angle, q.aim_angle, q.power, q.spin)).collect();
                info!("ringer: shot log [{}]", log.join(","));
            }
            if !a.took.contains(&"result") && t - over > 2.5 {
                a.queue.push_back(Step::Moment("result"));
            } else if a.took.contains(&"result") && a.tapped_at.is_none() && t - over > 4.0 {
                if let Some((node, tr)) = play.iter().next() {
                    let p = tr.translation * node.inverse_scale_factor();
                    a.touch = !a.touch;
                    let touch = a.touch;
                    a.generation = s.generation;
                    a.tapped_at = Some(t);
                    info!("ringer: tapping Play again by {} at {:.0},{:.0}", if touch { "touch" } else { "mouse" }, p.x, p.y);
                    drag(&mut a.queue, p, p, 1, 2, None, touch);
                }
            }
        }
        Phase::Rolling => {
            let since = *a.rolling_since.get_or_insert(t);
            // Mid-shot: hold the first shot of the person's for the screenshot (results unchanged).
            if !a.took.contains(&"mid") && s.shots.last().is_some_and(|(seat, _)| *seat == HUMAN) && t - since > 0.55 {
                s.paused = true;
                a.queue.push_back(Step::Hold(0.2));
                a.queue.push_back(Step::Moment("mid"));
                a.queue.push_back(Step::Hold(1.5));
            } else if s.paused && a.took.contains(&"mid") {
                s.paused = false;
            }
        }
        Phase::Aim => {
            a.rolling_since = None;
            if s.m.current != HUMAN {
                return;
            }
            // The table isn't drawn yet (scene_ready.rs): the person waits.
            if !crate::scene_ready::SceneReady::is_ready(table.as_deref()) {
                a.aim_since = None;
                return;
            }
            let since = *a.aim_since.get_or_insert(t);
            if t - since < 1.6 || a.cam_still < 3 {
                return;
            }
            let seat = s.m.seat_angle(HUMAN);
            let (sx, sz) = shooter_spot(&s.m, s.place_angle);
            let spot = Vec2::new(sx as f32, sz as f32);
            if s.can_place() && !a.placed {
                // Slide the shooter along the lag line by dragging it.
                let target = place_for(seat, a.human_turns);
                let from = cam.world_to_viewport(gt, Vec3::new(spot.x, world::SHOOTER_RADIUS as f32, spot.y)).ok();
                let mut pts = Vec::new();
                for i in 1..=10 {
                    let ang = s.place_angle + (target - s.place_angle) * i as f64 / 10.0;
                    let (x, z) = placement_point(ang);
                    if let Ok(p) = cam.world_to_viewport(gt, Vec3::new(x as f32, 0.0, z as f32)) {
                        pts.push(p);
                    }
                }
                a.placed = true;
                if let (Some(from), Some(&last)) = (from, pts.last()) {
                    a.touch = !a.touch;
                    let touch = a.touch;
                    if !touch {
                        a.queue.push_back(Step::Move(from));
                    }
                    a.queue.push_back(Step::Down(from));
                    for p in pts {
                        a.queue.push_back(Step::Move(p));
                    }
                    a.queue.push_back(Step::Up(last));
                    info!("ringer: autoplay places by {} to {:.3}", if touch { "touch" } else { "mouse" }, target);
                }
                a.aim_since = Some(t);
                return;
            }
            let mut shot = crate::session::autopilot_shot(&s.m);
            shot.place_angle = s.place_angle;
            // Aim from where the shooter now is.
            if let Some(n) = s.m.layout.targets.iter().min_by(|p, q| {
                let dp = (p.x - sx).hypot(p.z - sz);
                let dq = (q.x - sx).hypot(q.z - sz);
                dp.partial_cmp(&dq).unwrap()
            }) {
                shot.aim_angle = (n.z - sz).atan2(n.x - sx);
            }
            if let Some((p0, p1)) = pull_for(cam, gt, spot, &shot, short) {
                a.touch = !a.touch;
                let touch = a.touch;
                let first = a.human_turns == 0;
                a.human_turns += 1;
                info!("ringer: autoplay pulls by {} aim {:.3} power {:.2}", if touch { "touch" } else { "mouse" }, shot.aim_angle, shot.power);
                drag(&mut a.queue, p0, p1, 14, 6, if first { Some("aim") } else { None }, touch);
                a.aim_since = Some(t);
            }
        }
    }
    a.shots_seen = s.shots.len();
}

/// Frame times by phase (0 aim, 1 rolling, 2 result), after the first two seconds.
fn measure(mut a: ResMut<Auto>, s: Res<Session>, time: Res<Time>) {
    let t = crate::now_ms();
    if let Some(last) = a.last_frame {
        if time.elapsed_secs() > 2.0 {
            let ph = match s.m.phase {
                Phase::Aim => 0,
                Phase::Rolling => 1,
                Phase::GameOver => 2,
            };
            let dt = t - last;
            a.frames.push((ph, dt));
            if ph == 0 && s.m.current != HUMAN && dt > a.worst_bot_frame {
                a.worst_bot_frame = dt;
            }
        }
    }
    a.last_frame = Some(t);
}

fn report(a: &Auto) {
    let names = ["aim", "rolling", "result"];
    let mut all = 0.0;
    for (i, n) in names.iter().enumerate() {
        let v: Vec<f64> = a.frames.iter().filter(|f| f.0 == i as u8).map(|f| f.1).collect();
        if v.is_empty() {
            continue;
        }
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        let mut sorted = v.clone();
        sorted.sort_by(|x, y| x.partial_cmp(y).unwrap());
        let p95 = sorted[((sorted.len() as f64 * 0.95) as usize).min(sorted.len() - 1)];
        info!("ringer: fps {n} {:.1} (mean {:.2} ms, p95 {:.2} ms, {} frames)", 1000.0 / mean, mean, p95, v.len());
        all += v.iter().sum::<f64>();
    }
    if !a.frames.is_empty() {
        info!("ringer: fps overall {:.1} over {} frames; worst frame while the bot thinks {:.1} ms", 1000.0 * a.frames.len() as f64 / all, a.frames.len(), a.worst_bot_frame);
    }
}
