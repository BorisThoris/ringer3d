//! Marble Mountain: the race's one hand-designed track, as data and the geometry built from it
//! (port of `roblox/src/ReplicatedStorage/Ringer/RaceTrack.luau`).
//!
//! A path is a list of waypoints (x, y, z, track width, flags), smoothed with a Catmull-Rom
//! spline and sampled every [`STEP`] studs into [`Frame`]s: position, tangent, a banked right
//! vector, the surface's up, and the flags (walls, floor, roof, boost). The main path runs
//! summit to finish; branch paths leave it at a fork (taken by keeping right) and rejoin it
//! further down.
//!
//! Units are Roblox studs, kept as they were: this is its own sim, not tied to the ring game.
//! All coordinates are relative to the track's origin; [`ORIGIN`] is where the Roblox build put
//! the mountain and is only of interest to a renderer that wants the same placement.

use crate::jsmath;
use std::sync::OnceLock;

/// Studs between samples.
pub const STEP: f64 = 4.0;
/// Where the Roblox build stands the mountain (far from the lobby). Not used by the sim.
pub const ORIGIN: [f64; 3] = [-6000.0, 0.0, 0.0];
pub const NAME: &str = "Marble Mountain";
/// Height of the side walls, studs (for the renderer).
pub const WALL_H: f64 = 4.0;
/// The finish line, this far before the main path's end.
pub const FINISH_S_FROM_END: f64 = 220.0;
/// The layout's version. Bumped whenever the course changes shape: times, boards and ghosts are
/// kept per version, so a record set on an old layout never stands on a new one.
pub const VERSION: u32 = 2;

/// One sample of a path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// Centre of the track surface.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Tangent (unit).
    pub tx: f64,
    pub ty: f64,
    pub tz: f64,
    /// Right, banked (unit).
    pub rx: f64,
    pub ry: f64,
    pub rz: f64,
    /// Surface up (unit).
    pub ux: f64,
    pub uy: f64,
    pub uz: f64,
    /// Track width.
    pub w: f64,
    pub walls: bool,
    /// False over a gap (a jump: nothing is drawn, the marble flies).
    pub floor: bool,
    /// True in the tunnel.
    pub roof: bool,
    /// 0 none, else the boost's strength.
    pub boost: f64,
    pub section: &'static str,
}

/// What a renderer should draw for a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentKind {
    /// Floor, walls.
    Track,
    /// Floor without walls (the Ice Bridge).
    Open,
    /// No floor: the air over a jump's gap.
    Gap,
    /// Floor, walls and a roof.
    Tunnel,
    /// A boost pad on the floor.
    Boost,
}

impl Frame {
    pub fn kind(&self) -> SegmentKind {
        if !self.floor {
            SegmentKind::Gap
        } else if self.boost > 0.0 {
            SegmentKind::Boost
        } else if self.roof {
            SegmentKind::Tunnel
        } else if !self.walls {
            SegmentKind::Open
        } else {
            SegmentKind::Track
        }
    }
    pub fn position(&self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }
    pub fn tangent(&self) -> [f64; 3] {
        [self.tx, self.ty, self.tz]
    }
    pub fn right(&self) -> [f64; 3] {
        [self.rx, self.ry, self.rz]
    }
    pub fn up(&self) -> [f64; 3] {
        [self.ux, self.uy, self.uz]
    }
    /// The bank angle, radians (positive: the right side is raised).
    pub fn bank(&self) -> f64 {
        jsmath::atan2(self.ry, jsmath::sqrt(self.rx * self.rx + self.rz * self.rz))
    }
    /// Track-origin position of a track-space point (`u` across, `h` above the surface).
    pub fn world(&self, u: f64, h: f64) -> [f64; 3] {
        [
            self.x + self.rx * u + self.ux * h,
            self.y + self.ry * u + self.uy * h,
            self.z + self.rz * u + self.uz * h,
        ]
    }
}

/// The course's paths. `ORDER` is the order the sim checks them in (it matters).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PathId {
    Main = 0,
    /// The Ice Bridge: narrow, no walls, keep right at The Fork.
    Bridge = 1,
    /// The Waterfall Chute: off the outside of the Corkscrew, skips the tunnel.
    Falls = 2,
}

