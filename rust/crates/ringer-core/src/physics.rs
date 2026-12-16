//! One shot's worth of deterministic physics: a line-for-line port of the TS `ShotSim`
//! (src/core/physics.ts). Every shot rebuilds the world from a quantized layout, so a shot's
//! outcome is a pure function of (layout, surface, pieces, shot): peers, replays and bots all
//! agree. Glue maths runs in f64 and crosses into Rapier as f32 at exactly the points the TS
//! game did (its numbers entered Rapier's wasm as f32), which is what keeps them bit-identical.

use std::collections::HashMap;
use std::sync::Mutex;

use rapier3d::prelude::*;
use serde::{Deserialize, Serialize};

use crate::jsmath::{self as m, f};
use crate::props::{PropState, PropTraits, initial_props, prop_traits};
use crate::types::{ImpactKind, Piece, Shot, SurfaceParams, TARGET_COUNT, Vec3, ZoneEffect, quant, world};

pub const SHOOTER_ID: u32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutMarble {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// The table between shots (marbles are always at rest then, so positions are enough).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub targets: Vec<LayoutMarble>,
    pub shooter: Option<LayoutMarble>,
    /// Loose and breakable obstacles where the last shot left them. None: as the map put them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub props: Option<Vec<PropState>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImpactInfo {
    pub strength: f64,
    pub pos: Vec3,
    pub kind: ImpactKind,
}

fn q(v: f64, step: f64) -> f64 {
    m::round(v / step) * step
}
fn q_pos(v: f64) -> f64 {
    m::round(v * 1e5) / 1e5
}

pub fn quantize_shot(s: &Shot) -> Shot {
    Shot {
        place_angle: q(s.place_angle, quant::ANGLE),
        aim_angle: q(s.aim_angle, quant::ANGLE),
        power: q(s.power, quant::POWER).max(0.0).min(1.0),
        spin: q(s.spin, quant::SPIN).max(-1.0).min(1.0),
    }
}

pub fn quantize_layout(l: &Layout) -> Layout {
    let qm = |mm: &LayoutMarble| LayoutMarble { id: mm.id, x: q_pos(mm.x), y: q_pos(mm.y), z: q_pos(mm.z) };
    let mut targets: Vec<LayoutMarble> = l.targets.iter().map(qm).collect();
    targets.sort_by_key(|t| t.id);
    let props = l.props.as_ref().map(|ps| {
        let mut out: Vec<PropState> = ps.iter().map(|p| PropState { i: p.i, x: q_pos(p.x), z: q_pos(p.z), a: q_pos(p.a), broken: p.broken }).collect();
        out.sort_by_key(|p| p.i);
        out
    });
    Layout { targets, shooter: l.shooter.as_ref().map(qm), props }
}

/// Classic starting cross: one in the centre and three along each arm.
pub fn starting_layout() -> Layout {
    let s = world::TARGET_SPACING;
    let y = world::TARGET_RADIUS;
    let mut targets = vec![LayoutMarble { id: 0, x: 0.0, y, z: 0.0 }];
    let mut id = 1;
    for (ax, az) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        for k in 1..=3 {
            let k = k as f64;
            targets.push(LayoutMarble { id, x: ax * s * k, y, z: az * s * k });
            id += 1;
        }
    }
    assert_eq!(targets.len(), TARGET_COUNT);
    quantize_layout(&Layout { targets, shooter: None, props: None })
}

pub fn placement_point(place_angle: f64) -> (f64, f64) {
    let r = world::RING_RADIUS + world::SHOOTER_RADIUS + 0.02;
    (m::cos(place_angle) * r, m::sin(place_angle) * r)
}

pub fn is_outside_ring(x: f64, z: f64) -> bool {
    m::hypot2(x, z) > world::RING_RADIUS
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Marble,
    Kerb,
    Ground,
    Piece,
    Bumper,
}

#[derive(Clone, Copy, Debug)]
pub struct BodyRec {
    pub id: u32,
    pub body: RigidBodyHandle,
    pub radius: f64,
}

/// A loose or breakable obstacle in this shot's world.
#[derive(Clone, Debug)]
pub struct PropRec {
    /// Index in the map's pieces.
    pub i: usize,
    pub piece: Piece,
    pub traits: PropTraits,
    pub body: RigidBodyHandle,
    /// Where it started this shot, so a set prop that never moves reports exactly that.
    pub start: PropState,
    pub broken: bool,
}

