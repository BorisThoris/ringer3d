//! Bots (port of the TS `src/ai/bot.ts` and `profiles.ts`). Bots play fair: they see only the
//! marbles on the table, produce the same `Shot` a person does, and their hand shakes. They
//! think by playing candidate shots on the real sim. Skill changes how many they try, whether
//! they double-check, and how steady the hand is.
//!
//! `BotPlanner` thinks in slices, so the game can spread it over frames (the web build has no
//! threads): `think(budget)` imagines up to `budget` whole shots; `think_steps(steps)` goes finer
//! and runs at most `steps` physics steps of the imagined shot in hand (one imagined shot can
//! take ~150 ms on the web, which was the hitch). Either way the draws from the shared rng happen
//! in the TS order (a careful re-check draws its tremor, imagines it, draws the next), so a bot
//! picks the same shot on every peer, in every port and at every slicing (`tests/bot.rs`).

use std::f64::consts::PI;

use crate::jsmath as m;
use crate::physics::{Layout, LayoutMarble, ShotSim, is_outside_ring, placement_point};
use crate::rng::{Rng, hash_string};
use crate::types::{Piece, Shot, SurfaceParams, world};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotProfile {
    pub id: &'static str,
    pub label: &'static str,
    /// Std-dev of aim error in degrees. A steady human thumb is about 0.6-1.5.
    pub aim_error_deg: f64,
    /// Std-dev of power error as a fraction of intended power.
    pub power_error: f64,
    /// How many candidate shots to imagine before choosing.
    pub candidates: usize,
    /// Considers backspin "stick" shots to keep the shooter in the ring.
    pub uses_spin: bool,
    /// Weight on leaving the shooter well placed for the next shot.
    pub positional: f64,
    /// Chance per shot of a "brain fade": picks a random decent candidate instead of the best.
    pub blunder: f64,
    /// Cosmetic thinking time (ms) so bots feel like opponents rather than machines.
    pub think_ms: (u32, u32),
}

const fn prof(id: &'static str, label: &'static str, aim_error_deg: f64, power_error: f64, candidates: usize, uses_spin: bool, positional: f64, blunder: f64, think_ms: (u32, u32)) -> BotProfile {
    BotProfile { id, label, aim_error_deg, power_error, candidates, uses_spin, positional, blunder, think_ms }
}

pub const BOT_PROFILES: [BotProfile; 8] = [
    prof("rookie", "Rookie", 10.0, 0.26, 6, false, 0.0, 0.55, (700, 1500)),
    prof("novice", "Novice", 6.5, 0.17, 11, false, 0.08, 0.38, (700, 1500)),
    prof("casual", "Casual", 4.2, 0.11, 18, false, 0.2, 0.2, (700, 1400)),
    prof("regular", "Regular", 3.4, 0.095, 24, true, 0.35, 0.15, (750, 1500)),
    prof("skilled", "Skilled", 2.8, 0.08, 30, true, 0.5, 0.1, (800, 1600)),
    prof("expert", "Expert", 1.8, 0.05, 56, true, 0.85, 0.04, (900, 1700)),
    prof("master", "Master", 1.75, 0.049, 64, true, 0.95, 0.04, (1000, 1900)),
    prof("legend", "Legend", 0.55, 0.016, 160, true, 1.4, 0.0, (1100, 2000)),
];

pub fn bot_profile(id: &str) -> Option<&'static BotProfile> {
    BOT_PROFILES.iter().find(|p| p.id == id)
}

/// The rng a bot uses for one shot: from the match seed, so every peer's bot agrees.
pub fn bot_rng(match_seed: u32, shots_taken: u32, seat: usize) -> Rng {
    Rng::new(hash_string(&format!("{match_seed}:{shots_taken}:{seat}")))
}

#[derive(Clone, Debug)]
pub struct BotContext {
    pub layout: Layout,
    pub first_shot_of_turn: bool,
    pub seat_angle: f64,
    pub surface: SurfaceParams,
    pub pieces: Vec<Piece>,
}

#[derive(Clone, Copy, Debug)]
struct Candidate {
    shot: Shot,
    prior: f64,
    value: f64,
}

const TAU: f64 = PI * 2.0;

