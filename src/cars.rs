//! Traffic: procedurally modelled vehicles and a light simulation that drives
//! them along the road graph of each detail tile.
use crate::buildings::hash;
use crate::render::MeshVertex;
use crate::roads::{car_model, paint, near_keys, Link, RoadNet};
use glam::Vec3;

pub const N_MODELS: usize = 8;
pub const CAR_LEN: [f32; N_MODELS] = [4.7, 4.0, 4.7, 5.4, 5.2, 4.4, 11.5, 7.6];

use crate::carmesh::{self, MB};

/// A player car's meshes and the local positions of its four wheels.
pub struct PlayerModel {
    pub body: (Vec<MeshVertex>, Vec<u32>),
    pub wheel: (Vec<MeshVertex>, Vec<u32>),
    /// Front-left, front-right, rear-left, rear-right, in the body frame
    /// (x right, y up, z back, the origin at the ground under the car).
    pub wheels: [[f32; 3]; 4],
    #[allow(dead_code)]
    pub wheel_r: f32,
    pub len: f32,
    pub width: f32,
}

/// What the physics and the renderer need from a player car's model.
#[derive(Copy, Clone, Debug)]
pub struct CarGeom {
    pub wheels: [[f32; 3]; 4],
    /// Half length and half width for the collision box.
    pub half: [f64; 2],
}

impl PlayerModel {
    pub fn geom(&self) -> CarGeom {
        CarGeom { wheels: self.wheels, half: [self.width as f64 * 0.5, self.len as f64 * 0.5] }
    }
}

fn wheel_spots(s: &carmesh::Spec) -> [[f32; 3]; 4] {
    let (front, rear) = (s.axles[0], *s.axles.last().unwrap());
    let (f, r) = (s.wheel_x(front), s.wheel_x(rear));
    let wz = |af: f32| (af - 0.5) * s.len;
    let (zf, zr) = (wz(front), wz(rear));
    [[-f, s.wheel_r, zf], [f, s.wheel_r, zf], [-r, s.wheel_r, zr], [r, s.wheel_r, zr]]
}

/// The eight player cars: a body mesh without wheels, one wheel mesh (a rim
/// on both faces, as it is mounted on either side), and the four wheel
/// positions. The traffic meshes (`build_models`) are the same bodies with
/// their wheels built in.
pub fn player_models() -> Vec<PlayerModel> {
    carmesh::specs()
        .iter()
        .map(|s| {
            let b = carmesh::body(s, false);
            let w = carmesh::wheel(s, [true, true], false);
            PlayerModel { body: (b.v, b.i), wheel: (w.v, w.i), wheels: wheel_spots(s), wheel_r: s.wheel_r, len: s.len, width: 2.0 * (s.w + 0.05) }
        })
        .collect()
}

/// The right-hand head and tail lamps of a model, in the body frame (x
/// right, y up, z back); the left ones mirror them.
pub fn lamps(model: u8) -> [[f32; 3]; 2] {
    static LAMPS: std::sync::LazyLock<Vec<[[f32; 3]; 2]>> = std::sync::LazyLock::new(|| carmesh::specs().iter().map(|s| s.lamps()).collect());
    LAMPS[model.min(N_MODELS as u8 - 1) as usize]
}

/// The geometry of one player car model, for the physics and the wheels.
/// A model's roof height (m), for shots and blasts.
pub fn height(model: u8) -> f32 {
    static H: std::sync::OnceLock<[f32; N_MODELS]> = std::sync::OnceLock::new();
    H.get_or_init(|| carmesh::specs().map(|s| s.h))[model.min(N_MODELS as u8 - 1) as usize]
}

pub fn player_geom(model: u8) -> CarGeom {
    // Built once: traffic and the crowd ask for it for every car every frame.
    static GEOM: std::sync::OnceLock<[CarGeom; N_MODELS]> = std::sync::OnceLock::new();
    GEOM.get_or_init(|| carmesh::specs().map(|s| CarGeom { wheels: wheel_spots(&s), half: [(s.w + 0.05) as f64, s.len as f64 * 0.5] }))[model.min(N_MODELS as u8 - 1) as usize]
}

pub fn build_models() -> Vec<(Vec<MeshVertex>, Vec<u32>)> {
    carmesh::specs().iter().map(|s| carmesh::traffic(s, false)).map(|m| (m.v, m.i)).collect()
}

/// The traffic models with fewer stations, plain wheels and no small parts,
/// for cars beyond `FAR_LOD` metres.
pub fn build_far_models() -> Vec<(Vec<MeshVertex>, Vec<u32>)> {
    carmesh::specs().iter().map(|s| carmesh::traffic(s, true)).map(|m| (m.v, m.i)).collect()
}

/// A lumpy boulder for terrain debris.
pub fn rock(seed: u32) -> (Vec<MeshVertex>, Vec<u32>) {
    let (vs, fs) = crate::trees::ico(1);
    let pts: Vec<Vec3> = vs
        .iter()
        .enumerate()
        .map(|(k, d)| {
            let q = (*d * 2.2).round() / 2.2;
            (*d * 0.55 + q * 0.45) * (0.75 + 0.5 * hash(k as u32, seed)) * Vec3::new(1.0, 0.7 + 0.2 * hash(seed, 9), 0.85)
        })
        .collect();
    let mut m = MB::default();
    for f in &fs {
        let sh = 0.7 + 0.5 * hash(f[0] + f[1] * 31, seed);
        m.poly(&[pts[f[0] as usize], pts[f[1] as usize], pts[f[2] as usize]], [sh, sh, sh, 0.0]);
    }
    m.smooth(0.75);
    (m.v, m.i)
}

pub fn cube() -> (Vec<MeshVertex>, Vec<u32>) {
    let mut m = MB::default();
    m.cuboid(Vec3::splat(-1.0), Vec3::splat(1.0), [1.0, 1.0, 1.0, 0.0]);
    (m.v, m.i)
}

pub const M_CUBE: u32 = N_MODELS as u32;
pub const M_ROCK: u32 = N_MODELS as u32 + 1;
/// broken concrete (destruct::slab_meshes), after the cube and three rocks
pub const M_SLAB: u32 = N_MODELS as u32 + 4;
/// reinforcing bar sticking out of broken concrete (destruct::rebar_meshes)
pub const M_REBAR: u32 = M_SLAB + crate::destruct::N_SLAB;
pub const N_REBAR: u32 = 2;

/// The player car meshes follow the avatar and the pedestrians' far models in
/// the instanced-solid library: each model's body then its wheel, in model order.
pub const PLAYER_BASE: u32 = crate::pedestrians::MESH_BASE + crate::pedestrians::FAR_MESHES as u32;
/// The far traffic models follow the player cars.
pub const FAR_BASE: u32 = PLAYER_BASE + 2 * N_MODELS as u32;
/// Beyond this a traffic or parked car is drawn with its far model.
pub const FAR_LOD: f64 = 90.0;
/// The mesh id of a traffic model, near or far.
pub fn traffic_mesh(model: u8, d2: f64) -> u32 {
    let m = model.min(N_MODELS as u8 - 1) as u32;
    if d2 > FAR_LOD * FAR_LOD { FAR_BASE + m } else { m }
}
/// The mesh id of a player car body.
pub fn player_body_mesh(model: u8) -> u32 {
    PLAYER_BASE + model.min(N_MODELS as u8 - 1) as u32 * 2
}
/// The mesh id of a player car wheel.
pub fn player_wheel_mesh(model: u8) -> u32 {
    player_body_mesh(model) + 1
}

// ------------------------------------------------------------------ traffic

#[derive(Clone)]
pub struct Car {
    pub path: u32,
    pub s: f32,
    pub fwd: bool,
    pub lane: u8,
    pub v: f32,
    pub vmul: f32,
    pub model: u8,
    pub col: [f32; 3],
    /// 0..1; only cars ranked under the current traffic level are out
    pub rank: f32,
    /// The heading it is drawn with: along its lane, or along the curve of
    /// a turn (zero until the first step).
    pub dir: Vec3,
    /// Offset from its lane (tile frame, m): the curve of a turn and the
    /// leftovers of a collision shove.
    pub shift: Vec3,
    /// Velocity given to the car by a collision (tile frame, m/s); it moves
    /// `shift` and is scrubbed off by the tyres.
    pub bump: Vec3,
    gap: f32,
    /// Seconds left braking to a stop for a player nearby (see `step`).
    pub yield_t: f32,
    /// Damage taken from the player's car, 0..1; it slows the car for good.
    pub hurt: f32,
    /// Hit points lost to the player's weapons (see `arms::CAR_HEALTH`).
    pub wear: f32,
    /// Under the 3D tiles: how far the mesh's street is above our road here,
    /// and the frame it was found on (World::photo_car_lights).
    pub street: std::cell::Cell<(f32, u32)>,
    /// On the road for real: drawn, solid, and seen by the other cars. A car
    /// that is not out is a placeholder that drives its route unseen. The
    /// world turns a car out or in only where the player cannot see it
    /// happen (`World::update_traffic`), so cars never pop into view.
    pub out: bool,
    /// The road it takes next, chosen before the junction so it can slow.
    plan: Option<Plan>,
    /// The curve it is driving from its old lane onto the new one.
    turn: Option<Turn>,
    /// The part of `shift` that is the turn's curve; the rest is a shove.
    turn_off: Vec3,
    /// Seconds spent stopped for something across its way.
    wait: f32,
    /// Seconds left edging past what it waited for (breaks a standoff).
    nudge: f32,
    /// Seconds before it may sound its horn again.
    honk: f32,
    /// Seconds spent waiting at a junction's line: the longer, the sooner
    /// it goes (first come, first served).
    queue: f32,
    /// The driver got out and ran (shot at): the car stands where it
    /// stopped, with nobody to drive it on.
    pub abandoned: bool,
}