/// Contact-force events, in the order Rapier reports them (as the TS EventQueue drained them).
#[derive(Default)]
struct ForceEvents(Mutex<Vec<(ColliderHandle, ColliderHandle, f32)>>);

impl EventHandler for ForceEvents {
    fn handle_collision_event(&self, _: &RigidBodySet, _: &ColliderSet, _: CollisionEvent, _: Option<&ContactPair>) {}
    fn handle_contact_force_event(&self, _dt: Real, _: &RigidBodySet, _: &ColliderSet, pair: &ContactPair, total_force_magnitude: Real) {
        self.0.lock().unwrap().push((pair.collider1, pair.collider2, total_force_magnitude));
    }
    fn handle_soft_body_tear_event(&self, _: &SoftBodySet, _: &SoftBodyTearEvent) {}
}

const MARBLE_FRICTION: f64 = 0.25;
/// Loose props: grip on the ground (scaled by the field's) and how fast they settle.
const PROP_FRICTION: f64 = 0.45;
const PROP_DAMPING: f64 = 1.6;
/// Share of its speed a marble keeps after smashing through a breakable prop.
const SMASH_KEEP: f64 = 0.6;
/// Below this speed bumps steer but never lift.
const HOP_MIN_SPEED: f64 = 4.0;
/// Highest lift a bump can give (units/s).
const HOP_MAX: f64 = 2.6;
/// Below this speed slopes fade out, so marbles come to rest instead of creeping.
const SETTLE_SPEED: f64 = 0.3;
const BUMPER_H: f64 = 0.45;
const BUMPER_BOUNCE: f64 = 1.25;
/// Faster than this (units/s) a marble rolls straight over a cup's lip.
const HOLE_SPEED: f64 = 7.0;
const STICKY: f64 = 2.2;
const SLICK: f64 = 0.2;
/// Speed-pad push (units/s²).
const BOOST: f64 = 22.0;
/// Height of the wall around the edge of play.
const EDGE_H: f64 = 14.0;

/// A rolling solid sphere accelerates down a slope at 5/7 g.
fn roll_g() -> f64 {
    (5.0 / 7.0) * -world::GRAVITY
}

fn pocket() -> (f64, f64, f64) {
    (world::BOUNDARY_RADIUS + 4.0, world::TARGET_RADIUS, 0.0)
}

fn v3(x: f64, y: f64, z: f64) -> Vector {
    Vector::new(f(x), f(y), f(z))
}

fn yaw_quat(a: f64) -> Rotation {
    Rotation::from_xyzw(0.0, f(m::sin(a / 2.0)), 0.0, f(m::cos(a / 2.0)))
}

/// Rotation that lays a capsule (axis +Y) flat along the ground at yaw `a`.
fn lying_quat(a: f64) -> Rotation {
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let (qzx, qzy, qzz, qzw) = (0.0, 0.0, -s, s);
    let (qyx, qyy, qyz, qyw) = (0.0, m::sin(-a / 2.0), 0.0, m::cos(-a / 2.0));
    Rotation::from_xyzw(
        f(qyw * qzx + qyx * qzw + qyy * qzz - qyz * qzy),
        f(qyw * qzy - qyx * qzz + qyy * qzw + qyz * qzx),
        f(qyw * qzz + qyx * qzy - qyy * qzx + qyz * qzw),
        f(qyw * qzw - qyx * qzx - qyy * qzy - qyz * qzz),
    )
}

fn pose(x: f64, y: f64, z: f64, r: Rotation) -> Pose {
    Pose::from_parts(v3(x, y, z), r)
}

fn rd(v: Vector) -> (f64, f64, f64) {
    (v.x as f64, v.y as f64, v.z as f64)
}

/// Push a handle into an insertion-ordered set (the TS game iterated JS Sets in insertion order).
fn add_once<T: PartialEq>(v: &mut Vec<T>, x: T) {
    if !v.contains(&x) {
        v.push(x);
    }
}