fn place_r() -> f64 {
    world::RING_RADIUS + world::SHOOTER_RADIUS + 0.02
}

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    b.min(a.max(v))
}

fn sort_desc(v: &mut [Candidate], key: impl Fn(&Candidate) -> f64) {
    // Stable, like JS Array.prototype.sort.
    v.sort_by(|a, b| key(b).partial_cmp(&key(a)).unwrap_or(std::cmp::Ordering::Equal));
}

#[derive(Clone, Copy)]
enum Stage {
    Imagine(usize),
    /// Candidate `i` of the careful re-check, `sub` tremors (of 2) imagined so far, their sum
    /// (starting from the candidate's own value).
    Careful { i: usize, sub: u8, sum: f64 },
    Done(Shot),
}

/// A bot's think, one imagined shot (or a few physics steps of one) at a time.
pub struct BotPlanner {
    ctx: BotContext,
    profile: BotProfile,
    rng: Rng,
    pool: Vec<Candidate>,
    stage: Stage,
    /// The imagined shot in hand when `think_steps` ran out of steps mid-shot.
    sim: Option<ShotSim>,
}

impl BotPlanner {
    pub fn new(ctx: BotContext, profile: BotProfile, mut rng: Rng) -> Self {
        let mut cands = generate_candidates(&ctx, &profile, &mut rng);
        sort_desc(&mut cands, |c| c.prior);
        cands.truncate(profile.candidates.max(4));
        BotPlanner { ctx, profile, rng, pool: cands, stage: Stage::Imagine(0), sim: None }
    }

    /// How many re-checked favourites a careful player looks at.
    fn careful(&self) -> usize {
        (m::round(self.profile.positional * 5.0) as usize).min(self.pool.len())
    }

    /// Think on for at most `steps` physics steps (starting an imagined shot costs one).
    /// Returns the chosen shot once the think is over; same shot as `think` and
    /// `plan_bot_shot`, whatever the slicing.
    pub fn think_steps(&mut self, steps: usize) -> Option<Shot> {
        let mut left = steps.max(1);
        loop {
            if let Stage::Done(s) = self.stage {
                return Some(s);
            }
            if let Some(sim) = self.sim.as_mut() {
                while !sim.done {
                    if left == 0 {
                        return None;
                    }
                    sim.step();
                    left -= 1;
                }
                let v = score(sim, &self.profile);
                self.sim = None;
                self.imagined(v);
                continue;
            }
            match self.stage {
                Stage::Done(_) => {}
                Stage::Imagine(i) if i >= self.pool.len() => {
                    sort_desc(&mut self.pool, |c| c.value);
                    self.stage = Stage::Careful { i: 0, sub: 0, sum: 0.0 };
                }
                Stage::Careful { i, .. } if i >= self.careful() => {
                    if self.careful() > 0 {
                        sort_desc(&mut self.pool, |c| c.value);
                    }
                    let shot = self.pick();
                    self.stage = Stage::Done(shot);
                }
                Stage::Imagine(i) => {
                    if left == 0 {
                        return None;
                    }
                    self.sim = Some(start_sim(&self.ctx, &self.pool[i].shot));
                    left -= 1;
                }
                Stage::Careful { i, sub, .. } => {
                    if left == 0 {
                        return None;
                    }
                    if sub == 0 {
                        self.stage = Stage::Careful { i, sub, sum: self.pool[i].value };
                    }
                    let j = jitter(&self.pool[i].shot, &self.profile, &mut self.rng);
                    self.sim = Some(start_sim(&self.ctx, &j));
                    left -= 1;
                }
            }
        }
    }

    /// An imagined shot (stepped) has its value: file it where `think` would have.
    fn imagined(&mut self, v: f64) {
        match self.stage {
            Stage::Imagine(i) => {
                self.pool[i].value = v;
                self.stage = Stage::Imagine(i + 1);
            }
            Stage::Careful { i, sub, sum } => {
                let sum = sum + v;
                if sub + 1 >= 2 {
                    self.pool[i].value = sum / 3.0;
                    self.stage = Stage::Careful { i: i + 1, sub: 0, sum: 0.0 };
                } else {
                    self.stage = Stage::Careful { i, sub: sub + 1, sum };
                }
            }
            Stage::Done(_) => {}
        }
    }

