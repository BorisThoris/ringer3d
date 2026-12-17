//! The cosmetic physics world: its own Rapier `PhysicsWorld`, nothing shared with ringer-core's
//! match sim. Marbles come in as kinematic balls (positions copied in each tick), so they shove
//! props and debris around; nothing here is ever written back, so debris never deflects a
//! marble and a match plays out the same with breakables on or off.
//!
//! Plain Rust (no Bevy ECS): the plugin in `mod.rs` feeds it and draws what it reports, and the
//! tests drive it directly.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use bevy::math::{Quat, Vec3};
use rapier3d::prelude::*;
use ringer_core::rng::Rng;

use super::fracture::{Fractured, MeshData, Part, Style, fracture};

pub type ObjId = u32;

pub fn rv(v: Vec3) -> Vector {
    Vector::new(v.x, v.y, v.z)
}
pub fn bv(v: Vector) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}
pub fn rq(q: Quat) -> Rotation {
    Rotation::from_xyzw(q.x, q.y, q.z, q.w)
}
pub fn bq(q: &Rotation) -> Quat {
    Quat::from_xyzw(q.x, q.y, q.z, q.w)
}

const G_STATIC: Group = Group::GROUP_1;
const G_DEBRIS: Group = Group::GROUP_2;
const G_MARBLE: Group = Group::GROUP_3;

/// What an object is to the world (how it lives and dies).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A standing, breakable solid: swapped for its pieces on a hard enough hit.
    Intact,
    /// A rigid toy part that never shatters (a limb, a domino): lives until the set is cleared.
    Block,
    /// A piece of something broken: sleeps, then fades and goes.
    Debris,
    /// A splinter of an impact burst: short life, no matter what.
    Chip,
}

/// A solid ready to stand and to break: meshes shared (Arc) so the renderer can cache them.
#[derive(Debug)]
pub struct Kit {
    pub intact: Arc<MeshData>,
    pub hulls: Vec<Vec<Vec3>>,
    pub fine: Vec<KitPiece>,
    pub coarse: Vec<KitPiece>,
    pub volume: f32,
}

#[derive(Debug)]
pub struct KitPiece {
    pub center: Vec3,
    pub hull: Vec<Vec3>,
    pub mesh: Arc<MeshData>,
}

impl Kit {
    pub fn from(f: Fractured) -> Kit {
        let conv = |v: Vec<super::fracture::Piece>| v.into_iter().map(|p| KitPiece { center: p.center, hull: p.hull, mesh: Arc::new(p.mesh) }).collect();
        Kit { intact: Arc::new(f.intact), hulls: f.intact_hulls, fine: conv(f.pieces), coarse: conv(f.coarse), volume: f.volume }
    }
}

/// A recipe for a kit (the cache key is everything in it).
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub parts: Vec<Part>,
    pub fine: usize,
    pub coarse: usize,
    pub style: Style,
    pub seed: u32,
}

impl Recipe {
    fn key(&self) -> String {
        format!("{:?}", self)
    }
}

#[derive(Debug)]
pub struct Obj {
    pub role: Role,
    pub body: RigidBodyHandle,
    pub mesh: Arc<MeshData>,
    pub kit: Option<Arc<Kit>>,
    /// Force (contact force magnitude, N) that shatters an Intact solid.
    pub break_force: f32,
    pub age: f32,
    pub still: f32,
    /// 0..1 once fading; gone at 1.
    pub fade: Option<f32>,
    pub ttl: f32,
    /// Which placed set it belongs to (0 = none).
    pub set: u32,
}

/// Limits that keep the frame smooth (web: fewer).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caps {
    /// Most dynamic bodies at once (props + debris + chips).
    pub max_bodies: usize,
    /// Most bodies created in one frame (a break that does not fit waits a frame).
    pub spawn_per_frame: usize,
    /// Longest a piece of debris lives (s), asleep or not.
    pub debris_life: f32,
    /// Debris asleep (or nearly still) this long starts to fade (s).
    pub rest_fade: f32,
    /// Substeps per tick (2 keeps fast marbles from passing through small chips).
    pub substeps: u32,
    /// Use the fine cut (else always the coarse one).
    pub fine: bool,
}