/// The next road, chosen ahead: switch to `path` at distance `s` (moving
/// forward or not) when the car reaches `at` on its current path, at no
/// more than `slow` m/s.
#[derive(Copy, Clone, Debug)]
struct Plan {
    at: f32,
    path: u32,
    s: f32,
    fwd: bool,
    slow: f32,
    /// How far along the new road the curve ends (m).
    post: f32,
    /// The node it turns at, where on the current path that node is, whether
    /// it is a real junction (more than two roads meet), and whether the car
    /// goes more or less straight on through it.
    node: u64,
    node_s: f32,
    busy: bool,
    straight: bool,
}

/// The curve a car drives from where it was (`from`, heading `dir`) when it
/// changed road onto its new lane at `to` (heading `to_dir`), `post` metres
/// on from `s0`: a cubic Hermite segment with tangents `k` long, shaped
/// like a circular arc, so position and heading are both continuous. The
/// car moves along it by distance (`gone` of `arc`), so it keeps its speed.
#[derive(Copy, Clone, Debug)]
struct Turn {
    from: Vec3,
    dir: Vec3,
    to: Vec3,
    to_dir: Vec3,
    s0: f32,
    post: f32,
    k: f32,
    arc: f32,
    gone: f32,
    /// The length of the curve up to each sixteenth of the parameter, so the
    /// car moves along it at an even speed.
    lens: [f32; 17],
    /// The junction the curve goes through (0: none): while on it the car is
    /// in that junction and has right of way there.
    node: u64,
}

impl Turn {
    fn new(net: &RoadNet, c: &Car, from: Vec3, dir: Vec3, s0: f32, post: f32, up: Vec3) -> Turn {
        let sign = if c.fwd { 1.0 } else { -1.0 };
        let (to, to_dir) = lane_at(net, c.path, s0 + sign * post, c.fwd, c.lane, up);
        let a = dir.dot(to_dir).clamp(-1.0, 1.0).acos();
        // A circular arc's tangent length against its chord: 1 straight on,
        // 1.17 for a right angle.
        let ratio = if a < 0.05 { 1.0 } else { 4.0 * (a * 0.25).tan() / (2.0 * (a * 0.5).sin()) };
        let k = (to - from).length().max(0.1) * ratio;
        let mut t = Turn { from, dir, to, to_dir, s0, post, k, arc: 1.0, gone: 0.0, lens: [0.0; 17], node: 0 };
        let mut last = from;
        for i in 1..=16 {
            let (p, _) = t.at(i as f32 / 16.0);
            t.lens[i] = t.lens[i - 1] + (p - last).length();
            last = p;
        }
        t.arc = t.lens[16].max(0.1);
        t
    }

    /// Where the car is on the curve: the parameter `gone` metres along it.
    fn param(&self) -> f32 {
        let d = self.gone.clamp(0.0, self.arc);
        let i = self.lens.partition_point(|l| *l <= d).clamp(1, 16);
        let (a, b) = (self.lens[i - 1], self.lens[i]);
        ((i - 1) as f32 + if b > a { (d - a) / (b - a) } else { 0.0 }) / 16.0
    }

    /// The point and heading a share `u` of the way along.
    fn at(&self, u: f32) -> (Vec3, Vec3) {
        let u = u.clamp(0.0, 1.0);
        let (u2, u3) = (u * u, u * u * u);
        let (h00, h10, h01, h11) = (2.0 * u3 - 3.0 * u2 + 1.0, u3 - 2.0 * u2 + u, -2.0 * u3 + 3.0 * u2, u3 - u2);
        let pos = self.from * h00 + self.dir * (self.k * h10) + self.to * h01 + self.to_dir * (self.k * h11);
        let (g00, g10, g01, g11) = (6.0 * u2 - 6.0 * u, 3.0 * u2 - 4.0 * u + 1.0, -6.0 * u2 + 6.0 * u, 3.0 * u2 - 2.0 * u);
        let vel = self.from * g00 + self.dir * (self.k * g10) + self.to * g01 + self.to_dir * (self.k * g11);
        (pos, if vel.length_squared() > 1e-8 { vel.normalize() } else { self.to_dir })
    }

    fn share(&self) -> f32 {
        (self.gone / self.arc).clamp(0.0, 1.0)
    }
}

/// How long a car holds still after the player comes right up to it (s).
const YIELD_HOLD: f32 = 2.0;
/// Within this distance of the player a yielding car stops outright (m): close
/// enough to be walked up to, but clear of the body.
const YIELD_STOP: f32 = 2.5;
/// Within this distance it holds at a standstill, rather than creeping up on
/// the player a little at a time (m).
const YIELD_HOLD_D: f32 = 4.5;
/// How hard a yielding car brakes (m/s²).
const YIELD_BRAKE: f32 = 12.0;
/// The player is only yielded to inside this distance from the car's line
/// (m): someone on the pavement or in the next lane is driven past.
const YIELD_SIDE: f32 = 2.6;
/// The next road is chosen this far before the junction (m).
const PLAN_AHEAD: f32 = 60.0;
/// The sideways acceleration drivers take a corner at (m/s²).
const TURN_ACCEL: f32 = 2.8;
/// How hard a car slows for a corner or a junction ahead (m/s²).
const PLAN_BRAKE: f32 = 2.5;
/// How hard a car is willing to brake for something in its way (m/s²).
const AVOID_BRAKE: f32 = 4.0;
/// The gap a car stops short of whatever is in its way (m).
const STOP_GAP: f32 = 2.0;
/// Seconds stopped for a crossing car or a body in the road before the car
/// edges on, and how long it then edges on for.
const WAIT_MAX: f32 = 5.0;
const NUDGE_TIME: f32 = 2.5;
/// A car edging past a body in the road stays this slow (m/s): under the
/// speed at which pedestrians are hurt.
const NUDGE_SPEED: f32 = 1.6;
/// Two cars whose levels differ by more than this are on different decks
/// (a bridge and the road under it) and never meet (m).
const DECK_GAP: f32 = 3.0;
/// Cars and obstacles are binned in cells this size to find neighbours (m).
const CELL: f32 = 24.0;
/// Cars take part in a junction's right of way within this distance (m).
const JUNCTION_LOOK: f32 = 45.0;
/// A car giving way waits this far from the middle of the junction (m).
const JUNCTION_STOP: f32 = 9.5;

/// A car at a known distance along a path, for a synthetic tile (the
/// `--carjack` smoke run): a real car in every other respect, and out on
/// the road from the start.
pub fn placed(path: u32, s: f32, v: f32, model: u8, col: [f32; 3]) -> Car {
    Car { path, s, v, model, col, out: true, ..blank(1.0, 0.0) }
}

fn blank(vmul: f32, rank: f32) -> Car {
    Car {
        path: 0,
        s: 0.0,
        fwd: true,
        lane: 0,
        v: 0.0,
        vmul,
        model: 0,
        col: [0.5; 3],
        rank,
        dir: Vec3::ZERO,
        shift: Vec3::ZERO,
        bump: Vec3::ZERO,
        gap: 1e9,
        yield_t: 0.0,
        hurt: 0.0,
        wear: 0.0,
        street: std::cell::Cell::new((0.0, u32::MAX)),
        out: false,
        plan: None,
        turn: None,
        turn_off: Vec3::ZERO,
        wait: 0.0,
        nudge: 0.0,
        honk: 0.0,
        queue: 0.0,
        abandoned: false,
    }
}

/// Carry a collision shove: the offset moves at the bump velocity, and tyre
/// scrub slows it down and keeps it from sliding off into the next street.
pub fn shove_step(shift: &mut Vec3, bump: &mut Vec3, dt: f32) {
    if !bump.is_finite() || !shift.is_finite() || !(dt > 0.0) {
        *bump = Vec3::ZERO;
        return;
    }
    *shift += *bump * dt;
    *bump *= (-dt * 5.0).exp();
    if bump.length_squared() < 1e-4 {
        *bump = Vec3::ZERO;
    }
    if shift.length() > 10.0 {
        *shift = shift.normalize_or_zero() * 10.0;
        *bump *= 0.5;
    }
}

fn density(class: u8) -> f32 {
    match class {
        0 => 1.0 / 42.0,
        1 => 1.0 / 48.0,
        2 => 1.0 / 55.0,
        3 => 1.0 / 75.0,
        4 => 1.0 / 110.0,
        5 => 1.0 / 210.0,
        _ => 1.0 / 800.0,
    }
}

/// Town streets (secondary and below with a sidewalk) carry this share of
/// their nominal traffic; motorways, trunk and primary roads keep all of it.
const TOWN_TRAFFIC: f32 = 0.7;

/// The most cars one tile's roads are given.
const MAX_CARS: f32 = 520.0;