impl PathId {
    pub const ORDER: [PathId; 3] = [PathId::Main, PathId::Bridge, PathId::Falls];
    pub fn name(self) -> &'static str {
        match self {
            PathId::Main => "main",
            PathId::Bridge => "bridge",
            PathId::Falls => "falls",
        }
    }
}

/// A point on another path: where a branch leaves (fork) or rejoins (merge) it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub path: PathId,
    pub s: f64,
}

#[derive(Clone, Debug)]
pub struct Path {
    pub id: PathId,
    pub frames: Vec<Frame>,
    /// Arc length covered by the frames: `(frames.len() - 1) * STEP`.
    pub length: f64,
    pub fork: Option<Anchor>,
    pub merge: Option<Anchor>,
}

#[derive(Clone, Debug)]
pub struct Course {
    /// Indexed by `PathId as usize`.
    pub paths: [Path; 3],
    /// The finish line's s on the main path.
    pub finish: f64,
    /// Checkpoints (s on main), the first is the start. Respawns go to the last one passed.
    pub checkpoints: Vec<f64>,
    /// Stars on the learnable lines, sorted down the course (a star's index is its id).
    pub stars: Vec<Star>,
    pub name: &'static str,
}

/// A star: a row of three on the inside of each main section's sharpest bend. Picked up by
/// passing within [`super::sim::STAR_R`] of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Star {
    pub path: PathId,
    pub s: f64,
    /// Track-origin position (3 studs above the surface).
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Course {
    /// The course, built once.
    pub fn get() -> &'static Course {
        static COURSE: OnceLock<Course> = OnceLock::new();
        COURSE.get_or_init(build_course)
    }
    pub fn path(&self, id: PathId) -> &Path {
        &self.paths[id as usize]
    }
}

// ---- The course -------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Wp {
    x: f64,
    y: f64,
    z: f64,
    w: f64,
    nowalls: bool,
    gap: bool,
    roof: bool,
    boost: bool,
    /// Only shapes the line (kept for the record; the Luau never reads it either).
    #[allow(dead_code)]
    kicker: bool,
    section: Option<&'static str>,
}

const fn p(x: f64, y: f64, z: f64, w: f64) -> Wp {
    Wp {
        x,
        y,
        z,
        w,
        nowalls: false,
        gap: false,
        roof: false,
        boost: false,
        kicker: false,
        section: None,
    }
}

impl Wp {
    const fn sec(mut self, s: &'static str) -> Wp {
        self.section = Some(s);
        self
    }
    const fn boost(mut self) -> Wp {
        self.boost = true;
        self
    }
    const fn gap(mut self) -> Wp {
        self.gap = true;
        self
    }
    const fn roof(mut self) -> Wp {
        self.roof = true;
        self
    }
    const fn nowalls(mut self) -> Wp {
        self.nowalls = true;
        self
    }
    const fn kicker(mut self) -> Wp {
        self.kicker = true;
        self
    }
    fn coord(&self, k: usize) -> f64 {
        match k {
            0 => self.x,
            1 => self.y,
            _ => self.z,
        }
    }
}

const W: f64 = 30.0;