pub struct ShotSim {
    pub world: PhysicsWorld,
    pub bodies: Vec<BodyRec>,
    pub props: Vec<PropRec>,
    /// Props broken during the last `step` (indices into `props`, for effects).
    pub broke: Vec<usize>,
    /// Marbles that dropped into a cup this shot, and where, by marble id (insertion-ordered).
    pub holed: Vec<(u32, f64, f64)>,
    pub steps: u32,
    pub done: bool,
    events: ForceEvents,
    collider_kind: HashMap<ColliderHandle, Kind>,
    marble_of: HashMap<ColliderHandle, usize>,
    prop_of: HashMap<ColliderHandle, usize>,
    carried: Vec<PropState>,
    breakable: bool,
    rest_count: u32,
    surface: SurfaceParams,
    zones: Vec<(f64, f64, f64, ZoneEffect, f64, Option<f64>)>,
    holes: Vec<(f64, f64, f64)>,
}

impl ShotSim {
    pub fn new(layout: &Layout, surface: &SurfaceParams, shot: Option<&Shot>, is_first_shot_of_turn: bool, pieces: &[Piece]) -> Self {
        let l = quantize_layout(layout);
        let mut world = PhysicsWorld::new();
        world.gravity = v3(0.0, world::GRAVITY, 0.0);
        world.integration_parameters.dt = f(world::DT);
        world.integration_parameters.num_solver_iterations = 8;

        let zones = pieces
            .iter()
            .filter_map(|p| match p {
                Piece::Zone { x, z, r, effect, a, k, .. } => Some((*x, *z, *r, *effect, *a, *k)),
                _ => None,
            })
            .collect();
        let holes = pieces
            .iter()
            .filter_map(|p| match p {
                Piece::Hole { x, z, r, .. } => Some((*x, *z, *r)),
                _ => None,
            })
            .collect();

        let mut sim = ShotSim {
            world,
            bodies: Vec::new(),
            props: Vec::new(),
            broke: Vec::new(),
            holed: Vec::new(),
            steps: 0,
            done: false,
            events: ForceEvents::default(),
            collider_kind: HashMap::new(),
            marble_of: HashMap::new(),
            prop_of: HashMap::new(),
            carried: Vec::new(),
            breakable: false,
            rest_count: 0,
            surface: *surface,
            zones,
            holes,
        };

        // Ground slab.
        let b = world::BOUNDARY_RADIUS;
        let ground = sim.world.bodies.insert(RigidBodyBuilder::fixed().translation(v3(0.0, -0.5, 0.0)));
        let gc = sim.world.colliders.insert_with_parent(
            ColliderBuilder::cuboid(f(b + 3.0), 0.5, f(b + 3.0))
                .friction(f(surface.friction / MARBLE_FRICTION))
                .friction_combine_rule(CoefficientCombineRule::Multiply)
                .restitution(0.15)
                .restitution_combine_rule(CoefficientCombineRule::Min),
            ground,
            &mut sim.world.bodies,
        );
        sim.collider_kind.insert(gc, Kind::Ground);

        // The edge of play: the kerb you see, carried up as a wall you don't.
        let segs = 48.0;
        let kerb = sim.world.bodies.insert(RigidBodyBuilder::fixed());
        let seg_len = ((2.0 * std::f64::consts::PI * b) / segs) * 0.55;
        for i in 0..48 {
            let a = (i as f64 / segs) * std::f64::consts::PI * 2.0;
            let r = b + 0.25;
            let c = sim.world.colliders.insert_with_parent(
                ColliderBuilder::cuboid(0.25, f(EDGE_H / 2.0), f(seg_len))
                    .position(pose(m::cos(a) * r, EDGE_H / 2.0, m::sin(a) * r, yaw_quat(-a)))
                    .restitution(f(surface.edge.restitution))
                    .restitution_combine_rule(CoefficientCombineRule::Min)
                    .friction(f(surface.edge.friction))
                    .active_events(ActiveEvents::CONTACT_FORCE_EVENTS)
                    .contact_force_event_threshold(2.0),
                kerb,
                &mut sim.world.bodies,
            );
            sim.collider_kind.insert(c, Kind::Kerb);
        }

        sim.add_pieces(pieces);
        let states = l.props.clone().unwrap_or_else(|| initial_props(pieces));
        sim.add_props(pieces, &states, surface);

        for t in &l.targets {
            sim.add_marble(t, world::TARGET_RADIUS, surface, 2.6);
        }

        let mut shooter = l.shooter;
        if let (Some(shot), true) = (shot, is_first_shot_of_turn) {
            let (px, pz) = placement_point(shot.place_angle);
            shooter = Some(LayoutMarble { id: SHOOTER_ID, x: q_pos(px), y: world::SHOOTER_RADIUS, z: q_pos(pz) });
        }
        if let Some(s) = shooter {
            let rec = sim.add_marble(&LayoutMarble { id: SHOOTER_ID, ..s }, world::SHOOTER_RADIUS, surface, 2.6);
            if let Some(shot) = shot {
                let rec = sim.bodies[rec];
                launch(&mut sim.world, &rec, &quantize_shot(shot));
            }
        }
        if shot.is_none() {
            sim.done = true;
        }
        sim
    }