/// How many cars a road would carry: its class density over every lane.
fn nominal_traffic(p: &crate::roads::Path) -> f32 {
    let ways = if p.oneway { 1.0 } else { 2.0 };
    p.len * density(p.class) * p.lanes as f32 * ways
}

/// What it does carry: town streets are thinned.
fn traffic_weight(p: &crate::roads::Path) -> f32 {
    let town = p.walk && p.class >= crate::sources::RC_SECONDARY;
    nominal_traffic(p) * if town { TOWN_TRAFFIC } else { 1.0 }
}

fn livery(model: u8, h: f32) -> [f32; 3] {
    match model {
        6 => [[0.75, 0.75, 0.72], [0.5, 0.03, 0.02], [0.62, 0.42, 0.02], [0.03, 0.12, 0.35], [0.6, 0.22, 0.02]][(h * 5.0) as usize % 5],
        7 => [[0.75, 0.75, 0.72], [0.4, 0.4, 0.4], [0.05, 0.1, 0.3], [0.4, 0.04, 0.03]][(h * 4.0) as usize % 4],
        _ => paint(h),
    }
}

/// Put a car somewhere new on the tile's roads. It goes in unseen: the world
/// brings it out once that cannot be seen to happen.
fn place(net: &RoadNet, c: &mut Car, seed: u32) -> bool {
    // Pick a road with probability proportional to how much traffic it carries.
    let total: f32 = net.paths.iter().map(traffic_weight).sum();
    if total <= 0.0 {
        return false;
    }
    let mut pick = hash(seed, 1) * total;
    for (i, p) in net.paths.iter().enumerate() {
        let w = traffic_weight(p);
        if pick < w {
            c.path = i as u32;
            c.s = hash(seed, 2) * p.len;
            c.fwd = p.oneway || hash(seed, 3) < 0.5;
            c.lane = ((hash(seed, 4) * p.lanes as f32) as u8).min(p.lanes - 1);
            c.v = p.speed * c.vmul;
            c.shift = Vec3::ZERO;
            c.bump = Vec3::ZERO;
            c.dir = Vec3::ZERO;
            c.yield_t = 0.0;
            c.hurt = 0.0;
            c.wear = 0.0;
            c.out = false;
            c.plan = None;
            c.turn = None;
            c.turn_off = Vec3::ZERO;
            c.wait = 0.0;
            c.nudge = 0.0;
            return true;
        }
        pick -= w;
    }
    false
}

/// A new tile's traffic. Every car starts unseen (see [`Car::out`]).
pub fn spawn(net: &RoadNet, tile_seed: u32) -> Vec<Car> {
    let want: f32 = net.paths.iter().map(traffic_weight).sum();
    // The cap is on the nominal traffic, before the streets are thinned:
    // capping what is left would hand the streets' share of a full tile to
    // its big roads instead of taking it away.
    let nominal: f32 = net.paths.iter().map(nominal_traffic).sum();
    let n = (want * (MAX_CARS / nominal.max(1.0)).min(1.0)) as usize;
    let mut cars = Vec::with_capacity(n);
    for k in 0..n as u32 {
        let seed = tile_seed ^ k.wrapping_mul(2654435761);
        let mut c = blank(0.82 + 0.36 * hash(seed, 5), hash(seed, 6));
        if place(net, &mut c, seed) {
            c.model = car_model(hash(seed, 7), net.paths[c.path as usize].class <= 2);
            c.col = livery(c.model, hash(seed, 8));
            cars.push(c);
        }
    }
    cars
}

/// The middle of a lane at a distance along a path, and the direction of
/// travel there, relative to the tile centre.
fn lane_at(net: &RoadNet, path: u32, s: f32, fwd: bool, lane: u8, up: Vec3) -> (Vec3, Vec3) {
    let p = &net.paths[path as usize];
    let (pos, _) = p.sample(s);
    let (a, _) = p.sample(s - 2.4);
    let (b, _) = p.sample(s + 2.4);
    let mut d = (b - a).normalize_or_zero();
    if !fwd {
        d = -d;
    }
    let right = d.cross(up).normalize_or_zero();
    let lane = lane.min(p.lanes.max(1) - 1);
    let off = if p.oneway { (lane as f32 + 0.5 - p.lanes as f32 * 0.5) * p.lane_w } else { (lane as f32 + 0.5) * p.lane_w * if net.left { -1.0 } else { 1.0 } };
    // The ribbon's cross-slope: `off` is to the right of the way the car
    // drives, which is the path's own right only when it drives forward.
    let lift = p.lift_at(s, if fwd { off } else { -off });
    (pos + right * off + up * lift, d)
}

/// Where a car's lane is and which way it runs, relative to the tile centre.
/// The car itself is drawn `shift` off it (see [`drawn`]).
pub fn pose(net: &RoadNet, c: &Car, up: Vec3) -> (Vec3, Vec3) {
    lane_at(net, c.path, c.s, c.fwd, c.lane, up)
}

/// Where a car actually is and which way it faces, relative to the tile
/// centre: its lane, the curve of a turn and any shove. This is what is
/// drawn and what the physics and pedestrians collide with.
pub fn drawn(net: &RoadNet, c: &Car, up: Vec3) -> (Vec3, Vec3) {
    let (pos, dir) = pose(net, c, up);
    (pos + c.shift, if c.dir == Vec3::ZERO { dir } else { c.dir })
}

/// Going straight on, the curve still runs this far, to take up any
/// difference between the lanes (m).
const BLEND: f32 = 7.0;

/// How a turn through `cos` (of the angle between the old and new
/// directions) is driven on a road of `speed`: where the curve starts before
/// the node and ends after it (m), and the speed it is taken at (m/s), from
/// the radius of the arc and a comfortable sideways acceleration. `room_in`
/// and `room_out` are how much road there is on either side.
fn corner(cos: f32, speed: f32, room_in: f32, room_out: f32) -> (f32, f32, f32) {
    let a = cos.clamp(-1.0, 1.0).acos().min(2.6);
    let r = 5.0 + 0.2 * speed;
    let tangent = (a * 0.5).tan() * r;
    let pre = tangent.min(10.0).min(room_in.max(0.0));
    let post = tangent.max(BLEND).min(12.0).min(room_out * 0.9).max(0.5);
    let slow = if a < 0.15 { f32::INFINITY } else { (TURN_ACCEL * pre.min(post).max(1.0) / (a * 0.5).tan()).sqrt().max(3.0) };
    (pre, post, slow)
}

/// The way a road leaves a point (unit vector, tile frame).
fn way_out(net: &RoadNet, path: u32, s: f32, fwd: bool) -> Vec3 {
    let p = &net.paths[path as usize];
    let step = 4.0f32.min(p.len * 0.5).max(0.1);
    let (a, _) = p.sample(s);
    let (b, _) = p.sample(if fwd { s + step } else { s - step });
    (b - a).normalize_or_zero()
}

/// How likely a driver is to take a way that turns this sharply: mostly
/// straight on, often a corner, rarely a hairpin, and never back the way
/// they came while there is anything else.
fn turn_weight(cos: f32) -> f32 {
    if cos > 0.7 {
        1.0
    } else if cos > -0.2 {
        0.55
    } else if cos > -0.75 {
        0.08
    } else {
        0.0
    }
}

/// Pick the way onward from a node. `heading` is the way the car arrives,
/// to favour going straight on. Returns (path, distance along, forward).
fn onward(net: &RoadNet, links: &[Link], from: u32, seed: u32, heading: Option<Vec3>) -> Option<(u32, f32, bool)> {
    let mut opts: Vec<(u32, f32, bool, f32)> = Vec::new();
    for l in links {
        if l.path == from {
            continue;
        }
        let p = &net.paths[l.path as usize];
        // Footpaths and other car-free ways are never a lane to drive on.
        if p.lanes == 0 {
            continue;
        }
        let w = if p.class >= 6 { 0.2 } else { 1.0 };
        match l.end {
            0 => opts.push((l.path, 0.0, true, w)),
            1 => {
                if !p.oneway {
                    opts.push((l.path, p.len, false, w))
                }
            }
            _ => {
                opts.push((l.path, l.at, true, w));
                if !p.oneway {
                    opts.push((l.path, l.at, false, w));
                }
            }
        }
    }
    let mut weights: Vec<f32> = opts.iter().map(|o| o.3 * heading.map_or(1.0, |h| turn_weight(h.dot(way_out(net, o.0, o.1, o.2))))).collect();
    if weights.iter().sum::<f32>() <= 0.0 {
        // Only a way back: a dead end of sorts, so take it.
        weights = opts.iter().map(|o| o.3).collect();
    }
    let total: f32 = weights.iter().sum();
    let mut pick = hash(seed, 11) * total;
    for (o, w) in opts.iter().zip(&weights) {
        if pick < *w {
            return Some((o.0, o.1, o.2));
        }
        pick -= w;
    }
    None
}

/// A car's own stable seed, for choices that must not change from frame to
/// frame (which way it turns at a junction it is approaching).
fn car_seed(c: &Car, key: u64) -> u32 {
    (c.rank * 16_777_216.0) as u32 ^ key as u32 ^ (key >> 32) as u32 ^ c.model as u32 * 0x9e37
}