#[rustfmt::skip]
const MAIN: &[Wp] = &[
    // Summit Drop: the start deck tips straight over into a steep plunge off the peak (no flat to
    // crawl along), then two rollers where the slope eases and steepens again. Downhill all the
    // way, so nothing ever stalls in a dip.
    p(0.0, 902.0, 0.0, 34.0).sec("Summit Drop"),
    p(30.0, 897.0, 0.0, 34.0),
    p(90.0, 866.0, 0.0, 32.0),
    p(150.0, 846.0, 2.0, W),
    p(190.0, 836.0, 4.0, W),
    p(225.0, 821.0, 6.0, W),
    p(262.0, 811.0, 8.0, W),
    p(300.0, 796.0, 10.0, W),
    // Snowcap Esses: three linked curves down the snowfield.
    p(390.0, 770.0, 50.0, W).sec("Snowcap Esses"),
    p(450.0, 752.0, 130.0, W),
    p(455.0, 735.0, 225.0, W),
    p(400.0, 718.0, 300.0, W),
    p(385.0, 700.0, 390.0, W),
    p(440.0, 684.0, 460.0, W),
    // The Fork: keep right for the Ice Bridge, left for the long Spiral round the pillar.
    p(530.0, 668.0, 500.0, 40.0).sec("The Fork"),
    p(640.0, 655.0, 505.0, W).sec("Pillar Spiral"),
    p(760.0, 642.0, 545.0, W),
    p(850.0, 630.0, 640.0, W),
    p(860.0, 618.0, 760.0, W),
    p(790.0, 606.0, 850.0, W),
    p(690.0, 594.0, 880.0, W),
    // Pine Canyon: a twisting run through the forest, and the Canyon Leap over the gorge.
    p(620.0, 580.0, 900.0, W).sec("Pine Canyon"),
    p(560.0, 560.0, 980.0, W),
    p(520.0, 540.0, 1080.0, W),
    p(540.0, 520.0, 1170.0, W),
    // Boost pads on the run-up and the lip, so everyone arrives fast enough to clear the gorge.
    p(600.0, 506.0, 1240.0, W).boost(),
    // The kicker rises at the lip; the landing ramp is 40 studs below, over the gorge.
    p(650.0, 512.0, 1280.0, W).kicker().boost().sec("Canyon Leap"),
    p(680.0, 514.0, 1300.0, W).gap(),
    p(716.0, 470.0, 1326.0, 36.0).gap(),
    p(776.0, 450.0, 1366.0, 36.0),
    p(846.0, 438.0, 1406.0, W),
    p(900.0, 430.0, 1436.0, W),
    // The Corkscrew: a tight banked hairpin down the cliff, boost pads on the inside line.
    p(950.0, 430.0, 1440.0, W).sec("Corkscrew"),
    p(1040.0, 420.0, 1420.0, W).boost(),
    p(1090.0, 410.0, 1350.0, W),
    p(1070.0, 398.0, 1270.0, W),
    p(990.0, 386.0, 1230.0, W),
    p(900.0, 372.0, 1240.0, W),
    // Glow Tunnel: into the mountain, rings of light overhead.
    p(820.0, 355.0, 1270.0, W).roof().sec("Glow Tunnel"),
    p(740.0, 330.0, 1330.0, W).roof(),
    p(690.0, 305.0, 1420.0, W).roof(),
    p(690.0, 280.0, 1520.0, W).roof(),
    p(740.0, 258.0, 1600.0, W),
    // Valley Sprint: long fast sweepers through the meadow, boost pads, the finish by the lake.
    p(830.0, 230.0, 1660.0, W).sec("Valley Sprint").boost(),
    p(940.0, 200.0, 1700.0, W),
    p(1060.0, 165.0, 1720.0, W),
    p(1180.0, 130.0, 1700.0, W).boost(),
    p(1300.0, 100.0, 1660.0, W),
    p(1420.0, 75.0, 1640.0, W),
    p(1540.0, 55.0, 1650.0, W).boost(),
    // River Leap: the finale, after both routes have rejoined. Boost pads, a kicker, the river
    // under the gap, and a long wide landing in sight of the finish line.
    p(1610.0, 49.0, 1664.0, W).boost(),
    p(1650.0, 52.0, 1672.0, W).kicker().boost().sec("River Leap"),
    p(1672.0, 53.0, 1677.0, W).gap(),
    p(1700.0, 44.0, 1683.0, 40.0).gap(),
    p(1740.0, 38.0, 1690.0, 40.0),
    p(1800.0, 34.0, 1700.0, 36.0).sec("Finish"),
    p(1880.0, 32.0, 1710.0, 40.0),
    p(1960.0, 32.0, 1714.0, 40.0),
    p(2040.0, 32.0, 1716.0, 40.0),
    p(2080.0, 32.0, 1716.0, 40.0),
];