    /// The map's solid pieces: fixed colliders. Zones and holes act in `step`.
    fn add_pieces(&mut self, pieces: &[Piece]) {
        if pieces.is_empty() {
            return;
        }
        let body = self.world.bodies.insert(RigidBodyBuilder::fixed());
        let hard = |d: ColliderBuilder, restitution: f64, friction: f64| {
            d.restitution(f(restitution))
                .restitution_combine_rule(CoefficientCombineRule::Max)
                .friction(f(friction))
                .active_events(ActiveEvents::CONTACT_FORCE_EVENTS)
                .contact_force_event_threshold(2.0)
        };
        for p in pieces {
            // Props get bodies of their own (add_props).
            if prop_traits(p).is_some() {
                continue;
            }
            let d = match p {
                Piece::Wall { x, z, len, thick, h, a, .. } => Some(hard(ColliderBuilder::cuboid(f(len / 2.0), f(h / 2.0), f(thick / 2.0)), 0.55, 0.3).position(pose(*x, h / 2.0, *z, yaw_quat(-a)))),
                Piece::Post { x, z, r, h, .. } => Some(hard(ColliderBuilder::cylinder(f(h / 2.0), f(*r)), 0.5, 0.3).translation(v3(*x, h / 2.0, *z))),
                // Rubber with a spring in it: gives back more than it takes.
                Piece::Bumper { x, z, r, .. } => Some(hard(ColliderBuilder::cylinder(f(BUMPER_H / 2.0), f(*r)), BUMPER_BOUNCE, 0.1).translation(v3(*x, BUMPER_H / 2.0, *z))),
                // A sphere mostly buried: its cap is the lump a marble rides over.
                Piece::Bump { x, z, r, sink, .. } => Some(hard(ColliderBuilder::ball(f(*r)), 0.2, 0.6).translation(v3(*x, r * (1.0 - 2.0 * sink), *z))),
                Piece::Ridge { x1, z1, x2, z2, r, .. } => {
                    let dx = x2 - x1;
                    let dz = z2 - z1;
                    let len = m::hypot2(dx, dz);
                    if len < 1e-3 {
                        None
                    } else {
                        // A capsule lying flat along the line, sunk so only a sliver stands proud.
                        Some(hard(ColliderBuilder::capsule_y(f(len / 2.0), f(*r)), 0.2, 0.5).position(pose((x1 + x2) / 2.0, -r * 0.35, (z1 + z2) / 2.0, lying_quat(m::atan2(dz, dx)))))
                    }
                }
                _ => None,
            };
            let Some(d) = d else { continue };
            let c = self.world.colliders.insert_with_parent(d, body, &mut self.world.bodies);
            self.collider_kind.insert(c, if matches!(p, Piece::Bumper { .. }) { Kind::Bumper } else { Kind::Piece });
        }
    }