/// Choose the next road before the car gets to it: sometimes the side street
/// it is about to pass, otherwise the way on from the end of its road.
fn make_plan(net: &RoadNet, c: &Car, up: Vec3) -> Option<Plan> {
    let p = &net.paths[c.path as usize];
    let sign = if c.fwd { 1.0 } else { -1.0 };
    let switch = |node: f32, key: u64, (path, s, fwd): (u32, f32, bool), busy: bool| {
        let (_, here) = lane_at(net, c.path, node - sign * 1.0, c.fwd, c.lane, up);
        let cos = here.dot(way_out(net, path, s, fwd));
        let q = &net.paths[path as usize];
        let room_in = if c.fwd { node } else { p.len - node } * 0.45;
        let room_out = if fwd { q.len - s } else { s };
        let (pre, post, mut slow) = corner(cos, p.speed.min(q.speed), room_in, room_out);
        // Through a real junction drivers ease off even going straight on.
        if busy && p.class >= 2 {
            slow = slow.min(9.0);
        }
        Plan { at: node - sign * pre, path, s, fwd, slow, post, node: key, node_s: node, busy, straight: cos > 0.85 }
    };
    // The next side street ahead, taken about a third of the time.
    let next = p.junctions.iter().filter(|j| (j.0 - c.s) * sign > 0.5 && (j.0 - c.s) * sign < PLAN_AHEAD).min_by(|a, b| ((a.0 - c.s) * sign).total_cmp(&((b.0 - c.s) * sign)));
    if let Some(&(js, key)) = next {
        if hash(car_seed(c, key), 12) < 0.3 {
            if let Some(links) = net.nodes.get(&key) {
                let ends: Vec<Link> = links.iter().filter(|x| x.end != 2).copied().collect();
                let (_, here) = lane_at(net, c.path, js, c.fwd, c.lane, up);
                if let Some(n) = onward(net, &ends, c.path, car_seed(c, key), Some(here)) {
                    return Some(switch(js, key, n, true));
                }
            }
        }
    }
    let ahead = if c.fwd { p.len - c.s } else { c.s };
    if ahead > PLAN_AHEAD {
        return None;
    }
    let end = c.fwd as usize;
    let key = p.nodes[end];
    let links = net.nodes.get(&key)?;
    let at = if c.fwd { p.len } else { 0.0 };
    let (_, here) = lane_at(net, c.path, at - sign * 1.0, c.fwd, c.lane, up);
    let n = onward(net, links, c.path, car_seed(c, key), Some(here))?;
    Some(switch(at, key, n, links.len() > 2))
}

/// A car that drove off the edge of its tile: which edge, at which node.
pub struct Exit {
    pub car: Car,
    pub edge: u8,
    pub key: u64,
}

/// Put a car arriving from a neighbouring tile onto this tile's roads. `was`
/// and `heading` are where it was drawn and which way it faced (this tile's
/// frame); it curves from there onto its new lane.
pub fn enter(net: &RoadNet, mut car: Car, key: u64, up: Vec3, was: Vec3, heading: Vec3) -> Option<Car> {
    for k in near_keys(key) {
        if let Some(links) = net.nodes.get(&k) {
            let h = (heading != Vec3::ZERO).then_some(heading);
            if let Some((p, s, fwd)) = onward(net, links, u32::MAX, car_seed(&car, k), h) {
                car.path = p;
                car.s = s;
                car.fwd = fwd;
                car.lane = car.lane.min(net.paths[p as usize].lanes - 1);
                car.plan = None;
                car.shift = Vec3::ZERO;
                car.turn_off = Vec3::ZERO;
                car.turn = None;
                let (lane, dir) = pose(net, &car, up);
                if (was - lane).length() < 12.0 {
                    let q = &net.paths[p as usize];
                    let room = if fwd { q.len - s } else { s };
                    let t = Turn::new(net, &car, was, if heading == Vec3::ZERO { dir } else { heading }, s, BLEND.min(room * 0.9).max(0.1), up);
                    car.turn = Some(t);
                    car.shift = was - lane;
                    car.turn_off = car.shift;
                }
                return Some(car);
            }
        }
    }
    None
}

pub fn respawn(net: &RoadNet, car: &mut Car, seed: u32) {
    place(net, car, seed);
}

/// Whether car `i` can come out onto the road where it is: no car that is
/// already out is so close that the two would overlap or be about to meet.
pub fn room_for(net: &RoadNet, cars: &[Car], i: usize, up: Vec3) -> bool {
    let (me, _) = drawn(net, &cars[i], up);
    let mine = CAR_LEN[cars[i].model as usize] * 0.5;
    cars.iter().enumerate().all(|(j, o)| {
        if j == i || !o.out {
            return true;
        }
        let (at, _) = drawn(net, o, up);
        (at - me).length() > mine + CAR_LEN[o.model as usize] * 0.5 + 3.0
    })
}

/// Indices of `cars` by lane (path, direction, lane), then by distance along
/// it, ties in index order: what a stable sort by those gives, but sorted as
/// packed keys (the distance in `f32::total_cmp` order) instead of chasing
/// every comparison through `cars`.
fn lane_order(cars: &[Car]) -> Vec<usize> {
    let mut keys: Vec<u128> = cars
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let lane = (c.path as u128) << 9 | (c.fwd as u128) << 8 | c.lane as u128;
            let b = c.s.to_bits();
            let s = b ^ if b >> 31 == 1 { u32::MAX } else { 1 << 31 };
            lane << 64 | (s as u128) << 32 | i as u128
        })
        .collect();
    keys.sort_unstable();
    keys.iter().map(|k| *k as u32 as usize).collect()
}

/// The player as traffic sees them, relative to the tile centre.
#[derive(Copy, Clone, Debug)]
pub struct Presence {
    pub pos: Vec3,
    /// Traffic eases off for them within this distance (m).
    pub radius: f32,
}

/// What one tile's traffic step needs besides the cars.
pub struct StepIn<'a> {
    pub dt: f32,
    pub up: Vec3,
    pub tick: u32,
    pub player: Option<Presence>,
    /// Cars beyond this distance of `focus` drive on without looking out for
    /// one another (nobody is there to see them meet).
    pub focus: Option<(Vec3, f32)>,
    /// People in the road (crossing, knocked down or lying there), relative
    /// to the tile centre: traffic stops short of them.
    pub people: &'a [Vec3],
}

/// What one tile's traffic step did.
#[derive(Default)]
pub struct StepOut {
    /// Cars that left the tile.
    pub exits: Vec<Exit>,
    /// Two cars that met: where (tile frame) and at what closing speed (m/s).
    pub crashes: Vec<(Vec3, f32)>,
    /// A car that sounded its horn at the player (tile frame).
    pub horns: Vec<Vec3>,
}

/// A car as the others see it this step.
#[derive(Copy, Clone)]
struct Body {
    pos: Vec3,
    dir: Vec3,
    right: Vec3,
    /// half width, half length
    half: [f32; 2],
    vel: Vec3,
    class: u8,
    rank: f32,
}

fn body(net: &RoadNet, c: &Car, up: Vec3) -> Body {
    let (pos, dir) = drawn(net, c, up);
    let g = player_geom(c.model);
    Body { pos, dir, right: dir.cross(up).normalize_or_zero(), half: [g.half[0] as f32, g.half[1] as f32], vel: dir * c.v + c.bump, class: net.paths[c.path as usize].class, rank: c.rank }
}

impl Body {
    /// The half extent of this box along a unit direction.
    fn reach(&self, a: Vec3) -> f32 {
        self.half[0] * self.right.dot(a).abs() + self.half[1] * self.dir.dot(a).abs()
    }

    /// How far ahead the driver looks (m): a little more than the stopping
    /// distance at this speed.
    fn look(&self) -> f32 {
        let v = self.vel.dot(self.dir).max(0.0);
        (4.0 + v * 1.2 + v * v / (2.0 * AVOID_BRAKE)).min(45.0)
    }

    /// The free distance in front of this car to `o`, if `o` is in its way.
    fn gap_to(&self, o: &Body, up: Vec3) -> Option<f32> {
        let rel = o.pos - self.pos;
        if rel.dot(up).abs() > DECK_GAP {
            return None;
        }
        let along = rel.dot(self.dir);
        if along <= 0.0 {
            return None;
        }
        let side = rel.dot(self.right).abs();
        if side > self.half[0] + 0.35 + o.reach(self.right) {
            return None;
        }
        let gap = along - o.reach(self.dir) - self.half[1];
        (gap < self.look()).then_some(gap)
    }

    /// How deep two boxes overlap, and the way to push `o` out (from self
    /// toward it), by the separating axis test in the road plane.
    fn overlap(&self, o: &Body, up: Vec3) -> Option<(f32, Vec3)> {
        let mut rel = o.pos - self.pos;
        if rel.dot(up).abs() > DECK_GAP {
            return None;
        }
        rel -= up * rel.dot(up);
        let mut best: Option<(f32, Vec3)> = None;
        for a in [self.dir, self.right, o.dir, o.right] {
            let depth = self.reach(a) + o.reach(a) - rel.dot(a).abs();
            if depth <= 0.0 {
                return None;
            }
            if best.is_none_or(|(d, _)| depth < d) {
                best = Some((depth, if rel.dot(a) >= 0.0 { a } else { -a }));
            }
        }
        best
    }
}