// The Ice Bridge: narrow, no walls, straight over the chasm from the fork to the spiral's end.
#[rustfmt::skip]
const ICE_BRIDGE: &[Wp] = &[
    p(530.0, 668.0, 500.0, 24.0).nowalls().sec("Ice Bridge"),
    p(575.0, 650.0, 600.0, 13.0).nowalls(),
    p(615.0, 628.0, 700.0, 12.0).nowalls(),
    p(650.0, 606.0, 800.0, 12.0).nowalls(),
    p(690.0, 594.0, 880.0, 14.0).nowalls(),
];

// The Waterfall Chute: off the outside of the Corkscrew, sweeping down the cliff face beside the
// falls, one jump over the plunge pool, rejoining the Valley Sprint (it skips the tunnel).
#[rustfmt::skip]
const WATERFALL: &[Wp] = &[
    p(1040.0, 420.0, 1420.0, 24.0).sec("Waterfall Chute"),
    p(1100.0, 408.0, 1440.0, 23.0),
    p(1148.0, 390.0, 1468.0, 22.0),
    p(1168.0, 368.0, 1508.0, 22.0),
    p(1172.0, 356.0, 1545.0, 22.0),
    p(1172.0, 360.0, 1575.0, 22.0).kicker(),
    p(1172.0, 356.0, 1600.0, 22.0).gap(),
    p(1172.0, 292.0, 1650.0, 26.0).gap(),
    p(1172.0, 266.0, 1700.0, 26.0),
    p(1185.0, 225.0, 1735.0, 22.0),
    p(1230.0, 165.0, 1745.0, 20.0),
    // Run alongside the valley track before joining it, so the merge is a gentle angle.
    p(1310.0, 122.0, 1722.0, 22.0),
    p(1400.0, 90.0, 1690.0, 24.0),
    p(1470.0, 70.0, 1665.0, 26.0),
    p(1540.0, 55.0, 1650.0, W),
];

// ---- Spline -----------------------------------------------------------------------------------

/// Luau's `math.clamp`.
#[inline]
pub(crate) fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    let r = if v < lo { lo } else { v };
    if r > hi { hi } else { r }
}

#[inline]
pub(crate) fn fmax(a: f64, b: f64) -> f64 {
    if a > b { a } else { b }
}

#[inline]
pub(crate) fn fmin(a: f64, b: f64) -> f64 {
    if a < b { a } else { b }
}

fn catmull(p0: &Wp, p1: &Wp, p2: &Wp, p3: &Wp, t: f64, k: usize) -> f64 {
    let (a, b, c, d) = (p0.coord(k), p1.coord(k), p2.coord(k), p3.coord(k));
    let t2 = t * t;
    let t3 = t * t * t;
    0.5 * ((2.0 * b)
        + (-a + c) * t
        + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
        + (-a + 3.0 * b - 3.0 * c + d) * t3)
}

fn unit(x: f64, y: f64, z: f64) -> (f64, f64, f64) {
    let m = jsmath::sqrt(x * x + y * y + z * z);
    if m < 1e-9 {
        return (0.0, 0.0, 1.0);
    }
    (x / m, y / m, z / m)
}

struct Dense {
    x: f64,
    y: f64,
    z: f64,
    w: f64,
    src: usize,
    nxt: usize,
    t: f64,
}