    /// Loose props are dynamic bodies that stay upright; set ones that can only break are fixed.
    fn add_props(&mut self, pieces: &[Piece], states: &[PropState], surface: &SurfaceParams) {
        for s in states {
            let Some(piece) = pieces.get(s.i) else { continue };
            let Some(traits) = prop_traits(piece) else { continue };
            if s.broken {
                self.carried.push(*s);
                continue;
            }
            let h = match piece {
                Piece::Wall { h, .. } | Piece::Post { h, .. } => *h,
                _ => continue,
            };
            let loose = traits.density.is_some();
            let mut desc = if loose { RigidBodyBuilder::dynamic() } else { RigidBodyBuilder::fixed() }.pose(pose(s.x, h / 2.0, s.z, yaw_quat(-s.a)));
            if loose {
                desc = desc
                    .enabled_rotations(false, true, false)
                    // Props drag along the ground and come to rest quickly, whatever the field.
                    .linear_damping(f(PROP_DAMPING + surface.linear_damping))
                    .angular_damping(f(PROP_DAMPING * 2.0))
                    .can_sleep(false);
            }
            let body = self.world.bodies.insert(desc);
            let shape = match piece {
                Piece::Wall { len, thick, .. } => ColliderBuilder::cuboid(f(len / 2.0), f(h / 2.0), f(thick / 2.0)),
                Piece::Post { r, .. } => ColliderBuilder::cylinder(f(h / 2.0), f(*r)),
                _ => unreachable!(),
            };
            let mut shape = shape
                .restitution(0.35)
                .restitution_combine_rule(CoefficientCombineRule::Max)
                .friction(f(PROP_FRICTION))
                .active_events(ActiveEvents::CONTACT_FORCE_EVENTS)
                .contact_force_event_threshold(2.0);
            if let Some(d) = traits.density {
                shape = shape.density(f(d));
            }
            let c = self.world.colliders.insert_with_parent(shape, body, &mut self.world.bodies);
            self.collider_kind.insert(c, Kind::Piece);
            if traits.break_at.is_some() {
                self.breakable = true;
            }
            self.props.push(PropRec { i: s.i, piece: piece.clone(), traits, body, start: *s, broken: false });
            self.prop_of.insert(c, self.props.len() - 1);
        }
    }

    fn add_marble(&mut self, mm: &LayoutMarble, radius: f64, surface: &SurfaceParams, density: f64) -> usize {
        let body = self.world.bodies.insert(
            RigidBodyBuilder::dynamic()
                .translation(v3(mm.x, mm.y.max(radius), mm.z))
                .linear_damping(f(surface.linear_damping))
                .angular_damping(f(surface.angular_damping))
                .ccd_enabled(true)
                .can_sleep(false),
        );
        let c = self.world.colliders.insert_with_parent(
            ColliderBuilder::ball(f(radius))
                .density(f(density))
                .friction(f(MARBLE_FRICTION))
                .friction_combine_rule(CoefficientCombineRule::Multiply)
                .restitution(f(surface.marble_restitution))
                .restitution_combine_rule(CoefficientCombineRule::Min)
                .active_events(ActiveEvents::CONTACT_FORCE_EVENTS)
                .contact_force_event_threshold(8.0),
            body,
            &mut self.world.bodies,
        );
        self.collider_kind.insert(c, Kind::Marble);
        self.bodies.push(BodyRec { id: mm.id, body, radius });
        self.marble_of.insert(c, self.bodies.len() - 1);
        self.bodies.len() - 1
    }

    fn is_holed(&self, id: u32) -> bool {
        self.holed.iter().any(|h| h.0 == id)
    }

    fn rb(&mut self, h: RigidBodyHandle) -> &mut RigidBody {
        &mut self.world.bodies[h]
    }