/// Neighbour lookup: a set of points binned into square cells over their
/// bounding box, stored flat (each cell's indices one after another).
struct Grid {
    e: Vec3,
    n: Vec3,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    start: Vec<u32>,
    items: Vec<u32>,
}

impl Grid {
    fn build(up: Vec3, pts: &[(u32, Vec3)]) -> Grid {
        let e = up.any_orthonormal_vector();
        let n = up.cross(e);
        let raw = |p: Vec3| ((p.dot(e) / CELL).floor() as i32, (p.dot(n) / CELL).floor() as i32);
        let keys: Vec<(i32, i32)> = pts.iter().map(|(_, p)| raw(*p)).collect();
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &(x, y) in &keys {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        if keys.is_empty() {
            return Grid { e, n, x0: 0, y0: 0, w: 0, h: 0, start: vec![0], items: Vec::new() };
        }
        let (w, h) = ((x1 - x0 + 1).min(512), (y1 - y0 + 1).min(512));
        let cell = |(x, y): (i32, i32)| ((y - y0).clamp(0, h - 1) * w + (x - x0).clamp(0, w - 1)) as usize;
        let mut start = vec![0u32; (w * h) as usize + 1];
        for &k in &keys {
            start[cell(k) + 1] += 1;
        }
        for c in 1..start.len() {
            start[c] += start[c - 1];
        }
        let mut fill = start.clone();
        let mut items = vec![0u32; keys.len()];
        for (k, (i, _)) in keys.iter().zip(pts) {
            let c = cell(*k);
            items[fill[c] as usize] = *i;
            fill[c] += 1;
        }
        Grid { e, n, x0, y0, w, h, start, items }
    }

    fn near(&self, p: Vec3, r: f32, mut f: impl FnMut(u32)) {
        if self.items.is_empty() {
            return;
        }
        let (u, v) = (p.dot(self.e), p.dot(self.n));
        let lo = |c: f32| ((c - r) / CELL).floor() as i32;
        let hi = |c: f32| ((c + r) / CELL).floor() as i32;
        let (xa, xb) = ((lo(u) - self.x0).max(0), (hi(u) - self.x0).min(self.w - 1));
        let (ya, yb) = ((lo(v) - self.y0).max(0), (hi(v) - self.y0).min(self.h - 1));
        for y in ya..=yb {
            let row = (y * self.w) as usize;
            if xa > xb {
                return;
            }
            let (a, b) = (self.start[row + xa as usize] as usize, self.start[row + xb as usize + 1] as usize);
            self.items[a..b].iter().for_each(|&i| f(i));
        }
    }
}

/// A car coming up to a junction (or in one), for right of way.
#[derive(Copy, Clone)]
struct Approach {
    node: u64,
    /// Distance to the node (m); negative once in the junction on a turn.
    dist: f32,
    /// Seconds until it gets there.
    eta: f32,
    /// The way it comes in.
    dir: Vec3,
    straight: bool,
    class: u8,
    rank: f32,
}

impl Approach {
    /// Past the stop line, or already turning through: it goes first.
    fn inside(&self) -> bool {
        self.dist < JUNCTION_STOP - 1.0
    }

    /// Whether this car goes through before `o`: whoever is in the junction,
    /// then the bigger road, then whoever gets there first.
    fn before(&self, o: &Approach) -> bool {
        (!self.inside(), self.class, self.eta, self.rank) < (!o.inside(), o.class, o.eta, o.rank)
    }