    /// Imagine up to `budget` shots. Returns the chosen shot once the think is over.
    pub fn think(&mut self, budget: usize) -> Option<Shot> {
        // A shot left half-imagined by `think_steps`, or a careful re-check it left half done,
        // finishes on the stepped road first.
        if self.sim.is_some() || matches!(self.stage, Stage::Careful { sub: 1, .. }) {
            while self.sim.is_some() || matches!(self.stage, Stage::Careful { sub: 1, .. }) {
                if let Some(s) = self.think_steps(usize::MAX) {
                    return Some(s);
                }
            }
        }
        let mut left = budget.max(1);
        loop {
            match self.stage {
                Stage::Done(s) => return Some(s),
                Stage::Imagine(i) => {
                    if i >= self.pool.len() {
                        sort_desc(&mut self.pool, |c| c.value);
                        self.stage = Stage::Careful { i: 0, sub: 0, sum: 0.0 };
                        continue;
                    }
                    if left == 0 {
                        return None;
                    }
                    self.pool[i].value = imagine(&self.ctx, &self.pool[i].shot, &self.profile);
                    left -= 1;
                    self.stage = Stage::Imagine(i + 1);
                }
                Stage::Careful { i, .. } => {
                    // Careful players also ask "what if my thumb slips a little?" on their
                    // favourite shots; how many grows with skill.
                    let careful = self.careful();
                    if i >= careful {
                        if careful > 0 {
                            sort_desc(&mut self.pool, |c| c.value);
                        }
                        let shot = self.pick();
                        self.stage = Stage::Done(shot);
                        continue;
                    }
                    if left == 0 {
                        return None;
                    }
                    let c = self.pool[i];
                    let mut sum = c.value;
                    for _ in 0..2 {
                        let j = jitter(&c.shot, &self.profile, &mut self.rng);
                        sum += imagine(&self.ctx, &j, &self.profile);
                    }
                    self.pool[i].value = sum / 3.0;
                    left = left.saturating_sub(2);
                    self.stage = Stage::Careful { i: i + 1, sub: 0, sum: 0.0 };
                }
            }
        }
    }

    fn pick(&mut self) -> Shot {
        let mut pick = self.pool[0];
        if self.rng.next() < self.profile.blunder {
            let n = (m::floor(self.pool.len() as f64 * 0.4) as usize).max(1);
            pick = self.pool[self.rng.int(n)];
        }
        jitter(&pick.shot, &self.profile, &mut self.rng)
    }
}

/// Plan a shot in one go (headless runs, tests, native threads).
pub fn plan_bot_shot(ctx: BotContext, profile: &BotProfile, rng: Rng) -> Shot {
    let mut p = BotPlanner::new(ctx, *profile, rng);
    loop {
        if let Some(s) = p.think(usize::MAX) {
            return s;
        }
    }
}

/// Human hand tremor, applied to the intended shot before it is sent.
fn jitter(s: &Shot, p: &BotProfile, rng: &mut Rng) -> Shot {
    let aim_err = (p.aim_error_deg * PI) / 180.0;
    let place_angle = s.place_angle + rng.gaussian() * aim_err * 0.25;
    let aim_angle = s.aim_angle + rng.gaussian() * aim_err;
    let power = clamp(s.power * (1.0 + rng.gaussian() * p.power_error), 0.05, 1.0);
    let spin = clamp(s.spin + rng.gaussian() * 0.08, -1.0, 1.0);
    Shot { place_angle, aim_angle, power, spin }
}