    /// Advance one fixed step. Returns impacts that happened during the step (for audio/FX).
    pub fn step(&mut self) -> Vec<ImpactInfo> {
        if self.done {
            return Vec::new();
        }
        self.broke.clear();
        // Only needed to undo a bounce off a prop that broke; skipped when nothing can break.
        let mut pre_step: Vec<(usize, (f64, f64, f64))> = Vec::new();
        if self.breakable {
            for (i, b) in self.bodies.iter().enumerate() {
                pre_step.push((i, rd(self.world.bodies[b.body].linvel())));
            }
        }
        self.events.0.lock().unwrap().clear();
        self.world.step_with_events(&(), &self.events);
        self.steps += 1;

        let mut impacts = Vec::new();
        let mut struck: Vec<usize> = Vec::new();
        let mut smashers: Vec<usize> = Vec::new();
        let events: Vec<_> = std::mem::take(&mut *self.events.0.lock().unwrap());
        for (c1, c2, force) in events {
            let k1 = self.collider_kind.get(&c1).copied();
            let k2 = self.collider_kind.get(&c2).copied();
            if k1 == Some(Kind::Ground) || k2 == Some(Kind::Ground) {
                continue;
            }
            let kind = if k1 == Some(Kind::Bumper) || k2 == Some(Kind::Bumper) {
                ImpactKind::Bumper
            } else if k1 == Some(Kind::Marble) && k2 == Some(Kind::Marble) {
                ImpactKind::Marble
            } else {
                ImpactKind::Kerb
            };
            let (px, py, pz) = rd(self.world.colliders[c1].translation());
            let strength = force as f64;
            impacts.push(ImpactInfo { strength, pos: Vec3 { x: px, y: py, z: pz }, kind });
            let marble = self.marble_of.get(&c1).or_else(|| self.marble_of.get(&c2)).copied();
            if kind != ImpactKind::Marble {
                if let Some(mi) = marble {
                    add_once(&mut struck, mi);
                }
            }
            let prop = self.prop_of.get(&c1).or_else(|| self.prop_of.get(&c2)).copied();
            if let Some(pi) = prop {
                let p = &mut self.props[pi];
                if let Some(at) = p.traits.break_at {
                    if !p.broken && strength > at {
                        p.broken = true;
                        self.broke.push(pi);
                        if let Some(mi) = marble {
                            add_once(&mut smashers, mi);
                        }
                    }
                }
            }
        }
        // A broken prop leaves the table at once, and the marble that smashed it punches on
        // through, slowed, instead of bouncing off something that is no longer there.
        for &pi in &self.broke.clone() {
            let h = self.props[pi].body;
            self.rb(h).set_enabled(false);
        }
        for &mi in &smashers {
            let Some(&(_, v)) = pre_step.iter().find(|(i, _)| *i == mi) else { continue };
            let b = self.bodies[mi];
            let k = SMASH_KEEP;
            let body = self.rb(b.body);
            body.set_linvel(v3(v.0 * k, v.1 * k, v.2 * k), true);
            body.set_angvel(v3((v.2 * k) / b.radius, 0.0, (-v.0 * k) / b.radius), true);
            struck.retain(|&s| s != mi);
        }
        // An obstacle meets a marble at its middle, so the rebound leaves it rolling the new way.
        for &mi in &struck {
            let b = self.bodies[mi];
            let body = self.rb(b.body);
            let v = rd(body.linvel());
            let w = rd(body.angvel());
            body.set_angvel(v3(v.2 / b.radius, w.1, -v.0 / b.radius), true);
        }

        // Safety net: anything past the edge or under the ground is set down just inside the kerb.
        let bnd = world::BOUNDARY_RADIUS;
        for i in 0..self.bodies.len() {
            let b = self.bodies[i];
            if self.is_holed(b.id) {
                continue;
            }
            let body = &mut self.world.bodies[b.body];
            let t = rd(body.translation());
            let r = m::hypot2(t.0, t.2);
            if t.1 > -0.5 && r < bnd + 0.6 {
                continue;
            }
            let k = if r > 1e-6 { (bnd - 1.0) / r } else { 0.0 };
            body.set_translation(v3(if r > 1e-6 { t.0 * k } else { bnd - 1.0 }, b.radius, t.2 * k), true);
            body.set_linvel(v3(0.0, 0.0, 0.0), true);
            body.set_angvel(v3(0.0, 0.0, 0.0), true);
        }

        // The ground underfoot: slopes steer, bumps throw fast marbles up, rolling resistance stops.
        let s = self.surface;
        let dv = s.roll_decel * world::DT;
        let pull = roll_g() * world::DT;
        for i in 0..self.bodies.len() {
            let b = self.bodies[i];
            if self.is_holed(b.id) {
                continue;
            }
            let t = rd(self.world.bodies[b.body].translation());
            if t.1 > b.radius + 0.03 {
                continue;
            }
            let (mut vx, mut vy, mut vz) = rd(self.world.bodies[b.body].linvel());
            // A cup takes any marble slow enough to fall in before it reaches the far lip.
            let cup = self.holes.iter().copied().find(|&(hx, hz, hr)| {
                let lip = hr - b.radius * 0.3;
                (t.0 - hx) * (t.0 - hx) + (t.2 - hz) * (t.2 - hz) < lip * lip
            });
            if let Some((hx, hz, _)) = cup {
                if vx * vx + vz * vz < HOLE_SPEED * HOLE_SPEED {
                    self.drop_in(i, hx, hz);
                    continue;
                }
            }
            let mut decel = dv;
            for &(zx, zz, zr, effect, za, zk) in &self.zones {
                if (t.0 - zx) * (t.0 - zx) + (t.2 - zz) * (t.2 - zz) > zr * zr {
                    continue;
                }
                match effect {
                    ZoneEffect::Sticky => decel *= zk.unwrap_or(STICKY),
                    ZoneEffect::Slick => decel *= zk.unwrap_or(SLICK),
                    ZoneEffect::Boost => {
                        vx += m::cos(za) * BOOST * world::DT;
                        vz += m::sin(za) * BOOST * world::DT;
                    }
                }
            }
            let mut sx = s.camber.x;
            let mut sz = s.camber.z;
            if s.bumps.amp > 0.0 {
                let (gx, gz) = bump_slope(t.0, t.2, s.bumps.amp, s.bumps.scale, s.bumps.stretch);
                sx += gx;
                sz += gz;
            }
            // A marble at rest sits in its dimple: slopes only act on moving marbles.
            let sp0 = m::hypot2(vx, vz);
            let hold = (sp0 / SETTLE_SPEED).min(1.0);
            vx -= sx * pull * hold;
            vz -= sz * pull * hold;
            let sp = m::hypot2(vx, vz);
            if sp <= 0.0 {
                continue;
            }
            // Rolling uphill over a bump at speed launches the marble a little.
            if s.hop > 0.0 && sp > HOP_MIN_SPEED && vy < 0.05 && t.1 < b.radius + 0.01 {
                let rise = (sx * vx + sz * vz) / sp;
                if rise > 0.0 {
                    vy = vy.max(HOP_MAX.min(s.hop * sp * rise));
                }
            }
            let fct = (sp - decel).max(0.0) / sp;
            let body = &mut self.world.bodies[b.body];
            body.set_linvel(v3(vx * fct, vy, vz * fct), true);
            let w = rd(body.angvel());
            body.set_angvel(v3(w.0 * fct, w.1 * fct, w.2 * fct), true);
        }

        let mut resting = true;
        for b in &self.bodies {
            if self.is_holed(b.id) {
                continue;
            }
            let body = &self.world.bodies[b.body];
            let v = rd(body.linvel());
            let w = rd(body.angvel());
            if m::hypot3(v.0, v.1, v.2) > world::REST_LINEAR || m::hypot3(w.0, w.1, w.2) > world::REST_ANGULAR {
                resting = false;
                break;
            }
        }
        // A shoved prop still sliding keeps the shot going too.
        if resting {
            for p in &self.props {
                if p.broken || p.traits.density.is_none() {
                    continue;
                }
                let body = &self.world.bodies[p.body];
                let v = rd(body.linvel());
                if m::hypot2(v.0, v.2) > world::REST_LINEAR || (body.angvel().y as f64).abs() > world::REST_ANGULAR {
                    resting = false;
                    break;
                }
            }
        }
        self.rest_count = if resting { self.rest_count + 1 } else { 0 };
        if self.rest_count >= world::REST_STEPS || self.steps >= world::MAX_SHOT_STEPS {
            self.done = true;
        }
        impacts
    }