    /// Whether the two ways through cross: not for two cars on the same
    /// approach (one follows the other), nor for two oncoming cars both going
    /// straight on.
    fn conflicts(&self, o: &Approach) -> bool {
        let d = self.dir.dot(o.dir);
        !(d > 0.7 || (d < -0.7 && self.straight && o.straight))
    }
}

/// The junction a car is coming up to, if any is within `JUNCTION_LOOK`: the
/// one it is turning through, the one it plans to turn at, or a side street
/// it is about to drive past.
fn approach(net: &RoadNet, c: &Car, body: &Body) -> Option<Approach> {
    // The time to the stop line: a car already waiting there is next.
    let base = |node: u64, dist: f32, straight: bool| Approach { node, dist, eta: (dist - JUNCTION_STOP).max(0.0) / c.v.max(1.0) - c.queue, dir: body.dir, straight, class: body.class, rank: c.rank };
    if let Some(t) = c.turn.filter(|t| t.node != 0 && t.gone < t.arc) {
        return Some(base(t.node, -1.0, false));
    }
    let p = &net.paths[c.path as usize];
    let sign = if c.fwd { 1.0 } else { -1.0 };
    let mut best: Option<Approach> = None;
    if let Some(pl) = c.plan.filter(|pl| pl.busy) {
        let d = (pl.node_s - c.s) * sign;
        if d > -JUNCTION_STOP && d < JUNCTION_LOOK {
            best = Some(base(pl.node, d, pl.straight));
        }
    }
    for &(js, key) in &p.junctions {
        let d = (js - c.s) * sign;
        if d > 0.0 && d < JUNCTION_LOOK && best.is_none_or(|b| d < b.dist) && c.plan.is_none_or(|pl| pl.node != key) {
            best = Some(base(key, d, true));
        }
    }
    best
}

/// Advance every car of one tile.
///
/// Each car follows the one ahead in its lane, slows for the corner or
/// junction it has chosen to take, and looks along its way for anything
/// else: a car crossing or turning in front, a person in the road, the
/// player. Of two cars that each have the other in their way (a crossing),
/// the one on the lesser road gives way; a standoff that lasts is broken by
/// letting one edge on. Two cars that still meet are pushed apart, swap
/// momentum, take damage and stop, like the player's own car in a crash.
///
/// The player is yielded to within `Presence::radius` when they are on the
/// car's line ahead: the car eases off, and one the player has come right up
/// to stops and holds for a moment, so it can be taken at a standstill.
pub fn step(net: &RoadNet, cars: &mut Vec<Car>, inp: &StepIn) -> StepOut {
    let StepIn { dt, up, tick, player, focus, people } = *inp;
    let mut out = StepOut::default();
    // Following distance: sort the cars of each lane and look at the one in front.
    let order = lane_order(cars);
    for c in cars.iter_mut() {
        c.gap = 1e9;
    }
    let mut prev: Option<usize> = None;
    for &b in &order {
        if !cars[b].out {
            continue;
        }
        if let Some(a) = prev {
            if (cars[a].path, cars[a].fwd, cars[a].lane) == (cars[b].path, cars[b].fwd, cars[b].lane) {
                let g = cars[b].s - cars[a].s - (CAR_LEN[cars[a].model as usize] + CAR_LEN[cars[b].model as usize]) * 0.5;
                if cars[a].fwd { cars[a].gap = g } else { cars[b].gap = g }
            }
        }
        prev = Some(b);
    }

    // Everyone's box as it stands, for the look-out and the crashes.
    let active = |c: &Car, pos: Vec3| c.out && focus.is_none_or(|(f, r)| (pos - f).length_squared() < r * r);
    let bodies: Vec<Option<Body>> = cars.iter().map(|c| Some(body(net, c, up)).filter(|b| active(c, b.pos))).collect();
    let pts: Vec<(u32, Vec3)> = bodies.iter().enumerate().filter_map(|(i, b)| b.map(|b| (i as u32, b.pos))).collect();
    let grid = Grid::build(up, &pts);
    let pts: Vec<(u32, Vec3)> = people.iter().enumerate().filter(|(_, p)| p.is_finite()).map(|(i, p)| (i as u32, *p)).collect();
    let ped_grid = Grid::build(up, &pts);
    // Who is coming up to which junction, for right of way.
    let approaches: Vec<Option<Approach>> = cars.iter().zip(&bodies).map(|(c, b)| b.as_ref().and_then(|b| approach(net, c, b))).collect();
    let mut at_node: rustc_hash::FxHashMap<u64, Vec<u32>> = Default::default();
    for (i, a) in approaches.iter().enumerate() {
        if let Some(a) = a {
            at_node.entry(a.node).or_default().push(i as u32);
        }
    }
    // Crashes first: overlapping boxes are pushed apart and swap momentum.
    for i in 0..bodies.len() {
        let Some(a) = bodies[i] else { continue };
        let mut hits: Vec<(usize, f32, Vec3)> = Vec::new();
        grid.near(a.pos, a.half[1] + 8.0, |j| {
            let j = j as usize;
            if j > i {
                if let Some(o) = &bodies[j] {
                    if let Some((depth, n)) = a.overlap(o, up) {
                        hits.push((j, depth, n));
                    }
                }
            }
        });
        for (j, depth, n) in hits {
            let o = bodies[j].unwrap();
            let closing = (a.vel - o.vel).dot(n);
            let push = n * (depth * 0.5).min(0.6);
            cars[i].shift -= push;
            cars[j].shift += push;
            if closing > 0.0 {
                // Equal masses, a dull bounce: each takes half the closing
                // speed plus a little back, sideways in `bump` and off its
                // speed along the lane.
                let k = closing * 0.6;
                cars[i].bump -= n * k;
                cars[j].bump += n * k;
                cars[i].v = (cars[i].v - k * a.dir.dot(n).max(0.0) * 1.6).max(0.0);
                cars[j].v = (cars[j].v - k * (-o.dir.dot(n)).max(0.0) * 1.6).max(0.0);
                if closing > 2.5 {
                    for (c, by) in [(i, closing), (j, closing)] {
                        cars[c].hurt = (cars[c].hurt + by * 0.015).min(1.0);
                        cars[c].yield_t = cars[c].yield_t.max(2.5);
                    }
                    out.crashes.push(((a.pos + o.pos) * 0.5, closing));
                }
            }
        }
    }

    let mut i = 0;
    while i < cars.len() {
        let seed = tick.wrapping_mul(31).wrapping_add(i as u32 * 7919);
        let body = bodies.get(i).copied().flatten();
        let c = &mut cars[i];
        let p = &net.paths[c.path as usize];
        if c.plan.is_none() {
            c.plan = make_plan(net, c, up);
        }
        let ahead = if c.fwd { p.len - c.s } else { c.s };
        let mut target = p.speed * c.vmul;
        // Damaged cars go slower for good.
        target *= 1.0 - 0.6 * c.hurt.clamp(0.0, 1.0);
        // Slow in time for the corner or junction it is about to take; with
        // nowhere to go, for the dead end.
        if let Some(pl) = c.plan {
            let to = (pl.at - c.s) * if c.fwd { 1.0 } else { -1.0 };
            target = target.min((pl.slow * pl.slow + 2.0 * PLAN_BRAKE * to.max(0.0)).sqrt());
        } else if ahead < 22.0 && p.edge[c.fwd as usize] == 0 {
            target = target.min(4.5 + ahead * 0.45);
        }
        target = target.min((c.gap - 2.5).max(0.0) * 0.9);

        // Give way at the junction ahead to whoever goes first there.
        if let Some(me) = approaches[i].filter(|a| !a.inside()) {
            let wait = at_node.get(&me.node).is_some_and(|list| list.iter().any(|&j| j as usize != i && approaches[j as usize].is_some_and(|o| o.conflicts(&me) && o.before(&me))));
            let at_line = me.dist - JUNCTION_STOP < 3.0 && c.v < 1.0;
            c.queue = if at_line { c.queue + dt } else { 0.0 };
            if wait {
                target = target.min((2.0 * AVOID_BRAKE * (me.dist - JUNCTION_STOP).max(0.0)).sqrt());
            }
        }
        // Look out along the way: other cars and people in the road.
        c.nudge = (c.nudge - dt).max(0.0);
        c.honk = (c.honk - dt).max(0.0);
        let mut crossing = false;
        if let Some(me) = body {
            let look = me.look();
            let mut free = f32::INFINITY;
            let mut lead = 0.0f32;
            // Only the cells round the stretch of road ahead.
            grid.near(me.pos + me.dir * (look * 0.5), look * 0.5 + me.half[1] + 8.0, |j| {
                let j = j as usize;
                if j == i {
                    return;
                }
                let Some(o) = bodies[j].as_ref() else { return };
                // A car waiting at the line for this one to go through the
                // junction is not in its way: the straight look ahead of a car
                // halfway round a corner can cross the waiting car's nose.
                if let (Some(a), Some(b)) = (approaches[i], approaches[j]) {
                    if a.node == b.node && a.inside() && !b.inside() && a.before(&b) {
                        return;
                    }
                }
                let Some(g) = me.gap_to(o, up) else { return };
                let with = me.dir.dot(o.dir) > 0.6;
                if !with {
                    // Across the way or oncoming. If it has this car in its
                    // own way too, only one gives way: the lesser road, then
                    // the lower rank. Edging on after a long wait it ignores
                    // the other altogether.
                    if c.nudge > 0.0 {
                        return;
                    }
                    if o.gap_to(&me, up).is_some() && (me.class, o.rank) < (o.class, me.rank) {
                        return;
                    }
                }
                if g < free {
                    free = g;
                    lead = if with { o.vel.dot(me.dir).max(0.0) } else { 0.0 };
                    crossing = !with;
                }
            });
            let mut person = false;
            ped_grid.near(me.pos, look + me.half[1], |k| {
                let q = people[k as usize];
                let rel = q - me.pos;
                let along = rel.dot(me.dir);
                if along > -me.half[1] - 0.5 && rel.dot(me.right).abs() < me.half[0] + 0.7 && rel.dot(up).abs() < DECK_GAP {
                    let g = along - me.half[1] - 0.3;
                    if g < look && g < free {
                        free = g;
                        lead = 0.0;
                        person = true;
                    }
                }
            });
            if free.is_finite() {
                let safe = (2.0 * AVOID_BRAKE * (free - STOP_GAP).max(0.0)).sqrt() + lead;
                if person && c.nudge > 0.0 {
                    // Keep edging on until the body is clear of the car.
                    c.nudge = c.nudge.max(0.3);
                    target = target.min(safe.max(NUDGE_SPEED));
                } else {
                    target = target.min(safe);
                }
                crossing |= person;
            }
        }
        // Yield to the player: brake smoothly inside the radius, stop outright
        // when they are right next to the car, and hold a moment after they go.
        // Only someone on the car's line ahead counts: a car is not stopped by
        // a player behind it, on the pavement or in the next lane.
        c.yield_t = (c.yield_t - dt).max(0.0);
        let mut for_player = false;
        if let Some(pl) = player {
            let (pos, dir) = drawn(net, c, up);
            let rel = pl.pos - pos;
            let d = rel.length();
            let half = CAR_LEN[c.model as usize] * 0.5;
            let side = (rel - dir * rel.dot(dir) - up * rel.dot(up)).length();
            if d < pl.radius && rel.dot(dir) > -half && side < YIELD_SIDE {
                let f = ((d - YIELD_STOP) / (pl.radius - YIELD_STOP).max(1.0)).clamp(0.0, 1.0);
                target *= f;
                for_player = true;
                if d < YIELD_HOLD_D {
                    c.yield_t = c.yield_t.max(YIELD_HOLD);
                }
            }
        }
        let held = c.yield_t > 0.0 || c.abandoned;
        if held {
            target = 0.0;
        }
        // A car kept waiting: for a crossing car or a body, it edges on in
        // the end; for the player standing in its way, it sounds the horn.
        if c.v < 0.4 && (crossing || for_player) && !held {
            c.wait += dt;
        } else if c.v < 0.4 && for_player && !c.abandoned {
            c.wait += dt;
        } else {
            c.wait = (c.wait - dt * 2.0).max(0.0);
        }
        if c.wait > WAIT_MAX {
            c.wait = 0.0;
            if for_player {
                if c.honk <= 0.0 {
                    c.honk = 6.0 + hash(seed, 21) * 6.0;
                    out.horns.push(drawn(net, c, up).0);
                }
            } else {
                c.nudge = NUDGE_TIME;
            }
        }
        let decel = if held { YIELD_BRAKE } else { 7.0 };
        c.v += (target - c.v).clamp(-decel * dt, 2.6 * dt);
        c.v = c.v.max(0.0);
        let sign = if c.fwd { 1.0 } else { -1.0 };
        if let Some(t) = c.turn.as_mut() {
            // Along a turn's curve by distance; the lane position follows.
            t.gone += c.v * dt;
            c.s = t.s0 + sign * (t.post * t.share() + (t.gone - t.arc).max(0.0));
        } else {
            c.s += c.v * dt * sign;
        }

        // The shove (whatever is not the turn's curve) settles back onto the
        // lane; the world may have added to it since the last step.
        let mut knock = c.shift - c.turn_off;
        knock *= (-dt * 2.2).exp();
        shove_step(&mut knock, &mut c.bump, dt);

        // Where the car is on its road, curve included, before any change.
        let (lane, lane_dir) = pose(net, c, up);
        let (mut at, mut head) = (lane, lane_dir);
        if let Some(t) = c.turn {
            (at, head) = t.at(t.param());
            if t.gone >= t.arc {
                c.turn = None;
                (at, head) = (lane, lane_dir);
            }
        }

        let mut next: Option<(u32, f32, bool, f32, u64)> = None;
        let mut gone = false;
        let passed = c.plan.is_some_and(|pl| if c.fwd { c.s >= pl.at } else { c.s <= pl.at });
        if passed {
            let pl = c.plan.take().unwrap();
            next = Some((pl.path, pl.s, pl.fwd, pl.post, if pl.busy { pl.node } else { 0 }));
        } else if c.s >= p.len || c.s <= 0.0 {
            let end = (c.s >= p.len) as usize;
            let key = p.nodes[end];
            next = net.nodes.get(&key).and_then(|l| onward(net, l, c.path, seed, Some(lane_dir))).map(|(np, ns, nf)| (np, ns, nf, BLEND, 0));
            if next.is_none() {
                if p.edge[end] != 0 {
                    gone = true;
                    c.shift = knock + (at - lane);
                    c.dir = head;
                    out.exits.push(Exit { car: c.clone(), edge: p.edge[end], key });
                } else if !p.oneway {
                    // Dead end: turn round.
                    c.fwd = !c.fwd;
                    c.s = c.s.clamp(0.0, p.len);
                    c.v = 0.0;
                    c.plan = None;
                    c.turn = None;
                    (at, head) = pose(net, c, up);
                } else {
                    // A one-way road that leads nowhere: the car goes off
                    // the road unseen and comes back elsewhere.
                    place(net, c, seed);
                    (at, head) = pose(net, c, up);
                    knock = Vec3::ZERO;
                }
            }
        }
        if let Some((np, ns, nf, post, node)) = next {
            // Curve from where it is now onto the new lane.
            c.path = np;
            c.fwd = nf;
            c.lane = c.lane.min(net.paths[np as usize].lanes - 1);
            let q = &net.paths[np as usize];
            let room = if nf { q.len - ns } else { ns };
            // `at` is where the car got to this step: the curve starts there.
            let mut t = Turn::new(net, c, at, head, ns, post.min(room * 0.9).max(0.1), up);
            t.node = node;
            c.s = ns.clamp(0.0, q.len);
            c.turn = Some(t);
            c.plan = None;
        }
        if gone {
            cars.swap_remove(i);
            continue;
        }
        let (lane, _) = pose(net, c, up);
        c.turn_off = if c.turn.is_some() { at - lane } else { Vec3::ZERO };
        c.shift = knock + c.turn_off;
        c.dir = head;
        i += 1;
    }
    out
}

/// How busy the roads are through the day (0..1) by local hour.
pub fn activity(hour: f32) -> f32 {
    let bump = |c: f32, w: f32| (-((hour - c) / w).powi(2)).exp();
    (0.1 + 0.9 * (bump(8.3, 2.2) + bump(17.5, 2.8) + 0.7 * bump(13.0, 3.0))).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_models_have_bodies_wheels_and_four_wheels_each() {
        let pm = player_models();
        assert_eq!(pm.len(), N_MODELS);
        for (i, m) in pm.iter().enumerate() {
            assert!(!m.body.0.is_empty() && !m.body.1.is_empty(), "model {i} body");
            assert!(!m.wheel.0.is_empty() && !m.wheel.1.is_empty(), "model {i} wheel");
            assert!(m.body.1.iter().all(|k| (*k as usize) < m.body.0.len()));
            assert!(m.wheel.1.iter().all(|k| (*k as usize) < m.wheel.0.len()));
            assert!(m.body.0.iter().chain(m.wheel.0.iter()).all(|v| v.pos.iter().all(|f| f.is_finite()) && v.nrm.iter().all(|f| f.is_finite())));
            assert!((m.len - CAR_LEN[i]).abs() < 1e-5, "model {i} length");
            assert!(m.width > 0.0 && m.wheel_r > 0.0);
            for (k, w) in m.wheels.iter().enumerate() {
                assert!(w.iter().all(|f| f.is_finite()), "model {i} wheel {k}");
                assert!(w[1] > 0.0, "model {i} wheel {k} sits on the ground");
            }
            // The two sides are mirrored; front and rear differ.
            assert!((m.wheels[0][0] + m.wheels[1][0]).abs() < 1e-5);
            assert!((m.wheels[2][0] + m.wheels[3][0]).abs() < 1e-5);
            assert!(m.wheels[0][2] != m.wheels[2][2], "model {i} axles apart");
        }
        assert_eq!(player_body_mesh(0), PLAYER_BASE);
        assert_eq!(player_wheel_mesh(0), PLAYER_BASE + 1);
        assert_eq!(player_body_mesh(7), PLAYER_BASE + 14);
        assert_eq!(player_wheel_mesh(7), PLAYER_BASE + 15);
    }

    #[test]
    fn player_wheel_meshes_are_centred_on_the_axle() {
        // A wheel is spun about its instance origin. Its mesh must therefore be
        // centred there, not a wheel radius above it, or it orbits its axle.
        for (i, m) in player_models().iter().enumerate() {
            let n = m.wheel.0.len() as f32;
            let cy = m.wheel.0.iter().map(|v| v.pos[1]).sum::<f32>() / n;
            let cz = m.wheel.0.iter().map(|v| v.pos[2]).sum::<f32>() / n;
            assert!(cy.abs() < 0.01, "model {i} wheel is {cy:.3} m above its axle");
            assert!(cz.abs() < 0.01, "model {i} wheel is {cz:.3} m along its axle");
            let ground = m.wheels.iter().map(|w| w[1]).fold(f32::INFINITY, f32::min);
            let low = m.wheel.0.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
            assert!((ground + low).abs() < 0.05, "model {i} wheel sits on the ground");
        }
    }

    #[test]
    fn the_traffic_models_are_still_the_eight_single_meshes() {
        let models = build_models();
        assert_eq!(models.len(), N_MODELS);
        assert!(models.iter().all(|(v, i)| !v.is_empty() && !i.is_empty()));
        for (i, (v, _)) in models.iter().enumerate() {
            let hi = v.iter().map(|p| p.pos[2]).fold(f32::MIN, f32::max);
            let lo = v.iter().map(|p| p.pos[2]).fold(f32::MAX, f32::min);
            assert!((hi - lo - CAR_LEN[i]).abs() < 0.3, "model {i} is {:.1} m long", hi - lo);
        }
    }

    #[test]
    fn far_models_are_lighter_and_the_same_size() {
        let (near, far) = (build_models(), build_far_models());
        assert_eq!(far.len(), N_MODELS);
        for (i, ((nv, ni), (fv, fi))) in near.iter().zip(far.iter()).enumerate() {
            assert!(fi.iter().all(|k| (*k as usize) < fv.len()), "model {i}");
            assert!(fv.iter().all(|v| v.pos.iter().chain(v.nrm.iter()).all(|f| f.is_finite())), "model {i}");
            assert!(fi.len() * 3 < ni.len(), "model {i}: far {} vs near {} triangles", fi.len() / 3, ni.len() / 3);
            let span = |v: &[MeshVertex], a: usize| v.iter().map(|p| p.pos[a]).fold(f32::MIN, f32::max) - v.iter().map(|p| p.pos[a]).fold(f32::MAX, f32::min);
            for a in 0..3 {
                assert!((span(nv, a) - span(fv, a)).abs() < 0.12, "model {i} axis {a}");
            }
        }
        assert_eq!(traffic_mesh(3, 10.0), 3);
        assert_eq!(traffic_mesh(3, (FAR_LOD * 2.0).powi(2)), FAR_BASE + 3);
    }

    #[test]
    fn wheels_sit_inside_their_arches() {
        for (i, s) in crate::carmesh::specs().iter().enumerate() {
            for &af in s.axles {
                // The tyre's outer face stays inside the body side, and the
                // top of the tyre below the top of the arch.
                let outer = s.wheel_x(af) + s.tyre_w * 0.5;
                assert!(outer < s.half_width(af), "model {i}: tyre sticks out");
                assert!(outer > s.half_width(af) - 0.05, "model {i}: tyre tucked too deep");
            }
            assert!(s.windows.windows(2).all(|w| w[0].1 < w[1].0), "model {i}: windows overlap");
        }
    }

    /// A one-way, one-lane road from `a` to `b` between two nodes.
    fn road(a: Vec3, b: Vec3, nodes: [u64; 2], class: u8) -> crate::roads::Path {
        let len = (b - a).length();
        crate::roads::Path {
            pts: vec![a, b],
            cum: vec![0.0, len],
            len,
            class,
            oneway: true,
            lanes: 1,
            lane_w: 3.5,
            park_off: 0.0,
            speed: 13.0,
            hidden: false,
            drive_half: 3.5,
            walk: false,
            bridge: false,
            local: vec![[a.x, a.z], [b.x, b.z]],
            alt: vec![0.0, 0.0],
            nodes,
            edge: [0, 0],
            junctions: Vec::new(),
            keep_clear: Vec::new(),
            lift: Vec::new(),
        }
    }

    #[test]
    fn town_streets_thin_out_even_where_the_tile_is_full() {
        // A dense tile: a big road and a long town street that together want
        // far more than the cap, and a small tile that wants fewer.
        for (big_len, town_len) in [(9_000.0f32, 60_000.0f32), (1_000.0, 6_000.0)] {
            let z = Vec3::Z;
            let big = road(Vec3::ZERO, Vec3::X * big_len, [1, 2], crate::sources::RC_PRIMARY);
            let mut town = road(z * 50.0, z * 50.0 + Vec3::X * town_len, [3, 4], crate::sources::RC_SECONDARY);
            let count = |town: &crate::roads::Path| {
                let mut b = road(Vec3::ZERO, Vec3::X * big_len, [1, 2], big.class);
                b.walk = true;
                let mut t = road(z * 50.0, z * 50.0 + Vec3::X * town_len, [3, 4], town.class);
                t.walk = town.walk;
                let net = RoadNet { paths: vec![b, t], ..Default::default() };
                // (the mean over many tiles: one tile's placing is random)
                let mut n = [0usize; 2];
                for seed in 0..40u32 {
                    for c in spawn(&net, seed.wrapping_mul(0x9E37_79B9)) {
                        n[c.path as usize] += 1;
                    }
                }
                n.map(|v| v as f32 / 40.0)
            };
            let country = count(&town);
            town.walk = true;
            let city = count(&town);
            assert!((city[0] / country[0] - 1.0).abs() < 0.08, "the big road keeps its traffic: {country:?} -> {city:?}");
            assert!((city[1] / country[1] - TOWN_TRAFFIC).abs() < 0.05, "the street carries 70%: {country:?} -> {city:?}");
        }
    }

    fn link(path: u32, at: f32, end: u8) -> Link {
        Link { path, at, end }
    }

    fn run(net: &RoadNet, cars: &mut Vec<Car>, people: &[Vec3], secs: f32, mut each: impl FnMut(&[Car])) {
        for k in 0..(secs * 60.0) as u32 {
            let inp = StepIn { dt: 1.0 / 60.0, up: Vec3::Y, tick: k, player: None, focus: None, people };
            step(net, cars, &inp);
            each(cars);
        }
    }

    /// A car slows for a right-angle corner and drives round it on a curve:
    /// its heading never snaps and it never jumps sideways, as it used to
    /// when the heading followed the new road at once and the car slid over.
    #[test]
    fn a_car_slows_for_a_corner_and_turns_smoothly() {
        const K: u64 = 5;
        let mut net = RoadNet { paths: vec![road(Vec3::new(-120.0, 0.0, 0.0), Vec3::ZERO, [1, K], 3), road(Vec3::ZERO, Vec3::new(0.0, 0.0, -150.0), [K, 2], 3)], ..Default::default() };
        net.nodes.insert(K, vec![link(0, 120.0, 1), link(1, 0.0, 0)]);
        let mut cars = vec![placed(0, 10.0, 13.0, 0, [0.5; 3])];
        let (mut last, mut corner_v, mut worst_turn, mut worst_jump) = (None::<(Vec3, Vec3)>, f32::MAX, 0.0f32, 0.0f32);
        run(&net, &mut cars, &[], 16.0, |cs| {
            let c = &cs[0];
            let (pos, dir) = drawn(&net, c, Vec3::Y);
            assert!(pos.is_finite() && dir.is_finite());
            if let Some((p0, d0)) = last {
                worst_turn = worst_turn.max(d0.angle_between(dir));
                worst_jump = worst_jump.max((pos - p0).length() - c.v / 60.0);
            }
            // Never wide of the two roads' lanes.
            let off = pos.z.abs().min(pos.x.abs());
            assert!(off < 4.0, "the car swung {off:.1} m off its roads at {pos}");
            if pos.length() < 8.0 {
                corner_v = corner_v.min(c.v);
            }
            last = Some((pos, dir));
        });
        assert_eq!(cars[0].path, 1, "it went round the corner");
        assert!(corner_v < 5.0, "it slowed for the corner: {corner_v:.1} m/s");
        assert!(worst_turn < 0.06, "the heading snapped by {worst_turn:.3} rad in a frame");
        assert!(worst_jump < 0.05, "the car jumped {worst_jump:.3} m in a frame");
        assert!(cars[0].v > 10.0, "and picked up speed again: {:.1} m/s", cars[0].v);
    }

    /// Two cars arriving at a crossroads together do not drive through each
    /// other: one gives way, and both get through.
    #[test]
    fn crossing_cars_give_way_instead_of_driving_through_each_other() {
        const K: u64 = 9;
        let (w, e, s, n) = (Vec3::new(-80.0, 0.0, 0.0), Vec3::new(250.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 80.0), Vec3::new(0.0, 0.0, -250.0));
        let mut net = RoadNet { paths: vec![road(w, Vec3::ZERO, [1, K], 2), road(Vec3::ZERO, e, [K, 2], 2), road(s, Vec3::ZERO, [3, K], 4), road(Vec3::ZERO, n, [K, 4], 4)], ..Default::default() };
        net.nodes.insert(K, vec![link(0, 80.0, 1), link(1, 0.0, 0), link(2, 80.0, 1), link(3, 0.0, 0)]);
        for seed in 0..12u32 {
            // Different ranks make different choices of way at the junction.
            let mut cars = vec![placed(0, 40.0, 11.0, 0, [0.5; 3]), placed(2, 40.0, 11.0, 2, [0.5; 3])];
            cars[0].rank = hash(seed, 1);
            cars[1].rank = hash(seed, 2);
            let mut worst = 0.0f32;
            run(&net, &mut cars, &[], 16.0, |cs| {
                if let Some((d, _)) = body(&net, &cs[0], Vec3::Y).overlap(&body(&net, &cs[1], Vec3::Y), Vec3::Y) {
                    worst = worst.max(d);
                }
            });
            assert!(worst < 0.2, "seed {seed}: the cars overlapped by {worst:.2} m");
            for c in &cars {
                assert!(c.path == 1 || c.path == 3, "seed {seed}: a car is still waiting on road {} at {:.0} m", c.path, c.s);
                assert!(c.s > 40.0, "seed {seed}: a car is barely through: {:.0} m", c.s);
            }
        }
    }

    /// A car stops short of someone lying in its lane, and after waiting it
    /// edges past slowly rather than running them over at speed.
    #[test]
    fn a_car_stops_for_a_body_in_the_road_and_edges_past_slowly() {
        let net = RoadNet { paths: vec![road(Vec3::ZERO, Vec3::new(400.0, 0.0, 0.0), [1, 2], 3)], ..Default::default() };
        let body_at = Vec3::new(60.0, 0.0, 0.0);
        let mut cars = vec![placed(0, 10.0, 12.0, 0, [0.5; 3])];
        let (mut stopped, mut fastest_near) = (false, 0.0f32);
        run(&net, &mut cars, &[body_at], 14.0, |cs| {
            let (pos, _) = drawn(&net, &cs[0], Vec3::Y);
            let gap = body_at.x - pos.x - CAR_LEN[0] * 0.5;
            if cs[0].v < 0.1 && gap > 0.0 {
                stopped = true;
                assert!(gap > 1.0, "stopped short: {gap:.1} m");
            }
            // Over the body: from just short of it until the rear is past.
            if gap < 0.5 && gap > -CAR_LEN[0] {
                fastest_near = fastest_near.max(cs[0].v);
            }
        });
        assert!(stopped, "the car stopped for the body");
        assert!(fastest_near <= NUDGE_SPEED + 0.05, "it went by at {fastest_near:.1} m/s");
        assert!(drawn(&net, &cars[0], Vec3::Y).0.x > body_at.x, "and it did get past in the end");
    }

    /// A busy town grid (fifteen by fifteen two-way streets, 70 m blocks,
    /// the tile's full 520 cars) keeps moving: junctions take turns, nobody
    /// is held for good, and cars almost never run into one another.
    #[test]
    fn a_busy_grid_keeps_moving_without_gridlock_or_pileups() {
        let key = |x: i32, y: i32| ((x as u64) << 32) | y as u64;
        let mut net = RoadNet::default();
        for x in 0..15 {
            for y in 0..15 {
                for (bx, by) in [(x + 1, y), (x, y + 1)] {
                    if bx == 15 || by == 15 {
                        continue;
                    }
                    let i = net.paths.len() as u32;
                    let mut p = road(Vec3::new(x as f32 * 70.0, 0.0, y as f32 * 70.0), Vec3::new(bx as f32 * 70.0, 0.0, by as f32 * 70.0), [key(x, y), key(bx, by)], 3);
                    p.oneway = false;
                    net.nodes.entry(key(x, y)).or_default().push(link(i, 0.0, 0));
                    net.nodes.entry(key(bx, by)).or_default().push(link(i, p.len, 1));
                    net.paths.push(p);
                }
            }
        }
        let mut cars: Vec<Car> = spawn(&net, 7).into_iter().take(520).collect();
        for i in 0..cars.len() {
            cars[i].out = room_for(&net, &cars, i, Vec3::Y);
        }
        let out = cars.iter().filter(|c| c.out).count();
        assert!(out > 400, "only {out} cars came out");
        let (mut still, mut crashes, mut worst) = (vec![0u32; cars.len()], 0, 0u32);
        for k in 0..60 * 40 {
            let inp = StepIn { dt: 1.0 / 60.0, up: Vec3::Y, tick: k, player: None, focus: None, people: &[] };
            let r = step(&net, &mut cars, &inp);
            if k > 120 {
                crashes += r.crashes.len();
            }
            for (n, c) in still.iter_mut().zip(&cars) {
                *n = if c.v < 0.3 && c.out { *n + 1 } else { 0 };
                worst = worst.max(*n);
            }
        }
        let moving = cars.iter().filter(|c| c.out && c.v > 1.0).count();
        assert!(worst < 60 * 25, "a car was held for {:.0} s", worst as f32 / 60.0);
        assert!(crashes <= 4, "{crashes} crashes in 38 s");
        assert!(moving * 10 > out * 7, "only {moving} of {out} cars moving");
    }

    /// The packed-key order is the stable sort by lane and distance it replaced,
    /// ties, negative zero and all.
    #[test]
    fn lane_order_matches_stable_sort() {
        let mut seed = 7u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 8
        };
        let cars: Vec<Car> = (0..600)
            .map(|_| Car {
                path: rnd() % 5,
                s: [0.0, -0.0, 12.5, (rnd() % 4000) as f32 * 0.25 - 50.0][(rnd() % 4) as usize],
                fwd: rnd() % 2 == 0,
                lane: (rnd() % 3) as u8,
                ..blank(1.0, 0.0)
            })
            .collect();
        let mut want: Vec<usize> = (0..cars.len()).collect();
        want.sort_by(|&a, &b| {
            let (x, y) = (&cars[a], &cars[b]);
            (x.path, x.fwd, x.lane).cmp(&(y.path, y.fwd, y.lane)).then(x.s.total_cmp(&y.s))
        });
        assert_eq!(lane_order(&cars), want);
    }
}