impl Caps {
    pub fn high(web: bool) -> Caps {
        if web {
            Caps { max_bodies: 150, spawn_per_frame: 24, debris_life: 6.0, rest_fade: 1.2, substeps: 1, fine: true }
        } else {
            Caps { max_bodies: 400, spawn_per_frame: 64, debris_life: 9.0, rest_fade: 2.0, substeps: 2, fine: true }
        }
    }
    pub fn low(web: bool) -> Caps {
        if web {
            Caps { max_bodies: 80, spawn_per_frame: 12, debris_life: 4.0, rest_fade: 0.8, substeps: 1, fine: false }
        } else {
            Caps { max_bodies: 150, spawn_per_frame: 24, debris_life: 5.0, rest_fade: 1.0, substeps: 1, fine: false }
        }
    }
}

/// Counters for tests, logs and the HUD.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorldStats {
    pub breaks: u32,
    pub deferred: u32,
    pub refused: u32,
    pub joints_snapped: u32,
    pub evicted: u32,
    pub spawned: u32,
    pub despawned: u32,
    pub contacts: u32,
    pub peak_bodies: usize,
    pub peak_spawn_frame: usize,
    pub steps: u32,
}

/// A break worth hearing: where and how hard (clack strength, as the match's impacts).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crack {
    pub pos: Vec3,
    pub strength: f32,
}

#[derive(Default)]
struct ForceEvents(Mutex<Vec<(ColliderHandle, ColliderHandle, f32)>>);

impl EventHandler for ForceEvents {
    fn handle_collision_event(&self, _: &RigidBodySet, _: &ColliderSet, _: CollisionEvent, _: Option<&ContactPair>) {}
    fn handle_contact_force_event(&self, _dt: Real, _: &RigidBodySet, _: &ColliderSet, pair: &ContactPair, total_force_magnitude: Real) {
        self.0.lock().unwrap().push((pair.collider1, pair.collider2, total_force_magnitude));
    }
    fn handle_soft_body_tear_event(&self, _: &SoftBodySet, _: &SoftBodyTearEvent) {}
}

struct Proxy {
    body: RigidBodyHandle,
    from: Vector,
    to: Vector,
    radius: f32,
}

struct BreakJoint {
    joint: ImpulseJointHandle,
    /// Force (N) that snaps it.
    limit: f32,
}

/// Collider user data for marble proxies (objects use their id).
const MARBLE_TAG: u128 = 1 << 100;

pub struct DebrisWorld {
    pub w: PhysicsWorld,
    pub caps: Caps,
    pub stats: WorldStats,
    objs: BTreeMap<ObjId, Obj>,
    next: ObjId,
    marbles: BTreeMap<u32, Proxy>,
    joints: Vec<BreakJoint>,
    kits: HashMap<String, Arc<Kit>>,
    pending: VecDeque<(ObjId, Vec3, f32)>,
    events: ForceEvents,
    statics: Vec<ColliderHandle>,
    spawned_frame: usize,
    rng: Rng,
    /// Objects made / removed since the renderer last looked.
    pub spawned: Vec<ObjId>,
    pub removed: Vec<ObjId>,
    pub cracks: Vec<Crack>,
}

impl DebrisWorld {
    pub fn new(caps: Caps) -> Self {
        let mut w = PhysicsWorld::new();
        // ringer-core's gravity, so things fall the way the marbles do.
        w.gravity = Vector::new(0.0, ringer_core::world::GRAVITY as f32, 0.0);
        w.integration_parameters.dt = 1.0 / 60.0;
        w.integration_parameters.num_solver_iterations = 4;
        let mut d = DebrisWorld {
            w,
            caps,
            stats: WorldStats::default(),
            objs: BTreeMap::new(),
            next: 1,
            marbles: BTreeMap::new(),
            joints: Vec::new(),
            kits: HashMap::new(),
            pending: VecDeque::new(),
            events: ForceEvents::default(),
            statics: Vec::new(),
            spawned_frame: 0,
            rng: Rng::new(0x5eed),
            spawned: Vec::new(),
            removed: Vec::new(),
            cracks: Vec::new(),
        };
        d.reset_statics(&[]);
        d
    }

    fn static_groups() -> InteractionGroups {
        InteractionGroups::new(G_STATIC, G_DEBRIS, InteractionTestMode::And)
    }