    /// The marble drops into the cup and leaves the table.
    fn drop_in(&mut self, i: usize, x: f64, z: f64) {
        let b = self.bodies[i];
        self.holed.push((b.id, x, z));
        let body = self.rb(b.body);
        body.set_linvel(v3(0.0, 0.0, 0.0), false);
        body.set_angvel(v3(0.0, 0.0, 0.0), false);
        body.set_translation(v3(x, -1.0, z), false);
        body.set_enabled(false);
    }

    /// Run to completion (bots, tests, network catch-up).
    pub fn run_to_end(&mut self) {
        while !self.done {
            self.step();
        }
    }

    /// Final positions, quantized, ready to be the next layout.
    pub fn result_layout(&self) -> Layout {
        let mut targets = Vec::new();
        let mut shooter = None;
        for b in &self.bodies {
            let t = rd(self.world.bodies[b.body].translation());
            let mm = if self.is_holed(b.id) {
                let (x, y, z) = pocket();
                LayoutMarble { id: b.id, x, y, z }
            } else {
                LayoutMarble { id: b.id, x: t.0, y: t.1, z: t.2 }
            };
            if b.id == SHOOTER_ID {
                shooter = Some(mm);
            } else {
                targets.push(mm);
            }
        }
        if self.props.is_empty() && self.carried.is_empty() {
            return quantize_layout(&Layout { targets, shooter, props: None });
        }
        let mut props = self.carried.clone();
        for p in &self.props {
            if p.broken {
                props.push(PropState { broken: true, ..p.start });
            } else if p.traits.density.is_none() {
                props.push(p.start);
            } else {
                let body = &self.world.bodies[p.body];
                let t = rd(body.translation());
                let r = body.rotation();
                props.push(PropState { i: p.i, x: t.0, z: t.2, a: -2.0 * m::atan2(r.y as f64, r.w as f64), broken: false });
            }
        }
        quantize_layout(&Layout { targets, shooter, props: Some(props) })
    }