/// Sample a waypoint list into frames every STEP studs.
fn build(id: PathId, pts: &[Wp]) -> Path {
    // 1. Dense points along the spline, each with the waypoint data of the segment it is in.
    let n = pts.len();
    let mut dense: Vec<Dense> = Vec::with_capacity(n * 40);
    // A gap must not bend the track on either side of it: the lip carries straight on from the
    // approach, and the landing starts along its own ramp.
    let ext = |a: &Wp, b: &Wp| -> Wp { p(2.0 * b.x - a.x, 2.0 * b.y - a.y, 2.0 * b.z - a.z, b.w) };
    for i in 0..n - 1 {
        let mut p0 = pts[i.saturating_sub(1)];
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let mut p3 = pts[(i + 2).min(n - 1)];
        if p2.gap && !p1.gap {
            p3 = ext(&p1, &p2);
        }
        if p1.gap && p0.gap && !p2.gap {
            p0 = ext(&p2, &p1);
        }
        if p1.gap && !p0.gap && p2.gap {
            // inside the gap (lip to landing): straight, nothing is drawn here
            p0 = ext(&p2, &p1);
            p3 = ext(&p1, &p2);
        }
        let sub = 40;
        for j in 0..sub {
            let t = j as f64 / sub as f64;
            dense.push(Dense {
                x: catmull(&p0, &p1, &p2, &p3, t, 0),
                y: catmull(&p0, &p1, &p2, &p3, t, 1),
                z: catmull(&p0, &p1, &p2, &p3, t, 2),
                w: p1.w + (p2.w - p1.w) * t,
                src: i,
                nxt: i + 1,
                t,
            });
        }
    }
    let last = pts[n - 1];
    dense.push(Dense {
        x: last.x,
        y: last.y,
        z: last.z,
        w: last.w,
        src: n - 1,
        nxt: n - 1,
        t: 0.0,
    });
    // 2. Arc length, then resample every STEP studs.
    let nd = dense.len();
    let mut acc = vec![0.0f64; nd];
    for i in 1..nd {
        let (a, b) = (&dense[i - 1], &dense[i]);
        let (dx, dy, dz) = (b.x - a.x, b.y - a.y, b.z - a.z);
        acc[i] = acc[i - 1] + jsmath::sqrt(dx * dx + dy * dy + dz * dz);
    }
    let length = acc[nd - 1];
    let mut frames: Vec<Frame> = Vec::new();
    let mut j = 0usize;
    let mut section = "Course";
    let count = jsmath::floor(length / STEP) as usize;
    for k in 0..=count {
        let s = k as f64 * STEP;
        // Luau (1-based): while j < #dense - 1 and acc[j + 1] < s
        while j + 1 < nd - 1 && acc[j + 1] < s {
            j += 1;
        }
        let (a, b) = (&dense[j], &dense[j + 1]);
        let seg = fmax(1e-6, acc[j + 1] - acc[j]);
        let f = clamp((s - acc[j]) / seg, 0.0, 1.0);
        let src = &pts[a.src];
        let nxt = &pts[a.nxt];
        if let Some(sec) = src.section {
            section = sec;
        }
        // A flag holds over a waypoint's whole segment only when both ends carry it (a gap runs
        // from its first flagged waypoint to the last), except boosts, which mark one waypoint.
        let both = |fs: bool, fn_: bool| fs && (fn_ || a.t < 0.5);
        frames.push(Frame {
            x: a.x + (b.x - a.x) * f,
            y: a.y + (b.y - a.y) * f,
            z: a.z + (b.z - a.z) * f,
            tx: 0.0,
            ty: 0.0,
            tz: 1.0,
            rx: 1.0,
            ry: 0.0,
            rz: 0.0,
            ux: 0.0,
            uy: 1.0,
            uz: 0.0,
            w: a.w + (b.w - a.w) * f,
            walls: !both(src.nowalls, nxt.nowalls),
            floor: !(src.gap && nxt.gap),
            roof: both(src.roof, nxt.roof),
            boost: if src.boost && a.t < 0.35 { 1.0 } else { 0.0 },
            section,
        });
    }
    // 3. Tangents, then bank into the turns (from the horizontal curvature, smoothed), then right/up.
    let m = frames.len();
    let mut curv = vec![0.0f64; m];
    for i in 0..m {
        let pf = frames[i.saturating_sub(1)];
        let qf = frames[(i + 1).min(m - 1)];
        let (tx, ty, tz) = unit(qf.x - pf.x, qf.y - pf.y, qf.z - pf.z);
        frames[i].tx = tx;
        frames[i].ty = ty;
        frames[i].tz = tz;
    }
    for i in 0..m {
        let pf = &frames[i.saturating_sub(3)];
        let qf = &frames[(i + 3).min(m - 1)];
        // Signed horizontal curvature: the turn of the heading per stud (positive = turning right).
        let h1 = jsmath::atan2(pf.tz, pf.tx);
        let h2 = jsmath::atan2(qf.tz, qf.tx);
        let d = jsmath::atan2(jsmath::sin(h2 - h1), jsmath::cos(h2 - h1));
        // On near-vertical stretches the heading is noise: no turn there.
        let horiz = fmin(
            jsmath::sqrt(pf.tx * pf.tx + pf.tz * pf.tz),
            jsmath::sqrt(qf.tx * qf.tx + qf.tz * qf.tz),
        );
        curv[i] = if horiz < 0.35 {
            0.0
        } else {
            d / fmax(1.0, 6.0 * STEP)
        };
    }
    for i in 0..m {
        let mut sum = 0.0f64;
        let mut cnt = 0.0f64;
        for c in &curv[i.saturating_sub(10)..=(i + 10).min(m - 1)] {
            sum += *c;
            cnt += 1.0;
        }
        let c = sum / cnt;
        let fr = &mut frames[i];
        // Flat right vector (horizontal, perpendicular to the heading), then roll it by the bank.
        let (mut rx, mut rz) = (-fr.tz, fr.tx);
        let rm = jsmath::sqrt(rx * rx + rz * rz);
        rx /= fmax(rm, 1e-6);
        rz /= fmax(rm, 1e-6);
        // The bank a turn needs at the design speed: tan(bank) = v^2 / (g r), with v = 80 studs/s
        // and g = 110, so v^2/g = 58 studs. A 100-stud-radius turn banks 30 degrees, a 300-stud
        // one 11. (`libm::atan`: jsmath has no atan, and libm is what jsmath wraps.)
        let bank = clamp(libm::atan(58.0 * c), -0.45, 0.45);
        // Rodrigues: rotate (rx, 0, rz) about the tangent by `bank`.
        let (tx, ty, tz) = (fr.tx, fr.ty, fr.tz);
        let (cb, sb) = (jsmath::cos(bank), jsmath::sin(bank));
        let (cx, cy, cz) = (ty * rz - tz * 0.0, tz * rx - tx * rz, tx * 0.0 - ty * rx); // t x r
        let dot = tx * rx + tz * rz;
        let nrx = rx * cb + cx * sb + tx * dot * (1.0 - cb);
        let nry = 0.0 * cb + cy * sb + ty * dot * (1.0 - cb);
        let nrz = rz * cb + cz * sb + tz * dot * (1.0 - cb);
        let (nrx, nry, nrz) = unit(nrx, nry, nrz);
        fr.rx = nrx;
        fr.ry = nry;
        fr.rz = nrz;
        // up = right x tangent
        let (mut ux, mut uy, mut uz) = unit(
            nry * tz - nrz * ty,
            nrz * tx - nrx * tz,
            nrx * ty - nry * tx,
        );
        if uy < 0.0 {
            ux = -ux;
            uy = -uy;
            uz = -uz;
        }
        fr.ux = ux;
        fr.uy = uy;
        fr.uz = uz;
    }
    Path {
        id,
        frames,
        length: count as f64 * STEP,
        fork: None,
        merge: None,
    }
}