    /// The ground, a low bank at the edge of play, and the match's own fixed pieces (walls,
    /// posts, bumpers as `(x, z, half_len, half_thick, half_h, yaw)` boxes or `(x, z, r, h)`).
    pub fn reset_statics(&mut self, boxes: &[(Vec3, Vec3, f32)]) {
        for c in std::mem::take(&mut self.statics) {
            self.w.remove_collider(c);
        }
        let g = Self::static_groups();
        let ground = ColliderBuilder::cuboid(80.0, 0.5, 80.0).translation(Vector::new(0.0, -0.5, 0.0)).friction(0.8).collision_groups(g).build();
        self.statics.push(self.w.insert_collider(ground, None));
        // A low bank: the debris stops at the edge of the field, as the marbles do.
        let r = ringer_core::world::BOUNDARY_RADIUS as f32 + 0.35;
        let n = 40;
        let seg = std::f32::consts::TAU * r / n as f32 * 0.55;
        for i in 0..n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            let c = ColliderBuilder::cuboid(seg, 0.3, 0.3)
                .position(Pose::from_parts(Vector::new(a.cos() * r, 0.3, a.sin() * r), rq(Quat::from_rotation_y(-a + std::f32::consts::FRAC_PI_2))))
                .collision_groups(g)
                .build();
            self.statics.push(self.w.insert_collider(c, None));
        }
        for (center, half, yaw) in boxes {
            let c = ColliderBuilder::cuboid(half.x, half.y, half.z).position(Pose::from_parts(rv(*center), rq(Quat::from_rotation_y(*yaw)))).collision_groups(g).build();
            self.statics.push(self.w.insert_collider(c, None));
        }
    }

    pub fn kit(&mut self, r: &Recipe) -> Arc<Kit> {
        let key = r.key();
        if let Some(k) = self.kits.get(&key) {
            return k.clone();
        }
        let k = Arc::new(Kit::from(fracture(&r.parts, r.fine, r.coarse, r.style, r.seed)));
        self.kits.insert(key, k.clone());
        k
    }

    /// Drop cached kits (a new match brings new seeds; live objects keep theirs).
    pub fn forget_kits(&mut self) {
        self.kits.clear();
    }

    pub fn obj(&self, id: ObjId) -> Option<&Obj> {
        self.objs.get(&id)
    }

    pub fn objs(&self) -> impl Iterator<Item = (&ObjId, &Obj)> {
        self.objs.iter()
    }

    /// Dynamic bodies alive (what the cap counts).
    pub fn body_count(&self) -> usize {
        self.objs.len()
    }

    pub fn count(&self, role: Role) -> usize {
        self.objs.values().filter(|o| o.role == role).count()
    }

    /// Where an object is (translation, rotation, render scale).
    pub fn pose(&self, id: ObjId) -> Option<(Vec3, Quat, f32)> {
        let o = self.objs.get(&id)?;
        let b = self.w.bodies.get(o.body)?;
        let s = o.fade.map(|f| (1.0 - f).max(0.0)).unwrap_or(1.0);
        Some((bv(b.translation()), bq(b.rotation()), s))
    }

    /// A new frame: the spawn budget refills.
    pub fn begin_frame(&mut self) {
        self.spawned_frame = 0;
    }

    fn room(&self) -> usize {
        self.caps.max_bodies.saturating_sub(self.objs.len())
    }

    fn budget(&self) -> usize {
        self.caps.spawn_per_frame.saturating_sub(self.spawned_frame)
    }

    fn debris_groups() -> InteractionGroups {
        InteractionGroups::new(G_DEBRIS, G_STATIC | G_DEBRIS | G_MARBLE, InteractionTestMode::And)
    }

    fn insert(&mut self, role: Role, pose: Pose, hulls: &[Vec<Vec3>], mesh: Arc<MeshData>, kit: Option<Arc<Kit>>, density: f32, break_force: f32, ttl: f32, set: u32, sleeping: bool) -> ObjId {
        let id = self.next;
        self.next += 1;
        let rb = RigidBodyBuilder::dynamic().pose(pose).sleeping(sleeping).linear_damping(0.05).angular_damping(0.2).user_data(id as u128).build();
        let body = self.w.insert_body(rb);
        for h in hulls {
            let pts: Vec<Vector> = h.iter().map(|p| rv(*p)).collect();
            let cb = ColliderBuilder::convex_hull(&pts).unwrap_or_else(|| ColliderBuilder::ball(0.05));
            let mut cb = cb.density(density).friction(0.7).restitution(0.12).collision_groups(Self::debris_groups()).user_data(id as u128);
            if role == Role::Intact {
                cb = cb.active_events(ActiveEvents::CONTACT_FORCE_EVENTS).contact_force_event_threshold(break_force * 0.9);
            }
            self.w.insert_collider(cb.build(), Some(body));
        }
        self.objs.insert(id, Obj { role, body, mesh, kit, break_force, age: 0.0, still: 0.0, fade: None, ttl, set });
        self.spawned.push(id);
        self.spawned_frame += 1;
        self.stats.spawned += 1;
        self.stats.peak_bodies = self.stats.peak_bodies.max(self.objs.len());
        self.stats.peak_spawn_frame = self.stats.peak_spawn_frame.max(self.spawned_frame);
        id
    }

    /// Stand a solid (placed props: sleeping until touched). `break_force` None = a rigid block
    /// that never shatters. Returns None when the caps leave no room.
    pub fn place(&mut self, kit: Arc<Kit>, at: Vec3, rot: Quat, density: f32, break_force: Option<f32>, set: u32) -> Option<ObjId> {
        if self.room() == 0 || self.budget() == 0 {
            self.stats.refused += 1;
            return None;
        }
        let role = if break_force.is_some() { Role::Intact } else { Role::Block };
        let hulls = kit.hulls.clone();
        let mesh = kit.intact.clone();
        Some(self.insert(role, Pose::from_parts(rv(at), rq(rot)), &hulls, mesh, Some(kit), density, break_force.unwrap_or(f32::INFINITY), f32::INFINITY, set, true))
    }

    /// Join two objects at a world point. `Fixed`: held as placed (stiff); `Ball`: free to
    /// swing (a dangling limb). `limit`: the force (N) that snaps it (a limb comes off).
    pub fn joint(&mut self, a: ObjId, b: ObjId, at: Vec3, kind: JointKind, limit: f32) -> Option<ImpulseJointHandle> {
        let (ba, bb) = (self.objs.get(&a)?.body, self.objs.get(&b)?.body);
        let (pa, pb) = (*self.w.bodies[ba].position(), *self.w.bodies[bb].position());
        let la = pa.inverse_transform_point(rv(at));
        let lb = pb.inverse_transform_point(rv(at));
        let mut data = match kind {
            JointKind::Fixed => FixedJointBuilder::new().contacts_enabled(false).build().data,
            JointKind::Ball => SphericalJointBuilder::new().contacts_enabled(false).build().data,
        };
        // Frames that coincide as placed: the rest pose is the pose they were stood in.
        data.local_frame1 = Pose::from_parts(la, pa.rotation.inverse() * pb.rotation);
        data.local_frame2 = Pose::from_parts(lb, Rotation::IDENTITY);
        let h = self.w.insert_impulse_joint(ba, bb, data);
        self.joints.push(BreakJoint { joint: h, limit });
        Some(h)
    }

    pub fn joints_alive(&self) -> usize {
        self.joints.len()
    }

    /// Feed the marbles for this tick: `(key, position, radius)`. A marble that jumped (a new
    /// match, a capture carried off) is moved without a sweep, so it does not smash through.
    pub fn set_marbles(&mut self, list: &[(u32, Vec3, f32)]) {
        let keep: Vec<u32> = list.iter().map(|m| m.0).collect();
        let gone: Vec<u32> = self.marbles.keys().copied().filter(|k| !keep.contains(k)).collect();
        for k in gone {
            if let Some(p) = self.marbles.remove(&k) {
                self.w.remove_body(p.body);
            }
        }
        for &(key, pos, radius) in list {
            let to = rv(pos);
            match self.marbles.get_mut(&key) {
                Some(p) => {
                    let jump = (to - p.to).length() > 1.0 || (p.radius - radius).abs() > 1e-4;
                    if jump {
                        p.from = to;
                        if let Some(b) = self.w.bodies.get_mut(p.body) {
                            b.set_translation(to, false);
                        }
                    } else {
                        p.from = p.to;
                    }
                    p.to = to;
                    if (p.radius - radius).abs() > 1e-4 {
                        p.radius = radius;
                        let colliders: Vec<ColliderHandle> = self.w.bodies[p.body].colliders().to_vec();
                        for c in colliders {
                            if let Some(c) = self.w.colliders.get_mut(c) {
                                c.set_shape(SharedShape::ball(radius));
                            }
                        }
                    }
                }
                None => {
                    let body = self.w.insert_body(RigidBodyBuilder::kinematic_position_based().translation(to).build());
                    let c = ColliderBuilder::ball(radius).collision_groups(InteractionGroups::new(G_MARBLE, G_DEBRIS, InteractionTestMode::And)).user_data(MARBLE_TAG).friction(0.4).build();
                    self.w.insert_collider(c, Some(body));
                    self.marbles.insert(key, Proxy { body, from: to, to, radius });
                }
            }
        }
    }

    /// Advance one display tick (`substeps` Rapier steps, the marbles moved in between).
    pub fn step(&mut self) {
        let n = self.caps.substeps.max(1);
        self.w.integration_parameters.dt = 1.0 / 60.0 / n as f32;
        for k in 0..n {
            let t = (k + 1) as f32 / n as f32;
            for p in self.marbles.values() {
                if let Some(b) = self.w.bodies.get_mut(p.body) {
                    b.set_next_kinematic_translation(p.from + (p.to - p.from) * t);
                }
            }
            self.events.0.lock().unwrap().clear();
            self.w.step_with_events(&(), &self.events);
            self.after_substep();
        }
        self.stats.steps += 1;
        self.flush_pending();
        self.lifetimes(1.0 / 60.0);
    }

    fn after_substep(&mut self) {
        let dt = self.w.integration_parameters.dt;
        let events = std::mem::take(&mut *self.events.0.lock().unwrap());
        for (c1, c2, force) in events {
            self.stats.contacts += 1;
            for (me, other) in [(c1, c2), (c2, c1)] {
                let Some(id) = self.w.colliders.get(me).map(|c| c.user_data) else { continue };
                if id >= MARBLE_TAG {
                    continue;
                }
                let id = id as ObjId;
                let Some(o) = self.objs.get(&id) else { continue };
                // A marble breaks at the limit; a knock from a neighbour or the ground needs more
                // (so a settling stack or a springy joint does not crush its own parts).
                let by_marble = self.w.colliders.get(other).is_some_and(|c| c.user_data >= MARBLE_TAG);
                let limit = if by_marble { o.break_force } else { o.break_force * 2.5 };
                if o.role == Role::Intact && force >= limit && !self.pending.iter().any(|p| p.0 == id) {
                    let from = self.w.colliders.get(other).map(|c| bv(c.position().translation)).unwrap_or(Vec3::ZERO);
                    self.pending.push_back((id, from, force / limit));
                }
            }
        }
        // Joints that took more than they can hold let go.
        let mut snapped = Vec::new();
        for (i, j) in self.joints.iter().enumerate() {
            match self.w.impulse_joints.get(j.joint) {
                Some(ij) => {
                    let imp = ij.impulses;
                    let lin = (imp[0] * imp[0] + imp[1] * imp[1] + imp[2] * imp[2]).sqrt();
                    if lin / dt > j.limit {
                        snapped.push(i);
                    }
                }
                None => snapped.push(i),
            }
        }
        for i in snapped.into_iter().rev() {
            let j = self.joints.swap_remove(i);
            if self.w.impulse_joints.get(j.joint).is_some() {
                let p = self.w.impulse_joints.get(j.joint).map(|ij| ij.body1()).and_then(|b| self.w.bodies.get(b)).map(|b| bv(b.translation())).unwrap_or(Vec3::ZERO);
                self.w.remove_impulse_joint(j.joint);
                self.stats.joints_snapped += 1;
                self.cracks.push(Crack { pos: p, strength: 500.0 });
            }
        }
    }

    fn flush_pending(&mut self) {
        let mut tries = self.pending.len();
        while tries > 0 {
            tries -= 1;
            let Some((id, from, over)) = self.pending.pop_front() else { break };
            match self.shatter(id, from, over) {
                Shatter::Done | Shatter::Gone => {}
                Shatter::Later => {
                    self.stats.deferred += 1;
                    self.pending.push_back((id, from, over));
                }
            }
        }
    }

    /// Make room for `need` bodies by removing the oldest debris (fading first, then resting).
    fn evict(&mut self, need: usize) -> usize {
        let mut freed = 0;
        if self.room() >= need {
            return need;
        }
        let mut cands: Vec<(u8, f32, ObjId)> = self
            .objs
            .iter()
            .filter(|(_, o)| matches!(o.role, Role::Debris | Role::Chip))
            .map(|(id, o)| {
                let rank = if o.fade.is_some() { 0 } else if o.still > 0.2 { 1 } else { 2 };
                (rank, -o.age, *id)
            })
            .collect();
        cands.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for (_, _, id) in cands {
            if self.room() >= need {
                break;
            }
            self.remove(id);
            self.stats.evicted += 1;
            freed += 1;
        }
        let _ = freed;
        self.room()
    }

    pub fn remove(&mut self, id: ObjId) {
        if let Some(o) = self.objs.remove(&id) {
            self.w.remove_body(o.body);
            self.removed.push(id);
            self.stats.despawned += 1;
        }
    }

    /// Break an Intact solid now (from `from`, `over` = how far past its limit). `Later` if the
    /// frame's spawn budget is spent; it stays standing if even the coarse cut does not fit.
    pub fn shatter(&mut self, id: ObjId, from: Vec3, over: f32) -> Shatter {
        let Some(o) = self.objs.get(&id) else { return Shatter::Gone };
        if o.role != Role::Intact {
            return Shatter::Gone;
        }
        let Some(kit) = o.kit.clone() else { return Shatter::Gone };
        // Pieces made this frame (the solid's own body is freed first, so the cap needs one less).
        let make = |l: &Vec<KitPiece>| l.len();
        let need = |l: &Vec<KitPiece>| l.len().saturating_sub(1);
        if make(&kit.coarse) > self.caps.spawn_per_frame {
            self.stats.refused += 1;
            return Shatter::Done;
        }
        let mut list = if self.caps.fine && make(&kit.fine) <= self.caps.spawn_per_frame { &kit.fine } else { &kit.coarse };
        if make(list) > self.budget() {
            if make(&kit.coarse) > self.budget() {
                return Shatter::Later;
            }
            list = &kit.coarse;
        }
        if self.evict(need(list)) < need(list) {
            list = &kit.coarse;
            if self.evict(need(list)) < need(list) {
                self.stats.refused += 1;
                return Shatter::Done;
            }
        }
        let (pose, lin, ang, set) = {
            let o = &self.objs[&id];
            let b = &self.w.bodies[o.body];
            (*b.position(), b.linvel(), b.angvel(), o.set)
        };
        let ttl = self.caps.debris_life;
        let pieces: Vec<(Vec3, Vec<Vec3>, Arc<MeshData>)> = list.iter().map(|p| (p.center, p.hull.clone(), p.mesh.clone())).collect();
        self.remove(id);
        let hit_local = bv(pose.inverse_transform_point(rv(from)));
        let kick = 1.2 + over.min(4.0) * 0.9;
        let mut first = None;
        for (center, hull, mesh) in pieces {
            let at = pose.transform_point(rv(center));
            let out = (center - hit_local * 0.35).normalize_or(Vec3::Y);
            let out = bv(pose.rotation * rv(out));
            let r = at - pose.translation;
            let mut v = lin + ang.cross(r) + rv(out * kick + Vec3::Y * kick * 0.5);
            v += Vector::new(self.rng.range(-0.4, 0.4) as f32, 0.0, self.rng.range(-0.4, 0.4) as f32);
            let life = ttl * (0.8 + self.rng.next() as f32 * 0.4);
            let pid = self.insert(Role::Debris, Pose::from_parts(at, pose.rotation), &[hull], mesh, None, 1.0, f32::INFINITY, life, set, false);
            if let Some(b) = self.w.bodies.get_mut(self.objs[&pid].body) {
                b.set_linvel(v, true);
                let spin = Vector::new(self.rng.range(-6.0, 6.0) as f32, self.rng.range(-6.0, 6.0) as f32, self.rng.range(-6.0, 6.0) as f32);
                b.set_angvel(ang + spin, true);
            }
            first.get_or_insert(pid);
        }
        self.stats.breaks += 1;
        self.cracks.push(Crack { pos: bv(pose.translation), strength: (380.0 + over * 260.0).min(1200.0) });
        Shatter::Done
    }

    /// An impact from outside (a race wall hit, a scripted smash): shove everything within
    /// `radius` and break solids hit hard enough. Returns how many solids broke.
    pub fn impact(&mut self, pos: Vec3, impulse: Vec3, radius: f32) -> u32 {
        let mut broke = 0;
        let ids: Vec<ObjId> = self.objs.keys().copied().collect();
        for id in ids {
            let Some(o) = self.objs.get(&id) else { continue };
            let Some(b) = self.w.bodies.get_mut(o.body) else { continue };
            let p = bv(b.translation());
            let d = p.distance(pos);
            if d > radius {
                continue;
            }
            let k = 1.0 - d / radius;
            let dir = (p - pos).normalize_or(Vec3::Y);
            let j = impulse.length() * k;
            let m = b.mass().max(1e-4);
            b.apply_impulse(rv(dir * j * m + impulse * k * m * 0.3), true);
            let dv = j;
            if o.role == Role::Intact && dv * m * 60.0 >= o.break_force {
                self.pending.push_back((id, pos, dv * m * 60.0 / o.break_force));
                broke += 1;
            }
        }
        broke
    }

    /// A puff of splinters (short-lived chips) from `pos` along `dir`, in `color`.
    pub fn burst(&mut self, pos: Vec3, dir: Vec3, color: u32, n: usize, speed: f32) -> usize {
        let n = n.min(self.budget()).min(self.room());
        if n == 0 {
            return 0;
        }
        let r = Recipe { parts: vec![Part { shape: super::fracture::Shape::Box(Vec3::splat(0.09)), offset: Vec3::ZERO, color }], fine: 6, coarse: 3, style: Style::Chunks, seed: color ^ 0x51ab };
        let kit = self.kit(&r);
        let mut made = 0;
        for i in 0..n {
            let p = &kit.fine[i % kit.fine.len()];
            let jitter = Vec3::new(self.rng.range(-1.0, 1.0) as f32, self.rng.range(0.2, 1.0) as f32, self.rng.range(-1.0, 1.0) as f32);
            let v = (dir.normalize_or(Vec3::Y) + jitter * 0.8).normalize() * speed * (0.6 + self.rng.next() as f32 * 0.6);
            let id = self.insert(Role::Chip, Pose::from_parts(rv(pos + jitter * 0.05), Rotation::IDENTITY), std::slice::from_ref(&p.hull), p.mesh.clone(), None, 0.6, f32::INFINITY, 1.4, 0, false);
            if let Some(b) = self.w.bodies.get_mut(self.objs[&id].body) {
                b.set_linvel(rv(v), true);
                b.set_angvel(Vector::new(self.rng.range(-12.0, 12.0) as f32, self.rng.range(-12.0, 12.0) as f32, self.rng.range(-12.0, 12.0) as f32), true);
            }
            made += 1;
        }
        made
    }

    /// Remove everything placed in a set (a new match, a new field) and all debris.
    pub fn clear(&mut self) {
        let ids: Vec<ObjId> = self.objs.keys().copied().collect();
        for id in ids {
            self.remove(id);
        }
        for j in std::mem::take(&mut self.joints) {
            self.w.remove_impulse_joint(j.joint);
        }
        self.pending.clear();
    }

    fn lifetimes(&mut self, dt: f32) {
        let mut gone = Vec::new();
        for (id, o) in self.objs.iter_mut() {
            o.age += dt;
            let Some(b) = self.w.bodies.get(o.body) else { continue };
            let p = b.translation();
            if p.y < -6.0 || p.x.abs() > 60.0 || p.z.abs() > 60.0 {
                gone.push(*id);
                continue;
            }
            if matches!(o.role, Role::Intact | Role::Block) {
                continue;
            }
            let slow = b.is_sleeping() || (b.linvel().length() < 0.08 && b.angvel().length() < 0.3);
            o.still = if slow { o.still + dt } else { 0.0 };
            if o.fade.is_none() && (o.still > self.caps.rest_fade || o.age > o.ttl) {
                o.fade = Some(0.0);
            }
            if let Some(f) = &mut o.fade {
                *f += dt / 0.7;
                if *f >= 1.0 {
                    gone.push(*id);
                }
            }
        }
        for id in gone {
            self.remove(id);
        }
    }

    /// Take the breaks worth hearing since the last call.
    pub fn take_cracks(&mut self) -> Vec<Crack> {
        std::mem::take(&mut self.cracks)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JointKind {
    Fixed,
    Ball,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shatter {
    Done,
    Later,
    Gone,
}