    /// Where a body is now (for the renderer).
    pub fn pose_of(&self, h: RigidBodyHandle) -> (Vector, Rotation) {
        let b = &self.world.bodies[h];
        (b.translation(), *b.rotation())
    }
}

fn launch(world: &mut PhysicsWorld, rec: &BodyRec, shot: &Shot) {
    let speed = shot.power * world::MAX_SHOT_SPEED;
    let dx = m::cos(shot.aim_angle);
    let dz = m::sin(shot.aim_angle);
    let body = &mut world.bodies[rec.body];
    body.set_linvel(v3(dx * speed, 0.0, dz * speed), true);
    // Rolling-without-slipping angular velocity is (v / r) * (up × dir) = (v / r) * (dz, 0, -dx).
    let k = (speed / rec.radius) * shot.spin * 1.0;
    body.set_angvel(v3(dz * k, 0.0, -dx * k), true);
}

/// Integer lattice hash to [-1, 1). Integer maths only: identical everywhere.
fn lattice(ix: i32, iz: i32) -> f64 {
    let mut h = m::imul(ix, 374_761_393).wrapping_add(m::imul(iz, 668_265_263));
    h = m::imul(((h as u32) ^ ((h as u32) >> 13)) as i32, 1_274_126_177);
    h = ((h as u32) ^ ((h as u32) >> 16)) as i32;
    (h as u32) as f64 / 2_147_483_648.0 - 1.0
}

/// Gradient of one octave of value noise at (u, v), added into `out`.
fn noise_grad(u: f64, v: f64, w: f64, out: &mut (f64, f64)) {
    let iu = m::floor(u);
    let iv = m::floor(v);
    let fu = u - iu;
    let fv = v - iv;
    let (iu, iv) = (m::to_int32(iu), m::to_int32(iv));
    let a = lattice(iu, iv);
    let b = lattice(iu.wrapping_add(1), iv);
    let c = lattice(iu, iv.wrapping_add(1));
    let d = lattice(iu.wrapping_add(1), iv.wrapping_add(1));
    let su = fu * fu * fu * (fu * (fu * 6.0 - 15.0) + 10.0);
    let sv = fv * fv * fv * (fv * (fv * 6.0 - 15.0) + 10.0);
    let du = 30.0 * fu * fu * (fu * (fu - 2.0) + 1.0);
    let dvv = 30.0 * fv * fv * (fv * (fv - 2.0) + 1.0);
    out.0 += w * du * (b - a + (a - b - c + d) * sv);
    out.1 += w * dvv * (c - a + (a - b - c + d) * su);
}

/// Slope (rise over run) of the field's bump surface at (x, z): two octaves.
pub fn bump_slope(x: f64, z: f64, amp: f64, scale: f64, stretch: f64) -> (f64, f64) {
    let mut out = (0.0, 0.0);
    // Ridges: long along x, short across z.
    let u = x / (scale * stretch);
    let v = z / scale;
    noise_grad(u, v, 1.0, &mut out);
    noise_grad(u * 2.03 + 17.1, v * 2.03 + 5.3, 0.5, &mut out);
    let k = amp * 0.8;
    out.0 *= k / stretch;
    out.1 *= k;
    out
}

/// Compact fingerprint of a layout, used to detect peer desyncs (same as the TS `layoutHash`).
pub fn layout_hash(l: &Layout) -> String {
    let mut h: i32 = m::to_int32(2_166_136_261.0);
    let mut mix = |n: f64| {
        h ^= m::to_int32(m::round(n * 1e4));
        h = m::imul(h, 16_777_619);
    };
    for t in &l.targets {
        mix(t.id as f64);
        mix(t.x);
        mix(t.z);
    }
    if let Some(s) = &l.shooter {
        mix(s.x);
        mix(s.z);
    }
    for p in l.props.iter().flatten() {
        mix(p.i as f64);
        mix(p.x);
        mix(p.z);
        mix(p.a);
        mix(if p.broken { 1.0 } else { 0.0 });
    }
    format!("{:08x}", h as u32)
}