// ---- Queries ----------------------------------------------------------------------------------

impl Path {
    /// The frame at arc length `s` (interpolated between samples; flags from the earlier one).
    pub fn frame(&self, s: f64) -> Frame {
        let fs = &self.frames;
        let n = fs.len();
        let x = clamp(s / STEP, 0.0, (n - 1) as f64);
        let fi = jsmath::floor(x);
        let f = x - fi;
        let i = fi as usize;
        let ib = (i + 1).min(n - 1);
        let (a, b) = (&fs[i], &fs[ib]);
        if f < 1e-6 || i == ib {
            return *a;
        }
        let l = |p: f64, q: f64| p + (q - p) * f;
        Frame {
            x: l(a.x, b.x),
            y: l(a.y, b.y),
            z: l(a.z, b.z),
            tx: l(a.tx, b.tx),
            ty: l(a.ty, b.ty),
            tz: l(a.tz, b.tz),
            rx: l(a.rx, b.rx),
            ry: l(a.ry, b.ry),
            rz: l(a.rz, b.rz),
            ux: l(a.ux, b.ux),
            uy: l(a.uy, b.uy),
            uz: l(a.uz, b.uz),
            w: l(a.w, b.w),
            ..*a
        }
    }

    /// The nearest point on the path to (x, y, z), searching samples from `s0` to `s1`.
    /// Returns its s, the point's offsets along the frame's right (u) and up (h), and how far
    /// the point still is along the track from s (near 0 unless it lies beyond either end of
    /// the searched stretch).
    pub fn nearest(&self, x: f64, y: f64, z: f64, s0: f64, s1: f64) -> (f64, f64, f64, f64) {
        let fs = &self.frames;
        let n = fs.len() as i64;
        // Luau (1-based): i0 = max(1, floor(s0/STEP)+1), i1 = min(#fs, floor(s1/STEP)+1).
        let i0 = (jsmath::floor(s0 / STEP) as i64).max(0);
        let i1 = (jsmath::floor(s1 / STEP) as i64).min(n - 1);
        let mut best = f64::INFINITY;
        // Luau indexes fs[i0] even when the range is empty; it never is in the sim's calls.
        // Clamped here so a stray call can't index out of bounds.
        let mut bi = i0.min(n - 1);
        let mut i = i0;
        while i <= i1 {
            let f = &fs[i as usize];
            let (dx, dy, dz) = (x - f.x, y - f.y, z - f.z);
            let d = dx * dx + dy * dy + dz * dz;
            if d < best {
                best = d;
                bi = i;
            }
            i += 1;
        }
        // Refine along the tangent within the sample's step.
        let f = &fs[bi as usize];
        let along = (x - f.x) * f.tx + (y - f.y) * f.ty + (z - f.z) * f.tz;
        let s = clamp(bi as f64 * STEP + along, 0.0, self.length);
        let g = self.frame(s);
        let (dx, dy, dz) = (x - g.x, y - g.y, z - g.z);
        (
            s,
            dx * g.rx + dy * g.ry + dz * g.rz,
            dx * g.ux + dy * g.uy + dz * g.uz,
            (dx * g.tx + dy * g.ty + dz * g.tz).abs(),
        )
    }
}