fn generate_candidates(ctx: &BotContext, p: &BotProfile, rng: &mut Rng) -> Vec<Candidate> {
    let mut out = Vec::new();
    let rt = world::TARGET_RADIUS;
    let rs = world::SHOOTER_RADIUS;
    let others = &ctx.layout.targets;
    let powers = [0.42, 0.55, 0.7, 0.85, 1.0];
    let spins: &[f64] = if p.uses_spin { &[0.0, -0.7] } else { &[0.0] };
    let fixed_origin = if !ctx.first_shot_of_turn { ctx.layout.shooter } else { None };

    for t in others {
        let dist = m::hypot2(t.x, t.z);
        let base_exit = if dist > 0.05 { m::atan2(t.z, t.x) } else { rng.range(0.0, TAU) };
        for off in [0.0, -0.4, 0.4] {
            let ea = base_exit + off;
            let ex = m::cos(ea);
            let ez = m::sin(ea);
            let gx = t.x - ex * (rt + rs);
            let gz = t.z - ez * (rt + rs);

            let mut origins: Vec<(f64, f64, f64)> = Vec::new();
            if let Some(o) = fixed_origin {
                origins.push((o.x, o.z, ctx.seat_angle));
            } else if let Some(s) = ray_circle(gx, gz, -ex, -ez, place_r()) {
                // Knuckle down directly behind the ghost ball, plus cut-shot spots.
                let ox = gx - ex * s;
                let oz = gz - ez * s;
                let pa = m::atan2(oz, ox);
                for d in [0.0, -0.18, 0.18, -0.45, 0.45] {
                    let (px, pz) = placement_point(pa + d);
                    origins.push((px, pz, pa + d));
                }
            }

            for (ox, oz, place) in origins {
                let ax = gx - ox;
                let az = gz - oz;
                let travel = m::hypot2(ax, az);
                if travel < 1e-3 {
                    continue;
                }
                let aim = m::atan2(az, ax);
                let cut = wrap(aim - ea).abs();
                if cut > 1.15 {
                    continue; // too thin to move it meaningfully
                }
                let blocked = path_blocked(ox, oz, gx, gz, others, t.id) || obstacle_on_path(ox, oz, gx, gz, &ctx.pieces, rs);
                // A wall or bumper between the mib and the ring line will stop it leaving.
                let exit_blocked = obstacle_on_path(t.x, t.z, t.x + ex * (world::RING_RADIUS + 0.5), t.z + ez * (world::RING_RADIUS + 0.5), &ctx.pieces, rt);
                // Distance the target must travel to leave the ring along the exit line.
                let to_edge = world::RING_RADIUS - (t.x * ex + t.z * ez) + rt;
                for &pw in &powers {
                    for &sp in spins {
                        let needed = 0.25 + 0.05 * travel + (0.06 * to_edge) / 0.2f64.max(m::cos(cut));
                        let power_fit = -(pw - 1.0f64.min(needed + 0.25)).abs();
                        let prior = 3.0 - cut * 2.0 - if blocked { 4.0 } else { 0.0 } - if exit_blocked { 2.0 } else { 0.0 } + power_fit * 3.0 - travel * 0.05 + rng.next() * 0.3;
                        out.push(Candidate { shot: Shot { place_angle: place, aim_angle: aim, power: pw, spin: sp }, prior, value: 0.0 });
                    }
                }
            }
        }
    }
    if out.is_empty() {
        // Nothing sensible: blast toward the middle.
        let (fx, fz) = fixed_origin.map(|o| (o.x, o.z)).unwrap_or_else(|| placement_point(ctx.seat_angle));
        out.push(Candidate { shot: Shot { place_angle: ctx.seat_angle, aim_angle: m::atan2(-fz, -fx), power: 0.8, spin: 0.0 }, prior: 0.0, value: 0.0 });
    }
    out
}

/// Simulate an intended shot exactly as the game would and score the outcome.
fn imagine(ctx: &BotContext, shot: &Shot, p: &BotProfile) -> f64 {
    let mut sim = start_sim(ctx, shot);
    sim.run_to_end();
    score(&sim, p)
}

fn start_sim(ctx: &BotContext, shot: &Shot) -> ShotSim {
    ShotSim::new(&ctx.layout, &ctx.surface, Some(shot), ctx.first_shot_of_turn, &ctx.pieces)
}

/// Score an imagined shot that has come to rest.
fn score(sim: &ShotSim, p: &BotProfile) -> f64 {
    let after = sim.result_layout();

    let captures = after.targets.iter().filter(|t| is_outside_ring(t.x, t.z)).count() as f64;
    let left: Vec<&LayoutMarble> = after.targets.iter().filter(|t| !is_outside_ring(t.x, t.z)).collect();
    let s = after.shooter;
    let shooter_in = s.is_some_and(|s| !is_outside_ring(s.x, s.z));

    let mut v = captures * 10.0;
    if captures > 0.0 && shooter_in {
        let s = s.unwrap();
        v += 6.0;
        // Leave: a target close by makes the next shot easy.
        let mut nearest = f64::INFINITY;
        for t in &left {
            nearest = nearest.min(m::hypot2(t.x - s.x, t.z - s.z));
        }
        if !left.is_empty() {
            v += p.positional * 0.0f64.max(3.0 - nearest);
        }
    }
    if captures == 0.0 || !shooter_in {
        // Turn passes: don't hand the opponent easy marbles sitting on the line.
        let gifts = left.iter().filter(|t| m::hypot2(t.x, t.z) > world::RING_RADIUS - 0.6).count() as f64;
        v -= p.positional * gifts * 1.5;
    }
    if !shooter_in {
        v -= 1.0;
    }
    v
}

