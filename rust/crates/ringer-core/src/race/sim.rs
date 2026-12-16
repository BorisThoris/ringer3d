//! The downhill race's marble physics (port of `roblox/src/ReplicatedStorage/Ringer/RaceSim.luau`).
//!
//! Deterministic, fixed-step (60 Hz), plain arithmetic, so the client that races and the server
//! that checks the run get exactly the same result from the same inputs. On the track the marble
//! lives in track space (distance `s` along the path, offset `u` across it): gravity pulls it down
//! the slope and toward the low side of a bank, the turn's pull flings it outward, it rolls,
//! drags, bounces off walls, and boost pads push it. It leaves the track over a crest it is too
//! fast for, off an edge without a wall, into a gap, or when it jumps; in the air it flies in
//! world (track-origin) space until it lands back on any part of the course, or falls and
//! respawns. Units: studs and seconds.

use super::track::{Course, Frame, PathId, clamp, fmax, fmin};
use crate::jsmath;

pub const DT: f64 = 1.0 / 60.0;
/// Ticks per second.
pub const HZ: u32 = 60;
/// Marble radius, studs.
pub const R: f64 = 2.0;
/// A star is picked up within this of the marble's centre.
pub const STAR_R: f64 = 5.0;
/// Gravity, studs/s^2 (lighter than Roblox's 196 so it feels like a marble, not a rock).
pub const G: f64 = 110.0;
/// Sideways acceleration at full steer.
pub const STEER: f64 = 70.0;
/// Forward push (throttle > 0).
pub const PUSH: f64 = 22.0;
/// Braking (throttle < 0).
pub const BRAKE: f64 = 45.0;
/// Rolling resistance.
pub const ROLL: f64 = 3.0;
/// Rolling drag on the track, per (stud/s)^2.
pub const DRAG: f64 = 0.0042;
/// Much less in the air, so a jump carries its speed.
pub const AIR_DRAG: f64 = 0.0008;
pub const BOOST: f64 = 95.0;
/// Jump speed off the surface.
pub const JUMP: f64 = 34.0;
pub const WALL_BOUNCE: f64 = 0.35;
/// This far below the course is a fall.
pub const FALL: f64 = 120.0;
/// Sideways nudge in the air, to line up a landing.
pub const AIR_STEER: f64 = 28.0;

/// One tick's controls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    /// -1 (left) .. 1 (right).
    pub steer: f64,
    /// > 0 push, < 0 brake, 0 coast.
    pub throttle: f64,
    /// Jumps on the tick it goes down (held does nothing more).
    pub jump: bool,
    /// Back to the last checkpoint.
    pub respawn: bool,
}

/// What happened during a step (for sounds, effects and the HUD).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Bump,
    Jump,
    Land,
    Boost,
    Checkpoint,
    Respawn,
    Finish,
    /// Onto another path (a fork taken, or a branch rejoining main).
    Path(PathId),
    /// Picked up a star: its index in `Course::stars`.
    Star(usize),
}

#[derive(Clone, Debug)]
pub struct State {
    pub tick: u32,
    pub path: PathId,
    pub s: f64,
    pub u: f64,
    pub vs: f64,
    pub vu: f64,
    pub air: bool,
    /// Track-origin position and velocity while airborne (stale on the ground).
    pub px: f64,
    pub py: f64,
    pub pz: f64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    /// 0-based index into `Course::checkpoints` of the last one passed (Luau: 1-based).
    pub checkpoint: usize,
    pub finished: bool,
    pub finish_tick: u32,
    pub respawns: u32,
    pub last_jump: bool,
    pub air_ticks: u32,
    /// Which of `Course::stars` this run has picked up.
    pub stars: Vec<bool>,
    pub star_count: u32,
    /// What happened in the last step.
    pub events: Vec<Event>,
}