fn build_course() -> Course {
    let main = build(PathId::Main, MAIN);
    let mut bridge = build(PathId::Bridge, ICE_BRIDGE);
    let mut falls = build(PathId::Falls, WATERFALL);
    let anchor = |q: &Path, s0: f64, s1: f64, f: &Frame| -> Anchor {
        let (s, _, _, _) = q.nearest(f.x, f.y, f.z, s0, s1);
        Anchor { path: q.id, s }
    };
    let (bf, bl) = (bridge.frames[0], *bridge.frames.last().unwrap());
    let bfork = anchor(&main, 0.0, main.length, &bf);
    bridge.fork = Some(bfork);
    bridge.merge = Some(anchor(&main, bfork.s, main.length, &bl));
    let (ff, fl) = (falls.frames[0], *falls.frames.last().unwrap());
    let ffork = anchor(&main, 0.0, main.length, &ff);
    falls.fork = Some(ffork);
    falls.merge = Some(anchor(&main, ffork.s, main.length, &fl));
    let finish = main.length - FINISH_S_FROM_END;
    // Checkpoints every ~450 studs of the main path, plus the start; respawns go to the last one.
    // None within 300 studs before a gap: a respawn needs room to get up to speed for the jump.
    let mut gaps = Vec::new();
    for (i, f) in main.frames.iter().enumerate() {
        if !f.floor && (i == 0 || main.frames[i - 1].floor) {
            gaps.push(i as f64 * STEP);
        }
    }
    let mut checkpoints = vec![8.0];
    let mut s = 450.0;
    while s < finish - 100.0 {
        let mut at = s;
        for &g in &gaps {
            if at < g && at > g - 300.0 {
                at = g - 300.0;
            }
        }
        if at > checkpoints[checkpoints.len() - 1] + 100.0 {
            checkpoints.push(at);
        }
        s += 450.0;
    }
    let ends = [
        bfork.s,
        bridge.merge.unwrap().s,
        ffork.s,
        falls.merge.unwrap().s,
    ];
    let stars = build_stars(&main, finish, &ends);
    Course {
        paths: [main, bridge, falls],
        finish,
        checkpoints,
        stars,
        name: NAME,
    }
}