/// Does a solid map piece (post, bumper, wall) stand within `clear` of the segment?
fn obstacle_on_path(x0: f64, z0: f64, x1: f64, z1: f64, pieces: &[Piece], clear: f64) -> bool {
    for p in pieces {
        match p {
            Piece::Post { x, z, r, .. } | Piece::Bumper { x, z, r, .. } => {
                if seg_point_dist(x0, z0, x1, z1, *x, *z) < r + clear {
                    return true;
                }
            }
            Piece::Wall { x, z, len, thick, a, .. } => {
                let hx = (m::cos(*a) * len) / 2.0;
                let hz = (m::sin(*a) * len) / 2.0;
                if seg_seg_dist(x0, z0, x1, z1, x - hx, z - hz, x + hx, z + hz) < thick / 2.0 + clear {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn seg_point_dist(x0: f64, z0: f64, x1: f64, z1: f64, px: f64, pz: f64) -> f64 {
    let dx = x1 - x0;
    let dz = z1 - z0;
    let l = dx * dx + dz * dz;
    let len2 = if l == 0.0 { 1e-9 } else { l };
    let t = clamp(((px - x0) * dx + (pz - z0) * dz) / len2, 0.0, 1.0);
    m::hypot2(x0 + dx * t - px, z0 + dz * t - pz)
}

#[allow(clippy::too_many_arguments)]
fn seg_seg_dist(ax: f64, az: f64, bx: f64, bz: f64, cx: f64, cz: f64, dx: f64, dz: f64) -> f64 {
    let cross = |ux: f64, uz: f64, vx: f64, vz: f64| ux * vz - uz * vx;
    let d1 = cross(bx - ax, bz - az, cx - ax, cz - az);
    let d2 = cross(bx - ax, bz - az, dx - ax, dz - az);
    let d3 = cross(dx - cx, dz - cz, ax - cx, az - cz);
    let d4 = cross(dx - cx, dz - cz, bx - cx, bz - cz);
    if d1 * d2 < 0.0 && d3 * d4 < 0.0 {
        return 0.0;
    }
    seg_point_dist(ax, az, bx, bz, cx, cz).min(seg_point_dist(ax, az, bx, bz, dx, dz)).min(seg_point_dist(cx, cz, dx, dz, ax, az)).min(seg_point_dist(cx, cz, dx, dz, bx, bz))
}

fn path_blocked(x0: f64, z0: f64, x1: f64, z1: f64, ms: &[LayoutMarble], skip: u32) -> bool {
    let dx = x1 - x0;
    let dz = z1 - z0;
    let len2 = dx * dx + dz * dz;
    let clear = world::TARGET_RADIUS + world::SHOOTER_RADIUS;
    for mm in ms {
        if mm.id == skip {
            continue;
        }
        let t = clamp(((mm.x - x0) * dx + (mm.z - z0) * dz) / len2, 0.0, 1.0);
        let px = x0 + dx * t - mm.x;
        let pz = z0 + dz * t - mm.z;
        if px * px + pz * pz < clear * clear {
            return true;
        }
    }
    false
}

/// Distance s >= 0 along (dx,dz) from (x,z) to the circle of radius r, or None.
fn ray_circle(x: f64, z: f64, dx: f64, dz: f64, r: f64) -> Option<f64> {
    let b = x * dx + z * dz;
    let c = x * x + z * z - r * r;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let s = -b + m::sqrt(disc);
    if s >= 0.0 { Some(s) } else { None }
}

fn wrap(mut a: f64) -> f64 {
    while a > PI {
        a -= TAU;
    }
    while a < -PI {
        a += TAU;
    }
    a
}