/// Where the marble is and which way it's going, in track-origin space (add
/// [`super::track::ORIGIN`] for the Roblox placement).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// The marble's centre.
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    /// The surface's up under the marble on the track; straight up in the air.
    pub up: [f64; 3],
    /// The track's direction under the marble (the last one it left from while airborne).
    pub forward: [f64; 3],
    pub air: bool,
    pub path: PathId,
    pub s: f64,
    pub u: f64,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    pub fn new() -> State {
        let course = Course::get();
        State {
            tick: 0,
            path: PathId::Main,
            s: course.checkpoints[0],
            u: 0.0,
            vs: 6.0,
            vu: 0.0,
            air: false,
            px: 0.0,
            py: 0.0,
            pz: 0.0,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            checkpoint: 0,
            finished: false,
            finish_tick: 0,
            respawns: 0,
            last_jump: false,
            air_ticks: 0,
            stars: vec![false; course.stars.len()],
            star_count: 0,
            events: Vec::new(),
        }
    }

    /// Finish time in seconds (meaningful once `finished`).
    pub fn finish_time(&self) -> f64 {
        self.finish_tick as f64 / 60.0
    }

    fn respawn(&mut self) {
        let course = Course::get();
        self.path = PathId::Main;
        self.s = course.checkpoints[self.checkpoint];
        self.u = 0.0;
        self.vs = 55.0; // back up to a rolling start, not a crawl
        self.vu = 0.0;
        self.air = false;
        self.air_ticks = 0;
        self.respawns += 1;
        self.events.push(Event::Respawn);
    }

    /// Where the marble's centre is, in track-origin space.
    pub fn position(&self) -> [f64; 3] {
        if self.air {
            return [self.px, self.py, self.pz];
        }
        let f = Course::get().path(self.path).frame(self.s);
        f.world(self.u, R)
    }

    /// Its speed, studs/s.
    pub fn speed(&self) -> f64 {
        if self.air {
            return jsmath::sqrt(self.vx * self.vx + self.vy * self.vy + self.vz * self.vz);
        }
        jsmath::sqrt(self.vs * self.vs + self.vu * self.vu)
    }

    /// Progress down the course, 0..1 (for the HUD and the ghosts' order), by main-path distance.
    pub fn progress(&self) -> f64 {
        let course = Course::get();
        let p = course.path(self.path);
        let mut s = self.s;
        if let (Some(fork), Some(merge)) = (p.fork, p.merge) {
            s = fork.s + (merge.s - fork.s) * (self.s / p.length);
        }
        clamp(s / course.finish, 0.0, 1.0)
    }

    /// The chase camera's position (track-origin space) for a marble at `pos` moving along
    /// `heading` (unit). On the ground it sits on the track itself, behind the marble (on the path
    /// it forked from, if that's further back), so it follows the bends instead of cutting through
    /// the walls on the inside of a curve; in the air it trails straight behind.
    pub fn chase_camera(&self, pos: [f64; 3], heading: [f64; 3]) -> [f64; 3] {
        let spd = self.speed();
        let back = 18.0 + spd * 0.06;
        let lift = 7.0 + spd * 0.02;
        if self.air {
            return [
                pos[0] - heading[0] * back,
                pos[1] - heading[1] * back + lift,
                pos[2] - heading[2] * back,
            ];
        }
        let course = Course::get();
        let mut p = course.path(self.path);
        let mut s = self.s - back;
        if s < 0.0 {
            if let Some(fork) = p.fork {
                p = course.path(fork.path);
                s += fork.s;
            }
        }
        let f = p.frame(fmax(0.0, s));
        let edge = fmax(0.0, f.w / 2.0 - 4.0);
        let w = f.world(clamp(self.u * 0.7, -edge, edge), 0.0);
        [w[0], w[1] + lift, w[2]]
    }

    /// The marble's pose for a renderer.
    pub fn pose(&self) -> Pose {
        let f = Course::get().path(self.path).frame(self.s);
        if self.air {
            Pose {
                position: [self.px, self.py, self.pz],
                velocity: [self.vx, self.vy, self.vz],
                up: [0.0, 1.0, 0.0],
                forward: f.tangent(),
                air: true,
                path: self.path,
                s: self.s,
                u: self.u,
            }
        } else {
            Pose {
                position: f.world(self.u, R),
                velocity: [
                    f.tx * self.vs + f.rx * self.vu,
                    f.ty * self.vs + f.ry * self.vu,
                    f.tz * self.vs + f.rz * self.vu,
                ],
                up: f.up(),
                forward: f.tangent(),
                air: false,
                path: self.path,
                s: self.s,
                u: self.u,
            }
        }
    }

    fn take_off(&mut self, f: &Frame, v_up: f64) {
        // Track-space velocity to world velocity, plus a push off the surface.
        self.vx = f.tx * self.vs + f.rx * self.vu + f.ux * v_up;
        self.vy = f.ty * self.vs + f.ry * self.vu + f.uy * v_up;
        self.vz = f.tz * self.vs + f.rz * self.vu + f.uz * v_up;
        self.px = f.x + f.rx * self.u + f.ux * R;
        self.py = f.y + f.ry * self.u + f.uy * R;
        self.pz = f.z + f.rz * self.u + f.uz * R;
        self.air = true;
        self.air_ticks = 0;
    }

    fn on_ground(&mut self, input: &Input) {
        let course = Course::get();
        let path = course.path(self.path);
        let f = path.frame(self.s);
        let dt = DT;
        // Gravity along the track and across it (the bank).
        let mut a_s = -G * f.ty;
        let mut a_u = -G * f.ry;
        // The turn: the frame's right vector swings as the track curves; the marble keeps going
        // straight, so relative to the track it is pushed toward the outside.
        let ahead = path.frame(fmin(path.length, self.s + 4.0));
        let turn =
            ((ahead.tx - f.tx) * f.rx + (ahead.ty - f.ty) * f.ry + (ahead.tz - f.tz) * f.rz) / 4.0;
        a_u -= turn * self.vs * self.vs;
        // The player.
        a_u += input.steer * STEER;
        if input.throttle > 0.0 {
            a_s += PUSH;
        } else if input.throttle < 0.0 && self.vs > 0.0 {
            a_s -= BRAKE;
        }
        if f.boost > 0.0 {
            a_s += BOOST;
            self.events.push(Event::Boost);
        }
        // Losses.
        let v = jsmath::sqrt(self.vs * self.vs + self.vu * self.vu);
        if v > 0.01 {
            let loss = ROLL + DRAG * v * v;
            a_s -= loss * self.vs / v;
            a_u -= loss * self.vu / v;
        }
        a_u -= self.vu * 1.6; // the marble's grip settles sideways sliding
        self.vs += a_s * dt;
        self.vu += a_u * dt;
        if self.vs < 0.0 && self.s < course.checkpoints[0] + 1.0 {
            self.vs = 0.0;
        }
        self.s += self.vs * dt;
        self.u += self.vu * dt;
        // Ends of the path: a branch rejoins the main path; the main path ends past the finish.
        if self.s >= path.length {
            if let Some(merge) = path.merge {
                self.path = merge.path;
                self.s = merge.s + (self.s - path.length);
                self.events.push(Event::Path(self.path));
                return;
            }
            self.s = path.length;
            self.vs = fmin(self.vs, 0.0);
        }
        if self.s < 0.0 {
            self.s = 0.0;
            self.vs = 0.0;
        }
        // Forks: crossing a branch's start on the right half of the track takes the branch.
        if self.path == PathId::Main {
            for id in PathId::ORDER {
                let b = course.path(id);
                if let Some(fork) = b.fork {
                    if fork.path == PathId::Main
                        && self.s >= fork.s
                        && self.s - self.vs * dt < fork.s
                        && self.u > 1.0
                    {
                        self.path = id;
                        self.s = fmax(0.0, self.s - fork.s);
                        // The branch starts on the main path's centre line: the marble keeps its
                        // place across.
                        self.vu *= 0.2; // the branch's entry lines the marble up
                        self.events.push(Event::Path(id));
                        return;
                    }
                }
            }
        }
        let p2 = course.path(self.path);
        let g = p2.frame(self.s);
        // No floor here: into the gap.
        if !g.floor {
            self.take_off(&g, 0.0);
            return;
        }
        // Walls stop the marble's side (it bounces); with no wall it rolls off once its centre
        // passes the edge.
        if g.walls && self.u.abs() > g.w / 2.0 - R {
            let half = g.w / 2.0 - R;
            self.u = clamp(self.u, -half, half);
            self.vu = -self.vu * WALL_BOUNCE;
            self.vs *= 0.985;
            self.events.push(Event::Bump);
        } else if !g.walls && self.u.abs() > g.w / 2.0 {
            self.take_off(&g, 0.0);
            return;
        }
        // Over a crest faster than gravity can hold it: airborne. The bend is measured over 16
        // studs so the small kinks where spline pieces meet don't launch it.
        let back = p2.frame(fmax(0.0, self.s - 8.0));
        let up = p2.frame(fmin(p2.length, self.s + 8.0));
        let bend =
            ((up.tx - back.tx) * g.ux + (up.ty - back.ty) * g.uy + (up.tz - back.tz) * g.uz) / 16.0;
        if bend < 0.0 && -bend * self.vs * self.vs > G * g.uy * 1.1 + 12.0 {
            self.take_off(&g, 0.0);
            return;
        }
        // Jump.
        if input.jump && !self.last_jump {
            self.take_off(&g, JUMP);
            self.events.push(Event::Jump);
        }
    }

    /// Land on `id` if the marble is over its floor near the surface.
    fn try_land(&mut self, id: PathId, s0: f64, s1: f64) -> bool {
        let p = Course::get().path(id);
        let (s, u, h, along) = p.nearest(self.px, self.py, self.pz, s0, s1);
        let f = p.frame(s);
        // Down to 12 studs under a landing's surface still counts: the marble catches the lip and
        // pops up onto it, instead of dying on the edge.
        if f.floor && along < super::track::STEP && u.abs() <= f.w / 2.0 && h <= R && h > -12.0 {
            self.path = id;
            self.s = s;
            self.u = u;
            self.vs = self.vx * f.tx + self.vy * f.ty + self.vz * f.tz;
            self.vu = (self.vx * f.rx + self.vy * f.ry + self.vz * f.rz) * 0.5;
            self.air = false;
            self.events.push(Event::Land);
            return true;
        }
        false
    }

    fn in_air(&mut self, input: &Input) {
        let course = Course::get();
        let dt = DT;
        self.air_ticks += 1;
        self.vy -= G * dt;
        // Air control: steer pushes sideways to the horizontal heading.
        let (hx, hz) = (self.vx, self.vz);
        let hm = jsmath::sqrt(hx * hx + hz * hz);
        if hm > 1.0 && input.steer != 0.0 {
            self.vx += (-hz / hm) * input.steer * AIR_STEER * dt;
            self.vz += (hx / hm) * input.steer * AIR_STEER * dt;
        }
        let v = jsmath::sqrt(self.vx * self.vx + self.vy * self.vy + self.vz * self.vz);
        let k = 1.0 - AIR_DRAG * v * dt;
        self.vx *= k;
        self.vy *= k;
        self.vz *= k;
        self.px += self.vx * dt;
        self.py += self.vy * dt;
        self.pz += self.vz * dt;
        // Landing: the nearest point on the current path near where it left, then on any path.
        if self.air_ticks > 3 {
            // On its own path, only where it took off or further on (s holds the take-off point).
            if self.try_land(self.path, self.s - 4.0, self.s + 600.0) {
                return;
            }
            for id in PathId::ORDER {
                if id != self.path && self.try_land(id, 0.0, course.path(id).length) {
                    return;
                }
            }
        }
        // Fallen far below the course, or flying for too long: back to the last checkpoint.
        let p = course.path(self.path);
        let (_, _, h, _) = p.nearest(self.px, self.py, self.pz, self.s - 40.0, self.s + 600.0);
        if h < -FALL || self.air_ticks > 60 * 8 {
            self.respawn();
        }
    }

    /// Advance one fixed step with this input.
    pub fn advance(&mut self, input: &Input) {
        self.events.clear();
        if self.finished {
            return;
        }
        self.tick += 1;
        if input.respawn {
            self.respawn();
        } else if self.air {
            self.in_air(input);
        } else {
            self.on_ground(input);
        }
        self.last_jump = input.jump;
        let course = Course::get();
        // Stars: picked up when the marble passes through one.
        let (x, y, z) = if self.air {
            (self.px, self.py, self.pz)
        } else {
            let f = course.path(self.path).frame(self.s);
            (
                f.x + f.rx * self.u + f.ux * R,
                f.y + f.ry * self.u + f.uy * R,
                f.z + f.rz * self.u + f.uz * R,
            )
        };
        for (i, star) in course.stars.iter().enumerate() {
            let (dx, dy, dz) = (star.x - x, star.y - y, star.z - z);
            if !self.stars[i] && dx * dx + dy * dy + dz * dz < STAR_R * STAR_R {
                self.stars[i] = true;
                self.star_count += 1;
                self.events.push(Event::Star(i));
            }
        }
        // Checkpoints and the finish, by main-path distance.
        if self.path == PathId::Main && !self.air {
            if let Some(&nxt) = course.checkpoints.get(self.checkpoint + 1) {
                if self.s >= nxt {
                    self.checkpoint += 1;
                    self.events.push(Event::Checkpoint);
                }
            }
            if self.s >= course.finish {
                self.finished = true;
                self.finish_tick = self.tick;
                self.events.push(Event::Finish);
            }
        }
    }

    /// Advance one fixed step and return the marble's pose after it.
    pub fn step(&mut self, input: &Input) -> Pose {
        self.advance(input);
        self.pose()
    }
}