/// Stars: learnable lines. On the main path, a row of three on the inside of each section's
/// sharpest bend (the fast line, but tight against the wall and fighting the turn's pull). Only on
/// the main route: a full set means passing up both shortcuts, so stars and the gold medal are two
/// different goals. Sorted down the course.
fn build_stars(main: &Path, finish: f64, ends: &[f64; 4]) -> Vec<Star> {
    let fs = &main.frames;
    let n = fs.len();
    // Per section (in first-seen order; Luau keeps a hash, but the result is sorted anyway): the
    // frame index (0-based) and the turn there.
    let mut best: Vec<(&'static str, usize, f64)> = Vec::new();
    // Luau (1-based): for i = 8, #fs - 8.
    for i in 7..=n - 9 {
        let f = &fs[i];
        let mut clear = true;
        for k in i as i64 - 12..=i as i64 + 12 {
            if !fs[k.clamp(0, n as i64 - 1) as usize].floor {
                clear = false;
            }
        }
        // Not where the routes split or join: there the player is lining up for a route.
        let at = i as f64 * STEP;
        for &b in ends {
            if at > b - 100.0 && at < b + 160.0 {
                clear = false;
            }
        }
        if clear && at < finish - 60.0 {
            let (a, b) = (&fs[i - 6], &fs[i + 6]);
            let turn = (b.tx - a.tx) * f.rx + (b.ty - a.ty) * f.ry + (b.tz - a.tz) * f.rz;
            match best.iter_mut().find(|e| e.0 == f.section) {
                None => best.push((f.section, i, turn)),
                Some(cur) => {
                    if turn.abs() > cur.2.abs() {
                        cur.1 = i;
                        cur.2 = turn;
                    }
                }
            }
        }
    }
    let mut stars = Vec::new();
    for &(_, bi, turn) in &best {
        let f = &fs[bi];
        if turn.abs() > 0.05 {
            let s0 = bi as f64 * STEP - 10.0;
            let u = (if turn > 0.0 { 1.0 } else { -1.0 }) * (f.w / 2.0 - 5.0);
            for k in 0..3 {
                let s = s0 + k as f64 * 10.0;
                let g = main.frame(s);
                stars.push(Star {
                    path: main.id,
                    s,
                    x: g.x + g.rx * u + g.ux * 3.0,
                    y: g.y + g.ry * u + g.uy * 3.0,
                    z: g.z + g.rz * u + g.uz * 3.0,
                });
            }
        }
    }
    stars.sort_by(|p, q| p.s.total_cmp(&q.s));
    stars
}

impl Course {
    /// For a renderer: whether the side wall of `path` at track-space point (`f`, `u`) should be
    /// left out because another path's floor runs under it there (where a branch leaves or
    /// rejoins, so the way in is open). Port of `overOther` in play-store's RaceWorld.luau.
    pub fn wall_open(&self, path: PathId, f: &Frame, u: f64) -> bool {
        let (x, y, z) = (f.x + f.rx * u, f.y + f.ry * u, f.z + f.rz * u);
        // Only points near a branch's ends are searched (branches only: main's ends are no mouth).
        let mut near = false;
        for q in &self.paths {
            if q.id == PathId::Main {
                continue;
            }
            for e in [&q.frames[0], &q.frames[q.frames.len() - 1]] {
                let (dx, dy, dz) = (e.x - x, e.y - y, e.z - z);
                if dx * dx + dy * dy + dz * dz < 250.0 * 250.0 {
                    near = true;
                }
            }
        }
        if !near {
            return false;
        }
        for q in &self.paths {
            if q.id != path {
                let (s, qu, qh, along) = q.nearest(x, y, z, 0.0, q.length);
                if along < STEP && qh.abs() < 8.0 && qu.abs() < q.frame(s).w / 2.0 + 1.0 {
                    return true;
                }
            }
        }
        false
    }
}
