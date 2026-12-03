//! Pedestrians: a streamed crowd that walks the sidewalks and footpaths of
//! each detail tile, crosses at the zebra crossings the road mesh draws,
//! avoids people and the player, and reacts to traffic, gunfire and police.
//!
//! The crowd follows traffic's lifecycle: it belongs to a building tile and is
//! stepped, drawn and removed with that tile. Navigation uses the same
//! `RoadNet` the player and traffic use, with the sidewalk band width from
//! `roads::SIDEWALK_W` and the junction stop-line data the crossing paint is
//! derived from. No separate world or physics representation is built: a
//! pedestrian's feet are placed on the path's own surface height, so a tile
//! that is still loading has no pedestrians at all and nobody falls through.
//!
//! Animation is the player's `avatar` rig (walk/run/idle), scaled per person;
//! beyond `FAR_LOD` a single low-poly mesh is drawn instead, and beyond
//! `DRAW_FAR` nothing is. A car that hits someone throws them: the body flies
//! in a ballistic arc, turning head over heels, lands, tumbles and slides to a
//! stop, and lies sprawled (`Tumble`, drawn by `avatar::struck`). A shot or a
//! blast knocks them backwards off their feet the same way. The living then
//! sit or push themselves up and walk back to the pavement; the dead stay
//! where they came to rest. This is a scripted equivalent of a ragdoll inside
//! the streamlined rig, not a physics body. The event queue feeds the HUD, audio,
//! vehicle damage and the wanted/police hook.
use crate::buildings::{hash, Parked};
use crate::cars::{self, Car};
use crate::geo;
use crate::render::{Inst, MeshVertex};
use crate::roads::{Path, RoadNet, SIDEWALK_W};
use crate::sources::{RC_MINOR, RC_SERVICE, RC_TRACK};
use glam::{DVec3, Mat4, Vec3};

/// The most pedestrians one detail tile keeps, however dense its streets.
pub const MAX_PER_TILE: usize = 420;
/// Beyond this a pedestrian is drawn with the single far mesh (m).
pub const FAR_LOD: f64 = 55.0;
/// Beyond this pedestrians are not drawn at all (m).
pub const DRAW_FAR: f64 = 260.0;
/// A tile spawns its crowd when the focus is this close (m, to its edge).
pub const SPAWN_DIST: f64 = 950.0;
/// A tile that falls beyond this distance clears its crowd (m, to its edge).
pub const DESPAWN_DIST: f64 = 1500.0;
/// Only tiles this close are stepped (m, to their edge).
pub const SIM_DIST: f64 = 420.0;
/// Walking speed range (m/s): a relaxed to a brisk walk.
const WALK_SPEED: [f32; 2] = [1.05, 1.55];
/// Joggers and people hurrying for a train (m/s).
const RUN_SPEED: [f32; 2] = [2.6, 3.6];
/// Panic speed (m/s).
const FLEE_SPEED: [f32; 2] = [3.8, 4.8];
/// Sidewalk band width from the kerb; matches `roads::SIDEWALK_W`.
const WALK_OFF: f32 = SIDEWALK_W * 0.5;
/// The closest two bodies may get without one giving way (m).
const BODY_R: f32 = 0.28;
/// Seconds a hit reaction lasts before going down (s).
const HIT_TIME: f32 = 0.55;
/// Seconds spent down before getting up, or before a corpse is removed (s).
const DOWN_TIME: f32 = 2.6;
pub const CORPSE_TIME: f32 = 22.0;
/// Seconds it takes to get back up after lying down (s).
const RISE_TIME: f32 = 1.5;
/// How fast a body slides and rolls to a stop on the road (m/s²): asphalt
/// against clothes, a friction coefficient of about 0.7.
const SLIDE_DECEL: f32 = 6.8;
/// Above this sliding speed a body still tumbles end over end (m/s).
const TUMBLE_SPEED: f32 = 3.0;
/// A thrown body never ends up farther than this from where it stood (m).
const THROW_MAX: f32 = 30.0;
/// Someone walking back to the pavement after a fall covers this (m/s).
const RETURN_SPEED: f32 = 1.1;

/// How many far pedestrian meshes [`far_meshes`] returns. They follow the
/// avatar's parts in the instanced-solid library.
pub const FAR_MESHES: usize = 3;
/// The first far pedestrian mesh id.
pub const MESH_BASE: u32 = crate::avatar::BASE + crate::avatar::PARTS as u32;

/// The public spaces a tile is mostly made of, for the crowd's daily rhythm.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum District {
    Downtown,
    Shopping,
    Residential,
    Park,
    Industrial,
    Rural,
}

impl District {
    /// A short name for the headless crowd check.
    pub fn name(self) -> &'static str {
        match self {
            District::Downtown => "downtown",
            District::Shopping => "shopping",
            District::Residential => "residential",
            District::Park => "park",
            District::Industrial => "industrial",
            District::Rural => "rural",
        }
    }

    /// How much of a street's nominal crowd a district actually fields. The
    /// road network already sets the base density; this is the extra pull of a
    /// shopping street against a quiet residential one.
    pub fn crowd_scale(self) -> f32 {
        match self {
            District::Downtown => 1.0,
            District::Shopping => 1.12,
            District::Residential => 0.85,
            District::Park => 0.68,
            District::Industrial => 0.55,
            District::Rural => 0.35,
        }
    }
}

/// What a pedestrian is doing. `Walk` and `Run` follow the path; `Flee` runs
/// away from an alarm; `Help` goes toward one and calls out; `Watch` stands
/// and looks at police or a disturbance; `Hit` is the moment of a blow and
/// `Down`/`Dead` are the lying poses.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum State {
    Walk,
    Run,
    Idle,
    Flee,
    Help,
    Watch,
    Hit,
    Down,
    Dead,
}

impl State {
    fn moving(self) -> bool {
        matches!(self, State::Walk | State::Run | State::Flee | State::Help)
    }
}

/// What caused an impact or a death, for the reaction, audio and hooks.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Cause {
    Vehicle,
    Weapon,
    Unknown,
}

/// The kind of disturbance a crowd reacts to.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AlarmKind {
    /// A shot or an explosion.
    Gunfire,
    /// Someone has been hit or killed.
    Impact,
    /// A police presence: people stop and watch rather than flee.
    Police,
}

/// A disturbance at a point in the tile's own frame.
#[derive(Copy, Clone, Debug)]
pub struct Alarm {
    pub pos: Vec3,
    pub kind: AlarmKind,
    pub strength: f32,
}

/// The player as the crowd sees them this frame, in the tile's own frame.
#[derive(Copy, Clone, Debug)]
pub struct Player {
    pub pos: Vec3,
    pub vel: Vec3,
    /// Half width and half length of the body or car.
    pub half: [f32; 2],
    /// Facing direction in the tile plane (the planet frame's axes).
    pub dir: Vec3,
    pub on_foot: bool,
}

/// A nearby body sound, for the audio mix.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Voice {
    Chatter,
    Scream,
    Call,
}

/// Something the crowd did that another system needs to hear about.
#[derive(Clone, Debug)]
pub enum Event {
    Footstep { pos: Vec3 },
    Voice { pos: Vec3, kind: Voice },
    /// A body was hit but survived.
    Impact { pos: Vec3, cause: Cause, speed: f32, by_player: bool },
    /// A body died.
    Died { pos: Vec3, cause: Cause, by_player: bool },
    /// Someone saw the player commit an offence: the wanted/police hook.
    Witness { pos: Vec3, cause: Cause, by_player: bool },
}

/// A crossing in progress: the s coordinate on the path and how far across
/// the carriageway the body is.
#[derive(Copy, Clone, Debug)]
struct Crossing {
    from: i8,
    to: i8,
    t: f32,
    dur: f32,
}

/// One pedestrian.
#[derive(Clone, Debug)]
pub struct Ped {
    /// Index into `RoadNet::paths`, or `RoadNet::walks` when `walk`.
    pub path: u32,
    pub walk: bool,
    pub s: f32,
    /// Walking toward increasing s.
    pub fwd: bool,
    /// The sidewalk side: -1 or +1.
    pub side: i8,
    /// Current lateral offset from the centreline (m, positive to `right`).
    pub off: f32,
    pub state: State,
    pub speed: f32,
    /// Gait cycle (radians; half a turn per footstep).
    pub phase: f64,
    pub seed: u32,
    pub style: u8,
    pub scale: f32,
    pub rank: f32,
    pub health: f32,
    pub cause: Cause,
    /// Seconds in the current state.
    pub t: f32,
    /// Next chatter (s), and a cooldown before trying a crossing again.
    chatter: f32,
    cross_cd: f32,
    cross: Option<Crossing>,
    /// A collision shove (tile frame, m) and its speed (m/s).
    push: Vec3,
    push_v: Vec3,
    /// The last footstep index, so one sound is emitted per step.
    step_i: u32,
    /// Faces this bearing while idle and looking (radians).
    face: Option<f64>,
    /// A one-shot call already made while helping.
    called: bool,
    /// Thrown, knocked down, or lying after a blow.
    tumble: Option<Tumble>,
    /// Drawn. The time of day thins the far crowd by `rank`, but the world
    /// only lets someone appear or vanish where the camera cannot see it
    /// happen (`World::update_crowds`), so nobody blinks in and out of view.
    pub shown: bool,
}

/// A body after a blow: its flight, its tumble along the ground, and how it
/// lies once still. Its ground position is the pedestrian's `push`.
#[derive(Copy, Clone, Debug)]
struct Tumble {
    /// Height of the body's lowest point above the ground (m) and its rate.
    h: f32,
    vh: f32,
    /// Velocity along the ground (tile frame, m/s).
    vel: Vec3,
    /// Head over heels and about the spine (rad), and their rates (rad/s);
    /// see `avatar::Struck`.
    spin: f32,
    spin_v: f32,
    roll: f32,
    roll_v: f32,
    /// Seconds since the blow, and seconds lying still.
    t: f32,
    rest: f32,
}

impl Tumble {
    fn airborne(&self) -> bool {
        self.h > 0.0 || self.vh > 0.0
    }

    /// Lying still: on the ground, stopped, and settled flat.
    fn still(&self) -> bool {
        self.rest > 0.15
    }
}

/// The flat lying angle nearest a spin: on the back (-π/2) or front (π/2),
/// give or take whole turns.
fn lie_angle(spin: f32) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI};
    FRAC_PI_2 + ((spin - FRAC_PI_2) / PI).round() * PI
}

/// An angle in -π..π.
fn wrap(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}

/// Advance a body after a blow: a ballistic flight with a small bounce, then
/// a slide that rolls it end over end while it is fast and lays it flat as
/// it slows (critically damped onto the nearest lying angle).
fn tumble_step(tb: &mut Tumble, push: &mut Vec3, dt: f32) {
    use std::f32::consts::PI;
    tb.t += dt;
    if tb.airborne() {
        tb.vh -= 9.81 * dt;
        tb.h += tb.vh * dt;
        *push += tb.vel * dt;
        tb.vel *= (-0.15 * dt).exp();
        tb.spin += tb.spin_v * dt;
        tb.roll += tb.roll_v * dt;
        if tb.h <= 0.0 {
            tb.h = 0.0;
            if tb.vh < -3.5 {
                // A hard landing bounces once, low, and takes speed off.
                tb.vh = -tb.vh * 0.22;
                tb.vel *= 0.65;
                tb.spin_v *= 0.6;
                tb.roll_v *= 0.6;
            } else {
                tb.vh = 0.0;
            }
        }
    } else {
        let sp = tb.vel.length();
        let dv = SLIDE_DECEL * dt;
        tb.vel = if sp > dv { tb.vel * (1.0 - dv / sp) } else { Vec3::ZERO };
        *push += tb.vel * dt;
        let sp = tb.vel.length();
        if sp > TUMBLE_SPEED {
            // Rolling end over end, the way it was already turning.
            let dir = if tb.spin_v.abs() > 0.1 { tb.spin_v.signum() } else { -1.0 };
            tb.spin_v += (dir * sp / 0.55 - tb.spin_v) * (dt * 6.0).min(1.0);
        } else {
            let to = lie_angle(tb.spin);
            tb.spin_v += ((to - tb.spin) * 49.0 - tb.spin_v * 14.0) * dt;
        }
        let to = (tb.roll / PI).round() * PI;
        tb.roll_v += ((to - tb.roll) * 36.0 - tb.roll_v * 12.0) * dt;
        tb.spin += tb.spin_v * dt;
        tb.roll += tb.roll_v * dt;
        let flat = (lie_angle(tb.spin) - tb.spin).abs() < 0.04 && tb.spin_v.abs() < 0.2 && tb.roll_v.abs() < 0.2;
        if sp < 0.05 && flat {
            tb.rest += dt;
        } else {
            tb.rest = 0.0;
        }
    }
    if push.length() > THROW_MAX {
        *push = push.normalize_or_zero() * THROW_MAX;
        tb.vel = Vec3::ZERO;
    }
}

/// Where a pedestrian's feet are and which way they face.
#[derive(Copy, Clone, Debug)]
pub struct Pose {
    /// Feet position in the tile frame.
    pub pos: Vec3,
    pub yaw: f64,
    pub scale: f32,
    pub style: u8,
    /// 0 standing .. 1 lying on the ground.
    pub lying: f32,
    /// The gait phase and speed for the avatar rig.
    pub phase: f64,
    pub speed: f64,
    /// How far the body is above the ground (m): thrown into the air.
    pub lift: f32,
    /// The shape of a body that has been struck, if it has (otherwise the
    /// ordinary walk/run/idle rig).
    pub struck: Option<crate::avatar::Struck>,
}

/// A road-side walking space: a sidewalk or a footpath. The weight is how
/// many people per metre the path attracts over a day.
fn walk_weight(p: &Path, walk: bool) -> f32 {
    if p.hidden || p.len < 1.0 {
        return 0.0;
    }
    if walk {
        // Footpaths are roomy in parks and narrow cut-throughs elsewhere.
        return p.len / 30.0;
    }
    if !p.walk {
        return 0.0;
    }
    let d = match p.class {
        0 | 1 => 1.0 / 9.0,
        2 => 1.0 / 11.0,
        3 | 4 => 1.0 / 14.0,
        5 => 1.0 / 22.0,
        6 => 1.0 / 34.0,
        RC_TRACK => 1.0 / 60.0,
        _ => 1.0 / 90.0,
    };
    p.len * d
}

/// Which district a tile's street network suggests. This is a map-data
/// approximation: OSM land use is not kept in `BuildingData`, so the mix of
/// road classes and footpaths stands in for it.
pub fn district(net: &RoadNet) -> District {
    let mut road = 0.0f32;
    let mut major = 0.0f32;
    let mut minor = 0.0f32;
    let mut foot = 0.0f32;
    let mut junctions = 0usize;
    for p in &net.paths {
        if !p.walk || p.hidden {
            continue;
        }
        road += p.len;
        if p.class <= 2 {
            major += p.len;
        } else if p.class >= RC_MINOR {
            minor += p.len;
        }
        junctions += p.junctions.len();
    }
    for p in &net.walks {
        if !p.hidden {
            foot += p.len;
        }
    }
    if road < 30.0 {
        return if foot > 30.0 { District::Park } else { District::Rural };
    }
    if foot > road * 0.55 {
        District::Park
    } else if major > road * 0.5 {
        District::Downtown
    } else if junctions >= 8 || (minor > road * 0.45 && net.paths.len() >= 10) {
        District::Shopping
    } else if minor > road * 0.72 {
        District::Residential
    } else if net.paths.iter().any(|p| p.class >= RC_SERVICE && p.walk) {
        District::Industrial
    } else {
        District::Residential
    }
}

fn bump(hour: f32, c: f32, w: f32) -> f32 {
    (-((hour - c) / w).powi(2)).exp()
}

/// How many of a district's people are about at a local hour (0..1).
pub fn activity(hour: f32, district: District) -> f32 {
    let h = if hour.is_finite() { hour.rem_euclid(24.0) } else { 12.0 };
    let work = 0.72 * bump(h, 8.3, 2.1) + 0.9 * bump(h, 17.6, 2.7) + 0.55 * bump(h, 13.0, 2.6);
    let day = 0.25 + 0.75 * bump(h, 13.0, 4.2);
    let night = 0.06 + 0.10 * bump(h, 22.0, 3.5);
    let v = match district {
        District::Downtown => night + work * 1.05,
        District::Shopping => night * 0.8 + (0.65 * bump(h, 12.8, 2.8) + 0.85 * bump(h, 18.0, 3.0) + 0.25 * bump(h, 9.0, 2.0)).min(1.0),
        District::Residential => night + 0.85 * bump(h, 8.0, 2.0) + 1.0 * bump(h, 18.2, 2.8) + 0.25 * day,
        District::Park => 0.04 + 0.90 * day,
        District::Industrial => night + 0.45 * bump(h, 7.0, 2.0) + 0.65 * bump(h, 15.0, 3.5),
        District::Rural => 0.08 + 0.32 * day + 0.25 * work,
    };
    v.clamp(0.05, 1.0)
}

fn choose_path(net: &RoadNet, mut pick: f32) -> Option<(u32, bool)> {
    for (i, p) in net.paths.iter().enumerate() {
        let w = walk_weight(p, false);
        if pick < w {
            return Some((i as u32, false));
        }
        pick -= w;
    }
    for (i, p) in net.walks.iter().enumerate() {
        let w = walk_weight(p, true);
        if pick < w {
            return Some((i as u32, true));
        }
        pick -= w;
    }
    None
}

fn path_of<'a>(net: &'a RoadNet, p: &Ped) -> &'a Path {
    if p.walk {
        &net.walks[p.path as usize]
    } else {
        &net.paths[p.path as usize]
    }
}

/// Spawn the tile's crowd. The population follows the amount of walkable
/// street and the mix of road classes; everyone's rank decides whether the
/// time of day thins them out when drawn (as traffic's rank does).
pub fn spawn(net: &RoadNet, tile_seed: u32) -> Vec<Ped> {
    let want: f32 = net.paths.iter().map(|p| walk_weight(p, false)).sum::<f32>() + net.walks.iter().map(|p| walk_weight(p, true)).sum::<f32>();
    let n = (want.round() as usize).min(MAX_PER_TILE);
    let mut out = Vec::with_capacity(n);
    if n == 0 {
        return out;
    }
    // Groups: a third of the crowd arrives in twos or threes, which makes
    // shopping streets and park paths read as social rather than as a queue.
    let mut k = 0u32;
    while out.len() < n {
        let seed = tile_seed ^ k.wrapping_mul(2654435761);
        k += 1;
        let total = want;
        let Some((path, walk)) = choose_path(net, hash(seed, 1) * total) else { break };
        let (len, drive_half, pwalk) = {
            let p = if walk { &net.walks[path as usize] } else { &net.paths[path as usize] };
            (p.len, p.drive_half, p.walk)
        };
        if len < 1.0 {
            continue;
        }
        let side: i8 = if hash(seed, 2) < 0.5 { -1 } else { 1 };
        let fwd = hash(seed, 3) < 0.5;
        let base = if pwalk || !walk { 0.0 } else { side as f32 * (drive_half + WALK_OFF) };
        let group = if hash(seed, 4) < 0.35 { 2 + (hash(seed, 5) * 2.0) as usize } else { 1 };
        // A share of each group waits at a junction or a crossing: the nearest
        // thing this map data has to a station forecourt or a shopping corner.
        let anchor = if !pwalk && !walk {
            let p = &net.paths[path as usize];
            if !p.junctions.is_empty() && hash(seed, 20) < 0.22 {
                p.junctions[(hash(seed, 21) * p.junctions.len() as f32) as usize % p.junctions.len()].0
            } else {
                hash(seed, 6) * len
            }
        } else {
            hash(seed, 6) * len
        };
        let public = !pwalk && !walk && hash(seed, 22) < 0.18;
        for m in 0..group {
            if out.len() >= n {
                break;
            }
            let gs = seed.wrapping_add(m as u32 * 977);
            let s = (anchor + (m as f32 - 0.5) * (0.6 + hash(gs, 7) * 1.8)).clamp(0.2, len - 0.2);
            let h = hash(gs, 8);
            let run = h > 0.88;
            let idle = (!run && h < 0.18) || public;
            let speed = if run { RUN_SPEED[0] + (RUN_SPEED[1] - RUN_SPEED[0]) * hash(gs, 9) } else { WALK_SPEED[0] + (WALK_SPEED[1] - WALK_SPEED[0]) * hash(gs, 9) };
            let state = if idle { State::Idle } else if run { State::Run } else { State::Walk };
            out.push(Ped {
                path,
                walk,
                s,
                fwd,
                side,
                off: base + (hash(gs, 10) - 0.5) * 0.22,
                state,
                speed: if idle { 0.0 } else { speed },
                phase: hash(gs, 11) as f64 * std::f64::consts::TAU,
                seed: gs,
                style: (hash(gs, 12) * crate::avatar::STYLES as f32) as u8,
                scale: 0.90 + 0.17 * hash(gs, 13),
                rank: hash(gs, 14),
                health: 100.0,
                cause: Cause::Unknown,
                t: hash(gs, 15) * 3.0,
                chatter: 8.0 + hash(gs, 16) * 25.0,
                cross_cd: hash(gs, 17) * 2.0,
                cross: None,
                push: Vec3::ZERO,
                push_v: Vec3::ZERO,
                step_i: 0,
                face: None,
                called: false,
                tumble: None,
                shown: true,
            });
            if let Some(p) = out.last_mut() {
                if idle == false && hash(gs, 18) < 0.2 {
                    p.t = 2.0 + hash(gs, 19) * 6.0;
                }
            }
        }
    }
    out
}
/// A driver who jumps out of a traffic car that is being shot at. They
/// start at the car's door (`door`, tile frame), on the pavement side of
/// the car's road (`path`, at `s`) nearest to it, and flee along it away
/// from `threat`. The shove back to their walking line is the same one a
/// knocked-down walker uses, so they run diagonally from the door onto the
/// pavement. `None` for a road the crowd cannot use.
pub fn escapee(net: &RoadNet, path: u32, s: f32, door: Vec3, threat: Vec3, seed: u32, up: Vec3) -> Option<Ped> {
    let p = net.paths.get(path as usize)?;
    if p.len < 1.0 || !door.is_finite() || !threat.is_finite() || !s.is_finite() {
        return None;
    }
    let s = s.clamp(0.0, p.len);
    let (centre, raw) = p.sample(s);
    let raw = raw.normalize_or_zero();
    if raw == Vec3::ZERO {
        return None;
    }
    // Away from whoever is shooting, along the road.
    let fwd = (threat - door).dot(raw) <= 0.0;
    let dir = if fwd { raw } else { -raw };
    let right = dir.cross(up).normalize_or_zero();
    let side: i8 = if (door - centre).dot(right) >= 0.0 { 1 } else { -1 };
    let base = if p.walk { 0.0 } else { side as f32 * (p.drive_half + WALK_OFF) };
    let gs = seed | 1;
    let mut ped = Ped {
        path,
        walk: false,
        s,
        fwd,
        side,
        off: base,
        state: State::Flee,
        speed: FLEE_SPEED[0] + (FLEE_SPEED[1] - FLEE_SPEED[0]) * hash(gs, 9),
        phase: 0.0,
        seed: gs,
        style: (hash(gs, 12) * crate::avatar::STYLES as f32) as u8,
        scale: 0.90 + 0.17 * hash(gs, 13),
        // Never thinned by the time of day: they were just seen getting out.
        rank: 0.0,
        health: 100.0,
        cause: Cause::Unknown,
        t: 0.0,
        chatter: 0.5,
        cross_cd: 6.0,
        cross: None,
        push: Vec3::ZERO,
        push_v: Vec3::ZERO,
        step_i: 0,
        face: None,
        called: false,
        tumble: None,
        shown: true,
    };
    let at = pose(net, &ped, up)?.pos;
    ped.push = door - at;
    ped.push -= up * ped.push.dot(up);
    Some(ped)
}

/// Walk the other way along the same path, on the same pavement. The
/// offset and side are measured to the right of the way someone walks, so
/// both change sign with it; flipping only `fwd` would mirror them onto
/// the far pavement in one frame.
fn turn_round(p: &mut Ped) {
    p.fwd = !p.fwd;
    p.off = -p.off;
    p.side = -p.side;
    if let Some(c) = p.cross.as_mut() {
        c.from = -c.from;
        c.to = -c.to;
    }
}

/// Put a walker who has just changed paths back where they were (`was`,
/// tile frame): the lateral offset and pavement side come from the new
/// path, and whatever is left along it goes into `push`, which they walk
/// off as they go.
fn settle_onto_path(net: &RoadNet, p: &mut Ped, was: Vec3, up: Vec3) {
    let path = path_of(net, p);
    let (centre, raw) = path.sample(p.s.clamp(0.0, path.len));
    let dir = (if p.fwd { raw } else { -raw }).normalize_or_zero();
    let right = dir.cross(up).normalize_or_zero();
    if right == Vec3::ZERO || !was.is_finite() {
        return;
    }
    let off = (was - p.push - centre).dot(right);
    if !off.is_finite() {
        return;
    }
    p.off = off;
    if !p.walk && off.abs() > 0.5 {
        p.side = if off > 0.0 { 1 } else { -1 };
    }
    if let Some(now) = pose(net, p, up).map(|q| q.pos) {
        let rest = was - now;
        let rest = rest - up * rest.dot(up);
        if rest.is_finite() {
            p.push += rest;
        }
    }
}

fn walk_offset(p: &Path) -> f32 {
    if p.walk {
        WALK_OFF
    } else {
        0.0
    }
}

/// The bearing of a direction, for the avatar rig.
fn bearing(up: Vec3, dir: Vec3) -> f64 {
    let mut east = Vec3::Z.cross(up);
    if east.length_squared() < 1e-8 {
        east = Vec3::X;
    }
    let east = east.normalize_or_zero();
    let north = up.cross(east);
    (dir.dot(east) as f64).atan2(dir.dot(north) as f64)
}

/// Where a body is now. `None` for a dead/invalid path (never draws a body
/// into a hole in the world).
pub fn pose(net: &RoadNet, p: &Ped, up: Vec3) -> Option<Pose> {
    if p.path as usize >= if p.walk { net.walks.len() } else { net.paths.len() } || !p.s.is_finite() || !p.off.is_finite() {
        return None;
    }
    let path = path_of(net, p);
    let s = p.s.clamp(0.0, path.len);
    let (centre, raw) = path.sample(s);
    let dir = if p.fwd { raw } else { -raw };
    let dir = dir.normalize_or_zero();
    let right = dir.cross(up).normalize_or_zero();
    let (pos, facing, off) = if let Some(c) = p.cross {
        let base = walk_offset(path);
        let t = c.t.clamp(0.0, 1.0);
        let k = t * t * (3.0 - 2.0 * t);
        let off = c.from as f32 * base + (c.to as f32 * base - c.from as f32 * base) * k;
        let across = right * (c.to - c.from) as f32;
        (centre + right * off, across, off)
    } else {
        (centre + right * p.off, dir, p.off)
    };
    // Stand on the ribbon's cross-slope: `off` is to the right of the way the
    // walker faces, the path's own right only when walking it forward.
    let pos = pos + up * path.lift_at(s, if p.fwd { off } else { -off }) + p.push;
    if !pos.is_finite() || !facing.is_finite() {
        return None;
    }
    let faced = matches!(p.state, State::Idle | State::Watch) || p.tumble.is_some() || p.state == State::Hit;
    let yaw = p.face.filter(|_| faced).unwrap_or_else(|| bearing(up, facing));
    let struck = struck_shape(p);
    // A rough share of lying, for the far body and the hit test.
    let lying = struck.map_or(0.0, |k| k.spin.sin().abs() * (1.0 - k.stand));
    let lift = p.tumble.map_or(0.0, |tb| tb.h);
    Some(Pose { pos, yaw, scale: p.scale, style: p.style, lying, phase: p.phase, speed: if p.cross.is_some() { p.speed as f64 * 0.7 } else if p.state.moving() { p.speed as f64 } else { 0.0 }, lift, struck })
}

/// What a struck body looks like now: flying, tumbling, lying, getting up,
/// or a stagger that does not go down.
fn struck_shape(p: &Ped) -> Option<crate::avatar::Struck> {
    use crate::avatar::Struck;
    let mirror = p.seed & 1 == 1;
    if let Some(tb) = p.tumble {
        let air = if tb.airborne() { 1.0 } else { (tb.vel.length() / 4.0).clamp(0.0, 1.0) };
        let mut k = Struck { spin: tb.spin, roll: tb.roll, air, t: tb.t, mirror, ..Default::default() };
        if p.state == State::Down && p.t > DOWN_TIME {
            // Getting up: unwind the roll, sit up from the back or push up
            // from the front into a crouch, then stand.
            let r = ((p.t - DOWN_TIME) / RISE_TIME).clamp(0.0, 1.0);
            let lie = wrap(lie_angle(tb.spin));
            let (p1, p2) = (smooth(0.0, 0.5, r), smooth(0.5, 1.0, r));
            k.spin = mix(mix(lie, 0.5 * lie.signum(), p1), 0.0, p2);
            k.roll = mix(wrap(tb.roll), 0.0, p1);
            k.crouch = p1;
            k.stand = p2;
            k.air = 0.0;
        }
        return Some(k);
    }
    if p.state == State::Hit {
        // A blow that does not knock them down: rocked back, arms out.
        let k = (std::f32::consts::PI * (p.t / HIT_TIME).clamp(0.0, 1.0)).sin();
        return Some(Struck { spin: -0.32 * k, air: 0.45 * k, stand: 1.0, t: p.t, mirror, ..Default::default() });
    }
    None
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Where a person is if they are in the carriageway, where traffic must
/// stop for them: crossing, or knocked down, lying or getting up in the
/// road. Someone on the pavement is `None`, as is anyone lying on it (the
/// cars look along their own lane anyway).
pub fn in_the_road(net: &RoadNet, p: &Ped, up: Vec3) -> Option<Vec3> {
    let fallen = p.tumble.is_some() || matches!(p.state, State::Hit | State::Down | State::Dead);
    if p.cross.is_none() && !fallen && p.push.length_squared() < 1.0 {
        return None;
    }
    pose(net, p, up).map(|q| q.pos)
}

/// The crossings on a road path: the kerb-to-kerb paint at the end of each
/// stop line. `keep_clear` is (junction projection, junction half-width + 6.5);
/// the zebra lies 2.5 m out from the junction edge, so its distance along the
/// path is `radius - 4` on each side of the junction.
pub fn crossings(p: &Path) -> Vec<f32> {
    if p.hidden {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (sj, r) in &p.keep_clear {
        let off = (*r - 4.0).max(2.5);
        for s in [*sj - off, *sj + off] {
            if s > 1.5 && s < p.len - 1.5 && !out.iter().any(|q: &f32| (*q - s).abs() < 0.5) {
                out.push(s);
            }
        }
    }
    out.sort_by(f32::total_cmp);
    out
}

fn nearest_crossing(p: &Path, s: f32, reach: f32) -> Option<f32> {
    crossings(p).into_iter().find(|c| (s - *c).abs() <= reach)
}

/// Is the zebra at `s` clear of moving traffic? Cars are approached from both
/// sides, so the check is a radius around the crossing rather than a lane.
/// `car_poses[i]` is `cars::drawn` of `cars[i]`, worked out once per step.
fn crossing_clear(path: &Path, s: f32, cars: &[Car], car_poses: &[(Vec3, Vec3)]) -> bool {
    let (c, _) = path.sample(s);
    let reach = path.drive_half + 7.0;
    for (car, &(pos, _)) in cars.iter().zip(car_poses) {
        if car.v < 1.0 || !car.out {
            continue;
        }
        if (pos - c).length() < reach + cars::CAR_LEN[car.model as usize] * 0.5 {
            return false;
        }
    }
    true
}

fn ped_box_push(p: Vec3, up: Vec3, centre: Vec3, dir: Vec3, half: [f32; 2]) -> Option<(Vec3, f32)> {
    if !p.is_finite() || !centre.is_finite() {
        return None;
    }
    let dir = dir.normalize_or_zero();
    if dir.length_squared() < 0.5 {
        return None;
    }
    let right = dir.cross(up).normalize_or_zero();
    let d = p - centre;
    let (lx, lz) = (d.dot(right), d.dot(dir));
    let (cx, cz) = (lx.clamp(-half[0], half[0]), lz.clamp(-half[1], half[1]));
    let delta = d - (right * cx + dir * cz);
    let dist = delta.length();
    let r = BODY_R + 0.18;
    if dist >= r {
        return None;
    }
    let n = if dist > 1e-4 { delta / dist } else { right };
    Some((n, r - dist))
}

fn emit_voice(events: &mut Vec<Event>, pos: Vec3, kind: Voice, focus: Vec3, budget: &mut u8) {
    if *budget == 0 || (pos - focus).length_squared() > 55.0 * 55.0 || !pos.is_finite() {
        return;
    }
    *budget -= 1;
    events.push(Event::Voice { pos, kind });
}

fn emit_step(events: &mut Vec<Event>, pos: Vec3, focus: Vec3, budget: &mut u8) {
    if *budget == 0 || (pos - focus).length_squared() > 42.0 * 42.0 || !pos.is_finite() {
        return;
    }
    *budget = budget.saturating_sub(1);
    events.push(Event::Footstep { pos });
}

/// A blow: `amount` of health lost to `cause`, from `from` (tile frame).
/// `strike` is the velocity of what hit them (a car's, tile frame), or zero
/// for a shot or a blast, which push straight away from `from`.
#[allow(clippy::too_many_arguments)]
fn hurt(ped: &mut Ped, amount: f32, cause: Cause, from: Vec3, by_player: bool, events: &mut Vec<Event>, pos: Vec3, speed: f32, up: Vec3, strike: Vec3) {
    if ped.state == State::Dead || !amount.is_finite() || amount <= 0.0 {
        return;
    }
    ped.health = (ped.health - amount).max(0.0);
    ped.cause = cause;
    let flat = |v: Vec3| v - up * v.dot(up);
    let away = flat(pos - from).normalize_or_zero();
    // Thrown by a car fast enough to sweep the legs away; knocked down by a
    // shot or blast that leaves them badly hurt or dead; otherwise only
    // rocked back.
    let car = flat(strike);
    let thrown = car.length() > 4.0;
    let falls = thrown || ped.health <= 50.0;
    if falls && ped.tumble.is_none_or(|tb| !tb.airborne()) {
        let jitter = |k: u32| hash(ped.seed, k ^ 0x51) * 2.0 - 1.0;
        let tb = if thrown {
            // The bonnet sweeps the legs and the body is carried on at most
            // of the car's speed, lifted a little and turning backwards over
            // it; a glancing blow sends it off to the side.
            let s = car.length();
            let along = car / s;
            let side = flat(away - along * away.dot(along)).normalize_or_zero();
            ped.face = Some(bearing(up, -along));
            Tumble {
                h: 0.0,
                vh: (0.2 * s + 0.6).min(6.5),
                vel: along * (s * 0.82) + side * (s * 0.12) + away * 0.5,
                spin: 0.0,
                spin_v: -(s * 0.55).clamp(3.0, 10.0),
                roll: 0.0,
                roll_v: jitter(1) * s * 0.18,
                t: 0.0,
                rest: 0.0,
            }
        } else {
            // A shot or a slow car: the legs go and the body falls back away
            // from the blow.
            let along = if car.length() > 0.5 { car.normalize() } else { away };
            ped.face = Some(bearing(up, -along));
            Tumble { h: 0.0, vh: 0.6, vel: along * (0.6 + car.length() * 0.5 + speed.min(30.0) * 0.03), spin: 0.0, spin_v: -3.4 - jitter(2).abs(), roll: 0.0, roll_v: jitter(3) * 1.5, t: 0.0, rest: 0.0 }
        };
        ped.tumble = Some(tb);
        ped.push_v = Vec3::ZERO;
    } else if !falls {
        ped.push_v = away * (1.0 + speed * 0.10).min(4.0);
        ped.face = Some(bearing(up, -away));
    }
    if ped.health <= 0.0 {
        ped.state = State::Dead;
        ped.t = 0.0;
        events.push(Event::Died { pos, cause, by_player });
    } else {
        ped.state = State::Hit;
        ped.t = 0.0;
        events.push(Event::Impact { pos, cause, speed, by_player });
    }
}

/// The end of the moment of a blow: a body that was knocked off its feet
/// goes down once it lies still; a stagger is over after `HIT_TIME`.
fn end_hit(p: &mut Ped) {
    match p.tumble {
        Some(tb) if tb.still() => {
            p.state = State::Down;
            p.t = 0.0;
        }
        Some(_) => {}
        None if p.t >= HIT_TIME => {
            p.state = if p.health <= 50.0 { State::Down } else { State::Walk };
            p.t = 0.0;
        }
        None => {}
    }
}

/// Advance every pedestrian of one tile. The crowd is capped at
/// [`MAX_PER_TILE`]; pair avoidance is a small O(n²) pass (enough for a busy
/// street, and measured in the crowd check) rather than a second physics world.
pub fn step(net: &RoadNet, peds: &mut Vec<Ped>, dt: f32, up: Vec3, cars: &[Car], parked: &[Parked], player: Option<Player>, alarms: &[Alarm], tick: u32, focus: Vec3) -> Vec<Event> {
    let mut events = Vec::new();
    if !(dt > 0.0) || !dt.is_finite() || !up.is_finite() {
        return events;
    }
    let dt = dt.clamp(0.0, 0.25);
    let mut budget = 10u8;
    // Someone knocked down halfway across the road stays where they were:
    // the crossing ends where the body is.
    for p in peds.iter_mut() {
        if p.tumble.is_some() {
            if let Some(c) = p.cross.take() {
                let path = path_of(net, p);
                let base = walk_offset(path);
                let t = c.t.clamp(0.0, 1.0);
                let k = t * t * (3.0 - 2.0 * t);
                p.off = c.from as f32 * base + (c.to as f32 - c.from as f32) * base * k;
            }
        }
    }
    let mut poses: Vec<Option<Vec3>> = Vec::with_capacity(peds.len());
    for p in peds.iter() {
        poses.push(pose(net, p, up).map(|q| q.pos));
    }
    let meta: Vec<(bool, u32, bool)> = peds.iter().map(|p| (p.state == State::Dead, p.seed, p.cross.is_some())).collect();
    // The cars do not move during this step, so every walker shares one pose
    // per car (worked out per walker, this was most of the crowd's frame time).
    let car_poses: Vec<(Vec3, Vec3)> = cars.iter().map(|c| cars::drawn(net, c, up)).collect();
    // Avoidance and movement. Neighbours are read from the previous pose: one
    // pass, no iteration order jitter.
    for (i, p) in peds.iter_mut().enumerate() {
        if p.state == State::Dead {
            p.t += dt;
            if let Some(tb) = p.tumble.as_mut() {
                if !tb.still() {
                    tumble_step(tb, &mut p.push, dt);
                }
            } else if p.push_v != Vec3::ZERO || p.push != Vec3::ZERO {
                cars::shove_step(&mut p.push, &mut p.push_v, dt);
            }
            continue;
        }
        p.t += dt;
        // A body in the air or on the ground moves by its tumble; once it
        // starts getting up it stays put.
        if let Some(tb) = p.tumble.as_mut() {
            if !(p.state == State::Down && p.t > DOWN_TIME) {
                tumble_step(tb, &mut p.push, dt);
            }
        }
        p.cross_cd = (p.cross_cd - dt).max(0.0);
        p.chatter -= dt;
        if p.t > 30.0 {
            p.t = 0.0;
        }
        let Some(me) = poses[i] else { continue };
        let path = if p.walk { &net.walks[p.path as usize] } else { &net.paths[p.path as usize] };
        let s = p.s.clamp(0.0, path.len);
        let (_, raw) = path.sample(s);
        let dir = if p.fwd { raw } else { -raw };
        let dir = dir.normalize_or_zero();
        let right = dir.cross(up).normalize_or_zero();
        let across = path.walk || p.walk;
        let band = walk_offset(path);

        // ---- reactions
        let mut closest: Option<(f32, &Alarm)> = None;
        for a in alarms {
            let d = (a.pos - me).length();
            if closest.is_none_or(|(cd, _)| d < cd) {
                closest = Some((d, a));
            }
        }
        if let Some((d, a)) = closest {
            let radius = match a.kind {
                AlarmKind::Gunfire => 45.0 * a.strength.clamp(0.4, 1.0),
                AlarmKind::Impact => 22.0,
                AlarmKind::Police => 25.0,
            };
            if d < radius && p.state != State::Hit && p.state != State::Down && p.state != State::Flee && p.state != State::Help {
                match a.kind {
                    AlarmKind::Gunfire => {
                        p.state = if hash(p.seed, tick) < 0.06 { State::Help } else { State::Flee };
                        p.t = 0.0;
                        if hash(p.seed, tick ^ 3) < 0.4 {
                            emit_voice(&mut events, me, Voice::Scream, focus, &mut budget);
                        }
                    }
                    AlarmKind::Impact => {
                        p.state = if hash(p.seed, tick) < 0.4 { State::Help } else { State::Flee };
                        p.t = 0.0;
                    }
                    AlarmKind::Police => {
                        p.state = State::Watch;
                        p.t = 0.0;
                        p.face = Some(bearing(up, a.pos - me));
                    }
                }
            }
        }
        // A speeding car close by: startle and run, rather than wait to be hit.
        if p.state == State::Walk || p.state == State::Run || p.state == State::Idle {
            for (car, &(cp, cd)) in cars.iter().zip(&car_poses) {
                if car.v < 8.0 || !car.out {
                    continue;
                }
                let d = (cp - me).length();
                if d < 8.0 {
                    let toward = (me - cp).dot(cd);
                    if toward > 0.0 && hash(p.seed, tick ^ 1) < 0.85 {
                        p.state = State::Flee;
                        p.t = 0.0;
                        if hash(p.seed, tick ^ 2) < 0.35 {
                            emit_voice(&mut events, me, Voice::Scream, focus, &mut budget);
                        }
                        break;
                    }
                }
            }
        }

        // ---- state transitions
        match p.state {
            State::Hit => end_hit(p),
            State::Down => {
                let up_again = if p.tumble.is_some() { DOWN_TIME + RISE_TIME } else { DOWN_TIME };
                if p.t >= up_again {
                    p.state = if p.health <= 0.0 { State::Dead } else { State::Walk };
                    p.t = 0.0;
                    if p.state == State::Walk {
                        p.tumble = None;
                        p.face = None;
                    }
                }
            }
            State::Idle => {
                if p.t > 1.5 + hash(p.seed, 4) * 4.0 {
                    p.state = State::Walk;
                    p.t = 0.0;
                    p.face = None;
                }
            }
            State::Watch => {
                if p.t > 2.0 + hash(p.seed, 5) * 2.5 {
                    p.state = State::Walk;
                    p.t = 0.0;
                    p.face = None;
                }
            }
            State::Flee => {
                if p.t > 5.0 + hash(p.seed, 6) * 4.0 {
                    p.state = State::Walk;
                    p.t = 0.0;
                }
            }
            State::Help => {
                // The first person on the scene calls out; then the group
                // drifts away as the shock passes.
                if !p.called && closest.is_some() {
                    p.called = true;
                    emit_voice(&mut events, me, Voice::Call, focus, &mut budget);
                }
                if p.t > 6.0 {
                    p.state = State::Walk;
                    p.t = 0.0;
                    p.called = false;
                }
            }
            _ => {}
        }

        // ---- desired speed and lateral target
        let mut speed = match p.state {
            State::Walk => WALK_SPEED[0] + (WALK_SPEED[1] - WALK_SPEED[0]) * hash(p.seed, 7),
            State::Run => RUN_SPEED[0] + (RUN_SPEED[1] - RUN_SPEED[0]) * hash(p.seed, 8),
            State::Flee => FLEE_SPEED[0] + (FLEE_SPEED[1] - FLEE_SPEED[0]) * hash(p.seed, 9),
            State::Help => RUN_SPEED[0],
            State::Hit | State::Down | State::Dead | State::Idle | State::Watch => 0.0,
        };
        let mut steer = 0.0f32;
        let mut blocked = 0.0f32;

        // The player on foot: give them room, and turn to look when idle.
        if let Some(pl) = player {
            if pl.on_foot {
                let d = me - pl.pos;
                let dist = d.length();
                if dist < 2.4 && dist > 1e-3 {
                    let side = d.dot(right);
                    if dist < 1.5 && p.state.moving() {
                        steer += if side.abs() > 0.05 { -side.signum() * 0.55 } else { -0.45 };
                        blocked = blocked.max(1.0 - dist / 1.6);
                    } else if p.state == State::Idle && dist < 3.0 {
                        p.face = Some(bearing(up, pl.pos - me));
                    }
                }
            }
        }
        // Other pedestrians: pass on the right, slow behind someone, and give
        // way when the gap closes. The tie-break by seed keeps two people from
        // choosing the same side and shimmering.
        for j in 0..meta.len() {
            if i == j || meta[j].0 || meta[j].2 || p.cross.is_some() {
                continue;
            }
            let Some(other) = poses[j] else { continue };
            let d = other - me;
            let dist = d.length();
            if dist > 2.2 || dist < 1e-3 {
                continue;
            }
            let ahead = d.dot(dir) * if p.fwd { 1.0 } else { -1.0 };
            let side = d.dot(right);
            if ahead > -0.25 && ahead < 2.0 && side.abs() < 1.0 {
                let close = 1.0 - dist / 2.2;
                if ahead > 0.1 {
                    blocked = blocked.max(close * 0.9);
                    if hash(p.seed.wrapping_add(meta[j].1), tick) < 0.5 {
                        steer -= 0.32 * close;
                    } else {
                        steer += 0.32 * close;
                    }
                } else if meta[j].1 > p.seed {
                    steer += 0.25 * close;
                } else {
                    steer -= 0.25 * close;
                }
            }
        }
        // Parked cars: step around the kerbside body rather than through it.
        for pk in parked {
            let pc = pk.pos + pk.shift;
            let d = pc - me;
            if d.length_squared() > 12.0 {
                continue;
            }
            let dirp = pk.fwd.normalize_or_zero();
            let half = [cars::player_geom(pk.model).half[0] as f32 + 0.25, cars::player_geom(pk.model).half[1] as f32 + 0.25];
            if let Some((n, overlap)) = ped_box_push(me, up, pc, dirp, half) {
                let side = n.dot(right);
                if side.abs() > 0.05 {
                    steer += side.signum() * (overlap * 4.0).min(0.7);
                }
                blocked = blocked.max(0.7);
            }
        }
        // Street furniture: the lamp posts and signal poles the road mesh puts
        // on the kerb, recomputed from the same spacing constants as roads.rs.
        // Only the near ones matter; this keeps a walker off a pole without
        // carrying a second copy of the street furniture.
        if across {
            let (lit, sp, inset) = if path.class <= 1 { (true, 48.0, 0.4) } else { (true, 36.0, 1.5) };
            if lit && !path.hidden && path.class <= RC_MINOR {
                let k = (s / sp).floor();
                for kk in [k, k + 1.0] {
                    let at = (kk + 0.5) * sp;
                    let d = at - s;
                    if d.abs() > 1.2 {
                        continue;
                    }
                    // Lamps alternate sides; the pole is inset from the ribbon
                    // edge, so it stands inside the sidewalk band.
                    let lamp_side = if kk as i64 % 2 == 0 { 1.0f32 } else { -1.0 };
                    let pole_off = lamp_side * (path.drive_half + SIDEWALK_W - inset);
                    let lateral = p.off - pole_off;
                    if lateral.abs() < 0.55 {
                        let push = if lateral.abs() < 0.05 { 0.4 } else { -lateral.signum() * 0.35 };
                        steer += push;
                        blocked = blocked.max(0.35);
                    }
                }
            }
        }
        // Flee and help choose a direction along the path that moves with or
        // away from the alarm; they stay on the pavement either way.
        if matches!(p.state, State::Flee | State::Help) {
            if let Some((_, a)) = closest {
                let path_dir = dir * if p.fwd { 1.0 } else { -1.0 };
                let toward = (a.pos - me).dot(path_dir);
                if (p.state == State::Flee && toward > 0.0) || (p.state == State::Help && toward < 0.0) {
                    turn_round(p);
                }
            }
        }
        if p.state == State::Help {
            if let Some((d, _)) = closest {
                if d < 2.5 {
                    speed *= 0.15;
                }
            }
        }
        // A crossing waits at the kerb for a gap in the traffic.
        if p.cross.is_none() && p.cross_cd <= 0.0 && !p.walk && matches!(p.state, State::Walk | State::Run | State::Flee | State::Help) {
            if let Some(cs) = nearest_crossing(path, p.s, 0.9) {
                if !crossing_clear(path, cs, cars, &car_poses) {
                    speed = 0.0;
                    p.s = cs;
                } else if hash(p.seed, tick) < 0.55 {
                    p.cross = Some(Crossing { from: p.side, to: -p.side, t: 0.0, dur: (2.0 * path.drive_half / 1.25).max(1.2) });
                    p.s = cs;
                    p.cross_cd = 5.0;
                } else {
                    p.cross_cd = 4.0;
                }
            }
        }
        if let Some(c) = p.cross.as_mut() {
            let base = walk_offset(path);
            c.t += dt / c.dur;
            if c.t >= 1.0 {
                p.side = c.to;
                p.off = p.side as f32 * (if p.walk { 0.0 } else { path.drive_half + base });
                p.cross = None;
                p.cross_cd = 1.5;
            }
        }
        if p.cross.is_none() && p.tumble.is_none() {
            // Back on their feet after a fall or a shove, they walk back to
            // their line on the pavement.
            if p.state.moving() && p.push_v == Vec3::ZERO && p.push != Vec3::ZERO {
                let back = p.push.clamp_length_max(RETURN_SPEED * dt);
                p.push -= back;
            }
            // Keep the walking line inside the sidewalk band, away from the
            // kerb and the wall, whatever the avoidance asked for.
            let base = if p.walk { 0.0 } else { p.side as f32 * (path.drive_half + band) };
            let room = if p.walk { (path.drive_half - 0.25).max(0.25) } else { (SIDEWALK_W * 0.5 - 0.25).max(0.2) };
            let mut want = base + steer * 0.8;
            want = want.clamp(base - room, base + room);
            p.off += (want - p.off) * (dt * 4.5).min(1.0);
        }
        // Speed eases toward the wish; a blocked walker nearly stops.
        let want_speed = (speed * (1.0 - 0.72 * blocked.min(1.0))).max(0.0);
        let accel = if p.state == State::Hit || p.state == State::Down { 18.0 } else { 5.0 };
        p.speed += (want_speed - p.speed).clamp(-accel * dt, accel * dt);
        p.speed = p.speed.clamp(0.0, FLEE_SPEED[1]);
        if p.cross.is_none() && p.state.moving() && p.speed > 0.02 {
            let before = p.s;
            p.s += p.speed * dt * if p.fwd { 1.0 } else { -1.0 };
            // Gait phase: half a turn per footstep, as the avatar rig expects.
            let stride = crate::character::stride_len(p.speed as f64).max(0.1);
            p.phase = (p.phase + p.speed as f64 / stride * std::f64::consts::PI * dt as f64) % std::f64::consts::TAU;
            let step = (p.phase / std::f64::consts::PI) as u32;
            if step != p.step_i {
                p.step_i = step;
                if let Some(q) = pose(net, p, up) {
                    emit_step(&mut events, q.pos, focus, &mut budget);
                }
            }
            // Crossings are entered where their paint is, in either direction.
            if p.cross.is_none() && matches!(p.state, State::Walk | State::Run | State::Flee | State::Help) {
                if let Some(cs) = nearest_crossing(path, p.s, 0.8) {
                    if (before < cs && p.s >= cs) || (before > cs && p.s <= cs) {
                        if crossing_clear(path, cs, cars, &car_poses) && hash(p.seed, tick ^ 5) < 0.6 {
                            p.s = cs;
                            p.speed = 0.0;
                            p.cross = Some(Crossing { from: p.side, to: -p.side, t: 0.0, dur: (2.0 * path.drive_half / 1.25).max(1.2) });
                            p.cross_cd = 4.0;
                        }
                    }
                }
            }
            if p.s <= 0.0 || p.s >= path.len {
                let at_start = p.s <= 0.0;
                let key = path.nodes[if at_start { 0 } else { 1 }];
                let mut opts: Vec<(u32, bool, f32, bool, f32)> = Vec::new();
                if let Some(links) = net.ped_nodes.get(&key) {
                    for l in links {
                        if l.path == p.path && l.walk == p.walk {
                            continue;
                        }
                        let q = if l.walk { net.walks.get(l.path as usize) } else { net.paths.get(l.path as usize) };
                        let Some(q) = q else { continue };
                        if q.hidden || !(q.walk || l.walk) || q.len < 1.0 {
                            continue;
                        }
                        let w = if l.walk { 1.4 } else if q.class <= 4 { 1.0 } else { 0.7 };
                        match l.end {
                            0 => {
                                opts.push((l.path, l.walk, 0.0, true, w));
                            }
                            1 => {
                                opts.push((l.path, l.walk, q.len, false, w));
                            }
                            _ => {
                                opts.push((l.path, l.walk, l.at, true, w));
                                opts.push((l.path, l.walk, l.at, false, w));
                            }
                        }
                    }
                }
                let total: f32 = opts.iter().map(|o| o.4).sum();
                if total > 0.0 {
                    let was = pose(net, p, up).map(|q| q.pos);
                    let mut pick = hash(p.seed, tick) * total;
                    for o in &opts {
                        if pick < o.4 {
                            p.path = o.0;
                            p.walk = o.1;
                            p.s = o.2;
                            p.fwd = o.3;
                            p.cross = None;
                            break;
                        }
                        pick -= o.4;
                    }
                    // Onto the new path from exactly where they stood: the
                    // side and offset are measured against it, and what is
                    // left along it is a shove they walk off. (Taking the
                    // old offset over put a walker turning left on the far
                    // corner of the junction in one frame.)
                    if let Some(was) = was {
                        settle_onto_path(net, p, was, up);
                    }
                } else {
                    // Dead end: turn around, staying on the same pavement.
                    turn_round(p);
                    p.s = p.s.clamp(0.0, path.len);
                    p.speed = 0.0;
                }
            }
        }
        if p.chatter <= 0.0 {
            p.chatter = 10.0 + hash(p.seed, tick) * 30.0;
            if matches!(p.state, State::Walk | State::Run | State::Idle) {
                emit_voice(&mut events, me, Voice::Chatter, focus, &mut budget);
            }
        }
    }

    // ---- body collisions and impacts
    let now: Vec<Option<Vec3>> = peds.iter().map(|p| pose(net, p, up).map(|q| q.pos)).collect();
    let live: Vec<(bool, bool)> = peds.iter().map(|p| (p.state == State::Dead, p.cross.is_some())).collect();
    for i in 0..peds.len() {
        if live[i].0 {
            continue;
        }
        let Some(me) = now[i] else { continue };
        let p = &mut peds[i];
        // Hard separation: nobody walks through anyone else.
        for j in 0..now.len() {
            if i == j || live[j].0 || live[j].1 || p.cross.is_some() || p.tumble.is_some() {
                continue;
            }
            let Some(other) = now[j] else { continue };
            let d = other - me;
            let dist = d.length();
            if dist > 1e-3 && dist < BODY_R * 2.0 {
                let push = d / dist * (BODY_R * 2.0 - dist) * 0.5;
                let path = if p.walk { &net.walks[p.path as usize] } else { &net.paths[p.path as usize] };
                let (_, raw) = path.sample(p.s.clamp(0.0, path.len));
                let dir = if p.fwd { raw } else { -raw };
                let right = dir.normalize_or_zero().cross(up).normalize_or_zero();
                p.off = (p.off - push.dot(right) * 0.5).clamp(-path.drive_half - SIDEWALK_W, path.drive_half + SIDEWALK_W);
            }
        }
        // Moving traffic: a real hit knocks down, hurts and can kill.
        for (car, &(cp, cd)) in cars.iter().zip(&car_poses) {
            if car.v < 1.0 || !car.out {
                continue;
            }
            let d = (cp - me).length();
            if d > 8.0 {
                continue;
            }
            let half = [cars::player_geom(car.model).half[0] as f32, cars::player_geom(car.model).half[1] as f32];
            if let Some((_n, _overlap)) = ped_box_push(me, up, cp, cd, half) {
                let speed = car.v.max(0.0);
                if speed > 2.5 {
                    let damage = ((speed - 2.5) * 13.0).min(140.0);
                    let cause = Cause::Vehicle;
                    hurt(p, damage, cause, cp, false, &mut events, me, speed, up, cd * speed);
                    emit_voice(&mut events, me, Voice::Scream, focus, &mut budget);
                    if damage > 25.0 {
                        events.push(Event::Witness { pos: me, cause, by_player: false });
                    }
                } else {
                    // A slowly rolling car is still solid: step aside.
                    p.push_v += (me - cp).normalize_or_zero() * 0.5;
                }
            }
        }
        // The player's car (or body). On foot the player only nudges people
        // aside; at speed the blow goes through the same damage path.
        if let Some(pl) = player {
            let d = (pl.pos - me).length();
            if d < 7.0 {
                let dir = pl.dir.normalize_or_zero();
                if let Some((_n, _overlap)) = ped_box_push(me, up, pl.pos, dir, pl.half) {
                    let speed = pl.vel.length();
                    if speed > 2.0 {
                        let damage = ((speed - 2.0) * 16.0).min(160.0);
                        let strike = if pl.on_foot { Vec3::ZERO } else { pl.vel };
                        hurt(p, damage, Cause::Vehicle, pl.pos, true, &mut events, me, speed, up, strike);
                        emit_voice(&mut events, me, Voice::Scream, focus, &mut budget);
                        events.push(Event::Witness { pos: me, cause: Cause::Vehicle, by_player: true });
                    } else {
                        p.push_v += (me - pl.pos).normalize_or_zero() * 0.6;
                    }
                }
            }
        }
        // Shove drift (a knockback) is integrated for every live body.
        if p.push_v != Vec3::ZERO || p.push != Vec3::ZERO {
            cars::shove_step(&mut p.push, &mut p.push_v, dt);
        }
        if p.state == State::Hit {
            end_hit(p);
        }
    }
    peds.retain(|p| !(p.state == State::Dead && p.t > CORPSE_TIME));
    events
}

/// A coarse weapon hit hook: the nearest pedestrian to `pos` within `radius`
/// in the direction `dir` takes the blow. The ground weapons use the exact
/// body test instead ([`ray`] and [`shoot`], see `firefight.rs`).
pub fn weapon_hit(net: &RoadNet, peds: &mut [Ped], pos: Vec3, dir: Vec3, radius: f32, power: f32, up: Vec3) -> Option<(Vec3, bool)> {
    let dir = dir.normalize_or_zero();
    let mut best: Option<(f32, usize)> = None;
    for (i, p) in peds.iter().enumerate() {
        if p.state == State::Dead {
            continue;
        }
        let Some(q) = pose(net, p, up) else { continue };
        let d = q.pos - pos;
        let along = d.dot(dir);
        if along < 0.0 || along > radius || d.length() > radius {
            continue;
        }
        let lateral = (d - dir * along).length();
        if lateral > 1.2 {
            continue;
        }
        if best.is_none_or(|(b, _)| along < b) {
            best = Some((along, i));
        }
    }
    let (_, i) = best?;
    let me = pose(net, &peds[i], up)?.pos;
    let mut events = Vec::new();
    hurt(&mut peds[i], power, Cause::Weapon, pos, true, &mut events, me, 20.0, up, Vec3::ZERO);
    Some((me, peds[i].state == State::Dead))
}

/// The pedestrian a ray from `from` along `dir` (tile frame) meets first
/// within `max` metres: (distance, index). The body is a capsule from the
/// feet to the top of the head, 0.28 m round; a body on the ground is a
/// low, wide one. The dead are passed over.
pub fn ray(net: &RoadNet, peds: &[Ped], from: Vec3, dir: Vec3, max: f32, up: Vec3) -> Option<(f32, usize)> {
    let dir = dir.normalize_or_zero();
    if dir == Vec3::ZERO || !(max > 0.0) {
        return None;
    }
    let mut best: Option<(f32, usize)> = None;
    for (i, p) in peds.iter().enumerate() {
        if p.state == State::Dead {
            continue;
        }
        let Some(q) = pose(net, p, up) else { continue };
        // Cheap reject: nowhere near the line.
        let d = q.pos - from;
        let along = d.dot(dir);
        if along < -1.0 || along > max + 2.0 || (d - dir * along).length() > 2.5 {
            continue;
        }
        let (a, b, r) = if q.lying > 0.5 {
            // (lying: a low, wide shape round where the body is down)
            (q.pos + up * 0.15, q.pos + up * 0.3, 0.6 * q.scale)
        } else {
            (q.pos + up * 0.25, q.pos + up * (1.55 * q.scale), 0.28)
        };
        if let Some(t) = ray_capsule(from, dir, a, b, r) {
            if t <= max && best.is_none_or(|(bt, _)| t < bt) {
                best = Some((t, i));
            }
        }
    }
    best
}

/// A ray (unit `dir`) against a capsule from `a` to `b` of radius `r`: the
/// distance at which it enters, if it does.
pub(crate) fn ray_capsule(o: Vec3, dir: Vec3, a: Vec3, b: Vec3, r: f32) -> Option<f32> {
    // Sample the ray finely around its closest approach to the segment: a
    // capsule is small, so a few refinement passes are exact to a millimetre.
    let ab = b - a;
    let len2 = ab.length_squared().max(1e-6);
    let dist2 = |t: f32| {
        let p = o + dir * t;
        let s = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
        (p - (a + ab * s)).length_squared()
    };
    // Closest approach of the ray to the segment's middle as a start, then a
    // golden-section search over a window round it.
    let mid = (a + b) * 0.5;
    let t_mid = (mid - o).dot(dir).max(0.0);
    let half = ab.length() * 0.5 + r + 0.5;
    let (mut lo, mut hi) = ((t_mid - half).max(0.0), t_mid + half);
    for _ in 0..40 {
        let m1 = lo + (hi - lo) * 0.382;
        let m2 = lo + (hi - lo) * 0.618;
        if dist2(m1) < dist2(m2) {
            hi = m2;
        } else {
            lo = m1;
        }
    }
    let tc = 0.5 * (lo + hi);
    if dist2(tc) > r * r {
        return None;
    }
    // Back towards the shooter to the surface.
    let (mut a_t, mut b_t) = ((tc - r - 0.5).max(0.0), tc);
    if dist2(a_t) <= r * r {
        return Some(a_t);
    }
    for _ in 0..24 {
        let m = 0.5 * (a_t + b_t);
        if dist2(m) <= r * r {
            b_t = m;
        } else {
            a_t = m;
        }
    }
    Some(b_t)
}

/// A bullet (or a blow) from the player strikes pedestrian `i`: the same
/// damage, death and reaction path as a car, and anyone near enough sees it.
/// Returns where the body is and whether the hit was fatal.
pub fn shoot(net: &RoadNet, peds: &mut [Ped], i: usize, power: f32, from: Vec3, up: Vec3, events: &mut Vec<Event>) -> Option<(Vec3, bool)> {
    let me = pose(net, peds.get(i)?, up)?.pos;
    hurt(&mut peds[i], power, Cause::Weapon, from, true, events, me, 6.0, up, Vec3::ZERO);
    events.push(Event::Witness { pos: me, cause: Cause::Weapon, by_player: true });
    let mut budget = 2u8;
    emit_voice(events, me, Voice::Scream, me, &mut budget);
    Some((me, peds[i].state == State::Dead))
}

/// An explosion at `centre` (tile frame): everyone inside `radius` is hurt by
/// `damage(distance)` and thrown away from it. Returns how many were killed.
pub fn blast(net: &RoadNet, peds: &mut [Ped], centre: Vec3, radius: f32, by_player: bool, up: Vec3, damage: &dyn Fn(f32) -> f32, events: &mut Vec<Event>) -> usize {
    let mut killed = 0;
    let mut hurt_any = false;
    let mut budget = 4u8;
    for p in peds.iter_mut() {
        if p.state == State::Dead {
            continue;
        }
        let Some(q) = pose(net, p, up) else { continue };
        let d = (q.pos + up * 0.9 - centre).length();
        if d > radius {
            continue;
        }
        let amount = damage(d);
        if amount <= 0.0 {
            continue;
        }
        // (the blast throws harder than a car: speed feeds the shove)
        hurt(p, amount, Cause::Weapon, centre, by_player, events, q.pos, 30.0, up, Vec3::ZERO);
        hurt_any = true;
        if p.state == State::Dead {
            killed += 1;
        }
        emit_voice(events, q.pos, Voice::Scream, q.pos, &mut budget);
    }
    if by_player && hurt_any {
        events.push(Event::Witness { pos: centre, cause: Cause::Weapon, by_player: true });
    }
    killed
}

/// The far meshes: a torso, head, two legs and two arms in one rigid low-poly
/// body, three clothing colours. A crowd beyond `FAR_LOD` costs one instance
/// each and three draw calls.
pub fn far_meshes() -> Vec<(Vec<MeshVertex>, Vec<u32>)> {
    let colours: [[f32; 3]; 3] = [[0.11, 0.13, 0.18], [0.22, 0.16, 0.11], [0.10, 0.16, 0.09]];
    colours.iter().map(|c| far_body(*c)).collect()
}

fn far_body(c: [f32; 3]) -> (Vec<MeshVertex>, Vec<u32>) {
    let mut v = Vec::new();
    let mut i = Vec::new();
    let mut quad = |a: Vec3, b: Vec3, d: Vec3, e: Vec3, col: [f32; 3]| {
        let n = (b - a).cross(d - a).normalize_or_zero();
        let base = v.len() as u32;
        for p in [a, b, d, e] {
            v.push(MeshVertex { pos: p.into(), nrm: n.into(), col: [col[0], col[1], col[2], crate::avatar::MAT_FIXED] });
        }
        i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    };
    let mut cuboid = |lo: Vec3, hi: Vec3, col: [f32; 3]| {
        // six faces, outward winding; the far shader does not need great normals
        quad(Vec3::new(lo.x, lo.y, hi.z), Vec3::new(hi.x, lo.y, hi.z), Vec3::new(hi.x, hi.y, hi.z), Vec3::new(lo.x, hi.y, hi.z), col);
        quad(Vec3::new(hi.x, lo.y, lo.z), Vec3::new(lo.x, lo.y, lo.z), Vec3::new(lo.x, hi.y, lo.z), Vec3::new(hi.x, hi.y, lo.z), col);
        quad(Vec3::new(hi.x, lo.y, hi.z), Vec3::new(hi.x, lo.y, lo.z), Vec3::new(hi.x, hi.y, lo.z), Vec3::new(hi.x, hi.y, hi.z), col);
        quad(Vec3::new(lo.x, lo.y, lo.z), Vec3::new(lo.x, lo.y, hi.z), Vec3::new(lo.x, hi.y, hi.z), Vec3::new(lo.x, hi.y, lo.z), col);
        quad(Vec3::new(lo.x, hi.y, hi.z), Vec3::new(hi.x, hi.y, hi.z), Vec3::new(hi.x, hi.y, lo.z), Vec3::new(lo.x, hi.y, lo.z), col);
    };
    let skin = [c[0] * 1.8 + 0.2, c[1] * 1.5 + 0.12, c[2] * 1.2 + 0.08];
    cuboid(Vec3::new(-0.19, 0.92, -0.11), Vec3::new(0.19, 1.47, 0.11), c);
    cuboid(Vec3::new(-0.10, 1.47, -0.09), Vec3::new(0.10, 1.70, 0.09), skin);
    cuboid(Vec3::new(-0.16, 0.00, -0.09), Vec3::new(-0.03, 0.94, 0.09), [c[0] * 0.7, c[1] * 0.7, c[2] * 0.9]);
    cuboid(Vec3::new(0.03, 0.00, -0.09), Vec3::new(0.16, 0.94, 0.09), [c[0] * 0.7, c[1] * 0.7, c[2] * 0.9]);
    cuboid(Vec3::new(-0.28, 0.78, -0.07), Vec3::new(-0.19, 1.45, 0.07), c);
    cuboid(Vec3::new(0.19, 0.78, -0.07), Vec3::new(0.28, 1.45, 0.07), c);
    (v, i)
}

/// Where a pedestrian is drawn: the near avatar rig at `FAR_LOD`, the far
/// single mesh out to `DRAW_FAR`, nothing beyond.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Lod {
    Near,
    Far,
    Hidden,
}

/// 0 below `a`, 1 above `b`, smooth between.
pub fn fade(a: f64, b: f64, x: f64) -> f32 {
    let t = ((x - a) / (b - a).max(1e-6)).clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t)) as f32
}

/// The instance code (`Inst::ext[0]`) that draws a crowd figure's pixels
/// whose screen-door value lies in [lo, hi): 0 draws them all. See inst.wgsl.
pub fn screen_door(lo: f32, hi: f32) -> f32 {
    let (lo, hi) = (lo.clamp(0.0, 1.0), hi.clamp(0.0, 1.0));
    if lo <= 0.002 && hi >= 0.998 {
        0.0
    } else {
        1.0 + (lo * 255.0).round() + hi * 0.998
    }
}

#[allow(dead_code)]
pub fn lod(d2: f64) -> Lod {
    if d2 <= FAR_LOD * FAR_LOD {
        Lod::Near
    } else if d2 <= DRAW_FAR * DRAW_FAR {
        Lod::Far
    } else {
        Lod::Hidden
    }
}

/// The far model's id for a pedestrian's style.
pub fn far_mesh(style: u8) -> u32 {
    MESH_BASE + style as u32 % FAR_MESHES as u32
}

/// Append one far-model instance. `root` is in the planet frame, `rel` the
/// camera-relative feet position; `lying` tips the body down as the near rig
/// does, so a corpse does not stand up at 60 m.
pub fn far_instance(root: DVec3, cam: DVec3, yaw: f64, style: u8, scale: f32, lying: f32, out: &mut Vec<(u32, Inst)>) {
    if !root.is_finite() || !cam.is_finite() || !yaw.is_finite() {
        return;
    }
    let up = root.normalize();
    let (east, north, _) = geo::enu(root);
    let fwd = east * yaw.sin() + north * yaw.cos();
    let right = up.cross(fwd).normalize_or_zero();
    if right.length_squared() < 0.5 {
        return;
    }
    let k = lying.clamp(0.0, 1.0) as f64;
    let body_up = (up * (1.0 - k) + fwd * k).normalize_or_zero();
    let body_fwd = (fwd * (1.0 - k) - up * k).normalize_or_zero();
    let m = Mat4::from_cols(right.as_vec3().extend(0.0), body_up.as_vec3().extend(0.0), body_fwd.as_vec3().extend(0.0), (root - cam).as_vec3().extend(1.0)) * Mat4::from_scale(Vec3::splat(scale));
    let c = m.to_cols_array_2d();
    let rows = [[c[0][0], c[1][0], c[2][0], c[3][0]], [c[0][1], c[1][1], c[2][1], c[3][1]], [c[0][2], c[1][2], c[2][2], c[3][2]]];
    out.push((far_mesh(style), Inst { m: rows, tint: [0.0; 4], ext: [0.0, 1.0, 0.0, 2.0] }));
}

/// A deterministic headless check of navigation, crossings, avoidance, a
/// vehicle impact, gunfire and the wanted hook. This is the `--crowd-check`
/// run: no window, no network and no GPU.
pub fn self_check() -> Result<(), String> {
    use crate::sources::{RC_MINOR, RC_PRIMARY};
    let n = 6;
    let mut paths = Vec::new();
    let mut cum = vec![0.0f32; n + 1];
    let mut pts = Vec::new();
    for k in 0..=n {
        let x = 100.0 + k as f32 * 200.0;
        pts.push([x, 500.0]);
        cum[k] = k as f32 * 200.0;
    }
    let path_pts: Vec<Vec3> = pts.iter().map(|p| Vec3::new(p[0], 0.0, p[1])).collect();
    let alt = vec![0.0; n + 1];
    paths.push(Path {
        pts: path_pts.clone(),
        cum: cum.clone(),
        len: n as f32 * 200.0,
        class: RC_PRIMARY,
        oneway: false,
        lanes: 2,
        lane_w: 3.0,
        park_off: 0.0,
        speed: 12.0,
        hidden: false,
        drive_half: 5.0,
        walk: true,
        bridge: false,
        local: pts.clone(),
        alt: alt.clone(),
        nodes: [0, 1],
        edge: [0, 0],
        junctions: Vec::new(),
        keep_clear: vec![(400.0, 8.5), (600.0, 8.5)],
        lift: Vec::new(),
    });
    // A crossing footpath through the middle of the street.
    paths.push(Path {
        pts: vec![Vec3::new(500.0, 0.0, 350.0), Vec3::new(500.0, 0.0, 700.0)],
        cum: vec![0.0, 350.0],
        len: 350.0,
        class: RC_MINOR,
        oneway: false,
        lanes: 1,
        lane_w: 3.0,
        park_off: 0.0,
        speed: 6.0,
        hidden: false,
        drive_half: 3.0,
        walk: true,
        bridge: false,
        local: vec![[500.0, 350.0], [500.0, 700.0]],
        alt: vec![0.0, 0.0],
        nodes: [2, 3],
        edge: [0, 0],
        junctions: Vec::new(),
        keep_clear: Vec::new(),
        lift: Vec::new(),
    });
    let net = RoadNet { paths, ..Default::default() };
    let mut peds = spawn(&net, 7);
    if peds.len() < 100 {
        return Err(format!("only {} pedestrians on a busy synthetic street", peds.len()));
    }
    let up = Vec3::new(0.0, 1.0, 0.0);
    let mut events = Vec::new();
    let dt = 1.0f32 / 30.0;
    let mut deaths = 0u32;
    let mut crossing_peds: Vec<u32> = Vec::new();
    let mut max_alive = 0usize;
    let start = std::time::Instant::now();
    let mut cars = Vec::new();
    let player = Player { pos: Vec3::new(620.0, 0.0, 500.0), vel: Vec3::new(18.0, 0.0, 0.0), half: [0.95, 2.4], dir: Vec3::X, on_foot: false };
    for tick in 0..600u32 {
        let pos = player.pos + player.vel * dt * tick as f32;
        let pl = Player { pos, ..player };
        let ev = step(&net, &mut peds, dt, up, &cars, &[], Some(pl), &[], tick, pos);
        for e in &ev {
            if let Event::Died { .. } = e {
                deaths += 1;
            }
        }
        for p in peds.iter() {
            if p.cross.is_some() && !crossing_peds.contains(&p.seed) {
                crossing_peds.push(p.seed);
            }
        }
        events.extend(ev);
        max_alive = max_alive.max(peds.iter().filter(|p| p.state != State::Dead).count());
        if tick == 40 {
            cars.push(cars::placed(0, 520.0, 12.0, 0, [0.4, 0.1, 0.1]));
        }
        if tick == 60 {
            let alarm = Alarm { pos: Vec3::new(520.0, 0.0, 500.0), kind: AlarmKind::Gunfire, strength: 1.0 };
            events.extend(step(&net, &mut peds, dt, up, &cars, &[], Some(pl), &[alarm], tick, pos));
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    let dead = peds.iter().filter(|p| p.state == State::Dead).count();
    let flee = peds.iter().filter(|p| p.state == State::Flee).count();
    let mut insts = Vec::new();
    for p in peds.iter().take(200) {
        let q = pose(&net, p, up).ok_or("a pedestrian has no pose")?;
        far_instance(DVec3::Y, DVec3::ZERO, q.yaw, q.style, q.scale, q.lying, &mut insts);
    }
    let witnesses = events.iter().filter(|e| matches!(e, Event::Witness { .. })).count();
    let district = District::Downtown;
    println!("crowd-check: {} pedestrians on a synthetic {} street", peds.len(), district.name());
    println!("crowd-check: 600 ticks in {:.1} ms ({:.3} ms/tick), {} near/far instances", elapsed * 1000.0, elapsed * 1000.0 / 600.0, insts.len());
    println!("crowd-check: {max_alive} alive at peak, {dead} dead, {flee} still fleeing, {} crossing, {witnesses} witness reports, {deaths} deaths", crossing_peds.len());    if dead == 0 || witnesses == 0 {
        return Err("the crowd did not react to the car and gunfire".into());
    }
    if elapsed / 600.0 > 0.020 {
        return Err(format!("crowd step over the 20 ms frame budget: {:.3} ms/tick", elapsed * 1000.0 / 600.0));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::{RC_MINOR, RC_PRIMARY};

    fn straight(len: f32, walk: bool) -> Path {
        Path {
            pts: vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(len, 0.0, 0.0)],
            cum: vec![0.0, len],
            len,
            class: RC_PRIMARY,
            oneway: false,
            lanes: 2,
            lane_w: 3.0,
            park_off: 0.0,
            speed: 10.0,
            hidden: false,
            drive_half: 5.0,
            walk,
            bridge: false,
            local: vec![[0.0, 0.0], [len, 0.0]],
            alt: vec![0.0, 0.0],
            nodes: [0, 0],
            edge: [0, 0],
            junctions: Vec::new(),
            keep_clear: Vec::new(),
            lift: Vec::new(),
        }
    }

    fn net(paths: Vec<Path>) -> RoadNet {
        RoadNet { paths, ..Default::default() }
    }

    fn up() -> Vec3 {
        Vec3::Y
    }

    fn placed(path: u32, s: f32, fwd: bool, side: i8, walk: bool) -> Ped {
        Ped {
            path,
            walk,
            s,
            fwd,
            side,
            off: side as f32 * 5.95,
            state: State::Walk,
            speed: 1.3,
            phase: 0.0,
            seed: 3,
            style: 0,
            scale: 1.0,
            rank: 0.0,
            health: 100.0,
            cause: Cause::Unknown,
            t: 0.0,
            chatter: 100.0,
            cross_cd: 0.0,
            cross: None,
            push: Vec3::ZERO,
            push_v: Vec3::ZERO,
            step_i: 0,
            face: None,
            called: false,
            tumble: None,
            shown: true,
        }
    }

    #[test]
    fn a_shot_hits_the_first_person_on_its_line_and_a_blast_hurts_those_near() {
        let n = net(vec![straight(300.0, true)]);
        let mut peds = vec![placed(0, 100.0, true, 1, false), placed(0, 110.0, true, 1, false), placed(0, 200.0, true, 1, false)];
        let a = pose(&n, &peds[0], up()).unwrap().pos;
        let b = pose(&n, &peds[1], up()).unwrap().pos;
        let along = (b - a).normalize();
        // From 20 m back along the pavement, at chest height: the nearer one.
        let from = a - along * 20.0 + up() * 1.2;
        let (t, i) = ray(&n, &peds, from, along, 100.0, up()).expect("someone is hit");
        assert_eq!(i, 0);
        assert!((t - 19.72).abs() < 0.05, "the body's surface, 0.28 m short of its middle: {t}");
        // Over their heads, or short of them, nobody.
        assert!(ray(&n, &peds, from + up() * 1.0, along, 100.0, up()).is_none());
        assert!(ray(&n, &peds, from, along, 15.0, up()).is_none());
        // Three rifle rounds kill, through the crowd's own damage path, and
        // the player is seen doing it.
        let mut ev = Vec::new();
        for _ in 0..3 {
            shoot(&n, &mut peds, 0, crate::arms::RIFLE.damage, from, up(), &mut ev);
        }
        assert_eq!(peds[0].state, State::Dead);
        assert!(ev.iter().any(|e| matches!(e, Event::Died { by_player: true, cause: Cause::Weapon, .. })));
        assert!(ev.iter().any(|e| matches!(e, Event::Witness { by_player: true, .. })));
        // The dead are passed over: the next shot finds the one behind.
        assert_eq!(ray(&n, &peds, from, along, 100.0, up()).map(|h| h.1), Some(1));
        // A rocket going off beside the second kills it; the one 90 m on is untouched.
        let mut ev = Vec::new();
        let killed = blast(&n, &mut peds, b + up() * 0.5, crate::arms::BLAST_RADIUS as f32, true, up(), &|d| crate::arms::blast_damage(d as f64, 1.0, crate::arms::BLAST_RADIUS), &mut ev);
        assert_eq!(killed, 1);
        assert_eq!(peds[1].state, State::Dead);
        assert_eq!(peds[2].health, 100.0);
        assert!(ev.iter().any(|e| matches!(e, Event::Witness { by_player: true, .. })));
    }

    #[test]
    fn a_sidewalk_walker_stays_between_kerb_and_wall() {
        let n = net(vec![straight(300.0, true)]);
        let mut p = placed(0, 100.0, true, 1, false);
        let mut peds = vec![p.clone()];
        for tick in 0..600 {
            step(&n, &mut peds, 1.0 / 30.0, up(), &[], &[], None, &[], tick, Vec3::new(150.0, 0.0, 0.0));
            p = peds[0].clone();
            let q = pose(&n, &p, up()).unwrap();
            let lateral = (q.pos - Vec3::new(q.pos.x, 0.0, 0.0)).length();
            assert!(lateral <= 5.0 + SIDEWALK_W + 1e-3, "off the pavement: {lateral:.2} m from the centreline");
            assert!(lateral >= 5.0 - 1e-3, "walking in the road: {lateral:.2} m from the centreline");
        }
    }

    #[test]
    fn crossings_only_happen_at_the_painted_crossing() {
        let mut p = straight(400.0, true);
        // A junction whose stop line puts the zebra 2.5 m out from its edge.
        p.keep_clear = vec![(200.0, 8.5)];
        let n = net(vec![p]);
        let mut peds: Vec<Ped> = (0..40)
            .map(|k| {
                let mut q = placed(0, 100.0 + k as f32 * 4.0, true, if k % 2 == 0 { 1 } else { -1 }, false);
                q.seed = k + 1;
                q
            })
            .collect();
        let mut crossed = 0;
        for tick in 0..2400 {
            step(&n, &mut peds, 1.0 / 30.0, up(), &[], &[], None, &[], tick, Vec3::new(200.0, 0.0, 0.0));
            for q in &peds {
                assert!(q.s > 0.0 && q.s < 400.0, "walked off the path at {:.2}", q.s);
                if q.cross.is_some() {
                    crossed += 1;
                    assert!(q.s > 190.0 && q.s < 210.0, "crossed away from the zebra: at {:.1} m", q.s);
                } else {
                    assert!(q.off.abs() > 4.9, "left the pavement without crossing: off {:.2} m", q.off);
                }
            }
        }
        assert!(crossed > 0, "nobody crossed at the painted crossing (s range {:.1}..{:.1}, crossings {:?})", peds.iter().map(|p| p.s).fold(f32::MAX, f32::min), peds.iter().map(|p| p.s).fold(f32::MIN, f32::max), crossings(&n.paths[0]));
    }

    #[test]
    fn a_crowd_does_not_jitter_or_overlap() {
        let n = net(vec![straight(500.0, true)]);
        let mut peds = spawn(&n, 9);
        assert!(peds.len() > 20, "a usable crowd: {}", peds.len());
        for tick in 0..600 {
            step(&n, &mut peds, 1.0 / 30.0, up(), &[], &[], None, &[], tick, Vec3::new(250.0, 0.0, 0.0));
        }
        let mut offs = Vec::new();
        for q in peds.iter().filter(|p| p.state != State::Dead) {
            let p = pose(&n, q, up()).unwrap();
            assert!(p.pos.is_finite());
            offs.push((q.seed, q.off));
        }
        // No two bodies share a spot, and the lateral line has settled.
        for a in 0..peds.len() {
            for b in a + 1..peds.len() {
                let (Some(pa), Some(pb)) = (pose(&n, &peds[a], up()), pose(&n, &peds[b], up())) else { continue };
                assert!((pa.pos - pb.pos).length() > 0.2, "bodies overlapped");
            }
        }
        let before: Vec<f32> = offs.iter().map(|o| o.1).collect();
        for tick in 600..660 {
            step(&n, &mut peds, 1.0 / 30.0, up(), &[], &[], None, &[], tick, Vec3::new(250.0, 0.0, 0.0));
        }
        let after: Vec<f32> = peds.iter().filter(|p| p.state != State::Dead).map(|p| p.off).collect();
        let mut moved = 0.0;
        for (a, b) in before.iter().zip(&after) {
            moved += (a - b).abs();
        }
        assert!((moved / after.len().max(1) as f32) < 0.25, "the crowd is still shuffling on the spot: {:.3} m/body", moved / after.len().max(1) as f32);
    }

    #[test]
    fn gunfire_scares_and_calls_for_help() {
        let n = net(vec![straight(300.0, true)]);
        let mut peds: Vec<Ped> = (0..30)
            .map(|k| {
                let mut p = placed(0, 70.0 + k as f32 * 4.0, k % 2 == 0, 1, false);
                p.seed = k;
                p
            })
            .collect();
        let alarm = Alarm { pos: Vec3::new(120.0, 0.0, 0.0), kind: AlarmKind::Gunfire, strength: 1.0 };
        let ev = step(&n, &mut peds, 1.0 / 30.0, up(), &[], &[], None, &[alarm], 1, Vec3::new(120.0, 0.0, 0.0));
        assert!(peds.iter().any(|p| p.state == State::Flee || p.state == State::Help), "nobody reacted to the shot");
        assert!(ev.iter().any(|e| matches!(e, Event::Voice { kind: Voice::Scream, .. } | Event::Voice { kind: Voice::Call, .. })), "nobody screamed or called: {ev:?}");
    }

    #[test]
    fn a_speeding_car_hits_and_can_kill_and_keys_the_wanted_hook() {
        let n = net(vec![straight(300.0, true)]);
        let mut peds: Vec<Ped> = (0..16)
            .map(|k| {
                let mut p = placed(0, 100.0 + k as f32 * 1.0, true, 1, false);
                p.seed = k;
                p.off = 0.0;
                p
            })
            .collect();
        let mut car = cars::placed(0, 107.0, 22.0, 0, [0.5; 3]);
        car.v = 22.0;
        let ev = step(&n, &mut peds, 1.0 / 30.0, up(), &[car], &[], None, &[], 1, Vec3::new(100.0, 0.0, 0.0));
        assert!(ev.iter().any(|e| matches!(e, Event::Impact { cause: Cause::Vehicle, .. } | Event::Died { cause: Cause::Vehicle, .. })), "the car did not hit anyone: {ev:?}");
        assert!(ev.iter().any(|e| matches!(e, Event::Witness { by_player: false, .. })), "a witness report is missing");
    }

    /// Run one person on their own for `secs`, with nothing else about.
    fn alone(n: &RoadNet, peds: &mut Vec<Ped>, secs: f32, mut each: impl FnMut(&Ped)) {
        for k in 0..(secs * 60.0) as u32 {
            step(n, peds, 1.0 / 60.0, up(), &[], &[], None, &[], k, Vec3::ZERO);
            if let Some(p) = peds.first() {
                each(p);
            }
        }
    }

    /// A car at town speed throws the person it hits: up into the air and
    /// some metres on in the car's direction, turning over, then sliding to a
    /// stop and lying flat, rather than tipping over stiffly on the spot.
    #[test]
    fn a_car_throws_a_body_that_flies_tumbles_and_lies_still() {
        let n = net(vec![straight(300.0, true)]);
        for (speed, health) in [(14.0f32, 400.0f32), (14.0, 100.0), (22.0, 100.0), (7.0, 400.0)] {
            let mut peds = vec![placed(0, 100.0, true, 1, false)];
            peds[0].off = 0.0;
            peds[0].health = health;
            let mut car = cars::placed(0, 97.6, speed, 0, [0.5; 3]);
            car.v = speed;
            step(&n, &mut peds, 1.0 / 60.0, up(), &[car], &[], None, &[], 1, Vec3::ZERO);
            assert!(peds[0].tumble.is_some(), "{speed} m/s: the body was not thrown");
            let start = pose(&n, &peds[0], up()).unwrap().pos;
            let (mut high, mut turned, mut lay, mut rest_at) = (0.0f32, 0.0f32, 0.0f32, None);
            alone(&n, &mut peds, 6.0, |p| {
                let q = pose(&n, p, up()).expect("a pose");
                assert!(q.pos.is_finite() && q.lift >= 0.0 && q.lift.is_finite());
                high = high.max(q.lift);
                turned = turned.max(q.struck.map_or(0.0, |k| k.spin.abs()));
                if p.tumble.is_some_and(|tb| tb.still()) && rest_at.is_none() {
                    rest_at = Some(q.pos);
                    lay = q.lying;
                }
            });
            let p = &peds[0];
            let q = pose(&n, p, up()).unwrap();
            let thrown = (rest_at.expect("it came to rest") - start).dot(Vec3::X);
            if speed > 10.0 {
                assert!(high > 0.4, "{speed} m/s: it barely left the ground ({high:.2} m)");
                assert!(thrown > 6.0 && thrown < THROW_MAX + 0.1, "{speed} m/s: thrown {thrown:.1} m");
            } else {
                assert!(thrown > 1.0 && thrown < 8.0, "{speed} m/s: thrown {thrown:.1} m");
            }
            assert!(turned > 1.2, "{speed} m/s: it never went over ({turned:.2} rad)");
            assert!(lay > 0.95, "{speed} m/s: drawn lying once still: {lay:.2}");
            if p.state == State::Dead {
                let tb = p.tumble.expect("the dead keep their fall");
                assert!((tb.spin.sin().abs() - 1.0).abs() < 0.01, "{speed} m/s: lies flat: spin {:.2}", tb.spin);
                assert!(q.lying > 0.95);
            } else {
                assert!(matches!(p.state, State::Down | State::Walk | State::Run | State::Flee | State::Idle), "{speed} m/s: {:?}", p.state);
            }
        }
    }

    /// Someone knocked down but not killed lies a moment, gets up through a
    /// crouch, and walks back onto their pavement line.
    #[test]
    fn a_person_knocked_down_gets_up_and_walks_back_to_the_pavement() {
        let n = net(vec![straight(300.0, true)]);
        let mut peds = vec![placed(0, 100.0, true, 1, false)];
        let me = pose(&n, &peds[0], up()).unwrap().pos;
        let mut ev = Vec::new();
        hurt(&mut peds[0], 60.0, Cause::Weapon, me - Vec3::X * 10.0, true, &mut ev, me, 6.0, up(), Vec3::ZERO);
        assert_eq!(peds[0].state, State::Hit);
        let (mut was_down, mut crouched, mut stood) = (false, false, false);
        alone(&n, &mut peds, 16.0, |p| {
            was_down |= p.state == State::Down;
            if let Some(k) = pose(&n, p, up()).unwrap().struck {
                crouched |= k.crouch > 0.9;
                stood |= k.stand > 0.99 && k.spin.abs() < 0.01;
            }
        });
        assert!(was_down && crouched && stood, "down {was_down}, crouched {crouched}, stood {stood}");
        let p = &peds[0];
        assert!(p.state.moving() || p.state == State::Idle, "back on their feet: {:?}", p.state);
        assert!(p.tumble.is_none());
        assert!(p.push.length() < 0.05, "walked back to the pavement: {:.2} m off", p.push.length());
    }

    /// Knocked down halfway over a zebra, the body stays where it fell: the
    /// crossing does not snap it back to the kerb.
    #[test]
    fn a_body_hit_on_a_crossing_does_not_jump_to_the_kerb() {
        let n = net(vec![straight(300.0, true)]);
        let mut peds = vec![placed(0, 100.0, true, 1, false)];
        peds[0].cross = Some(Crossing { from: 1, to: -1, t: 0.5, dur: 6.0 });
        let before = pose(&n, &peds[0], up()).unwrap().pos;
        let mut ev = Vec::new();
        hurt(&mut peds[0], 200.0, Cause::Weapon, before - Vec3::Z * 10.0, true, &mut ev, before, 6.0, up(), Vec3::ZERO);
        alone(&n, &mut peds, 1.0 / 60.0, |_| {});
        let after = pose(&n, &peds[0], up()).unwrap().pos;
        assert!((after - before).length() < 0.2, "the body jumped {:.2} m", (after - before).length());
    }

    #[test]
    fn the_weapon_hook_wounds_or_kills_in_front_of_the_shot() {
        let n = net(vec![straight(200.0, true)]);
        let mut peds = vec![placed(0, 80.0, true, 1, false), placed(0, 120.0, true, 1, false)];
        let (pos, dead) = weapon_hit(&n, &mut peds, Vec3::new(50.0, 0.0, 5.95), Vec3::X, 80.0, 80.0, up()).expect("a target ahead");
        assert!(pos.x > 50.0);
        assert!(dead || peds[0].health < 100.0);
        assert!(peds[0].state == State::Hit || peds[0].state == State::Dead);
    }

    #[test]
    fn police_make_people_stop_and_watch() {
        let n = net(vec![straight(300.0, true)]);
        let mut peds = vec![placed(0, 100.0, true, 1, false), placed(0, 110.0, false, 1, false)];
        let alarm = Alarm { pos: Vec3::new(105.0, 0.0, 0.0), kind: AlarmKind::Police, strength: 1.0 };
        step(&n, &mut peds, 1.0 / 30.0, up(), &[], &[], None, &[alarm], 1, Vec3::new(105.0, 0.0, 0.0));
        assert!(peds.iter().all(|p| p.state == State::Watch), "the police presence is watched: {:?}", peds.iter().map(|p| p.state).collect::<Vec<_>>());
        for tick in 2..400 {
            step(&n, &mut peds, 1.0 / 30.0, up(), &[], &[], None, &[], tick, Vec3::new(105.0, 0.0, 0.0));
        }
        assert!(peds.iter().all(|p| p.state == State::Walk), "they get on with their day after a few seconds");
    }

    #[test]
    fn walkers_turn_at_a_connected_node() {
        let mut a = straight(120.0, true);
        let mut b = straight(120.0, true);
        a.nodes = [1, 2];
        b.nodes = [2, 3];
        let n = RoadNet { paths: vec![a, b], ped_nodes: [(2, vec![crate::roads::PedLink { path: 0, walk: false, at: 120.0, end: 1 }, crate::roads::PedLink { path: 1, walk: false, at: 0.0, end: 0 }])].into_iter().collect(), ..Default::default() };
        let mut peds = vec![placed(0, 118.0, true, 1, false)];
        for tick in 0..600 {
            step(&n, &mut peds, 1.0 / 30.0, up(), &[], &[], None, &[], tick, Vec3::new(100.0, 0.0, 0.0));
            assert!(peds[0].s.is_finite());
        }
        assert_eq!(peds[0].path, 1, "it stayed on the first street instead of turning");
    }

    /// A straight path from `a` to `b` (tile frame, y up).
    fn between(a: Vec3, b: Vec3, walk: bool) -> Path {
        let len = (b - a).length();
        let mut p = straight(len, walk);
        p.pts = vec![a, b];
        p.local = vec![[a.x, a.z], [b.x, b.z]];
        p
    }

    #[test]
    fn nobody_jumps_at_a_junction_a_dead_end_or_when_fleeing() {
        // An L: east along x, then a left turn north along z at the corner,
        // where it ends. Walkers on both pavements, and gunfire to make
        // some of them turn and run.
        let mut a = between(Vec3::ZERO, Vec3::new(120.0, 0.0, 0.0), false);
        let mut b = between(Vec3::new(120.0, 0.0, 0.0), Vec3::new(120.0, 0.0, 90.0), false);
        a.nodes = [1, 2];
        b.nodes = [2, 3];
        let links = vec![crate::roads::PedLink { path: 0, walk: false, at: 120.0, end: 1 }, crate::roads::PedLink { path: 1, walk: false, at: 0.0, end: 0 }];
        let n = RoadNet { paths: vec![a, b], ped_nodes: [(2, links)].into_iter().collect(), ..Default::default() };
        let mut peds: Vec<Ped> = (0..12)
            .map(|k| {
                let side = if k % 2 == 0 { 1 } else { -1 };
                let mut p = placed(k as u32 % 2, 20.0 + k as f32 * 7.0, k % 3 != 0, side, false);
                p.seed = 100 + k;
                p.speed = 1.4;
                p
            })
            .collect();
        let alarm = Alarm { pos: Vec3::new(110.0, 0.0, 30.0), kind: AlarmKind::Gunfire, strength: 1.0 };
        let dt = 1.0 / 30.0;
        let mut last: Vec<Option<Vec3>> = peds.iter().map(|p| pose(&n, p, up()).map(|q| q.pos)).collect();
        let mut turned = 0;
        for tick in 0..2400 {
            let alarms = if tick % 300 == 0 { vec![alarm] } else { Vec::new() };
            let before: Vec<(u32, bool)> = peds.iter().map(|p| (p.path, p.fwd)).collect();
            step(&n, &mut peds, dt, up(), &[], &[], None, &alarms, tick, Vec3::new(100.0, 0.0, 10.0));
            for (i, p) in peds.iter().enumerate() {
                if before[i] != (p.path, p.fwd) {
                    turned += 1;
                }
                let now = pose(&n, p, up()).map(|q| q.pos);
                if let (Some(a), Some(b)) = (last[i], now) {
                    // A sprinting body covers under 0.2 m in a frame; nobody
                    // may cross the street in one.
                    assert!((b - a).length() < 0.6, "walker {i} jumped {:.2} m at tick {tick} (path {}, fwd {})", (b - a).length(), p.path, p.fwd);
                }
                last[i] = now;
            }
        }
        assert!(turned > 5, "the walkers changed paths or turned round: {turned}");
    }

    #[test]
    fn turning_round_keeps_the_pavement() {
        let n = net(vec![straight(100.0, false)]);
        let mut p = placed(0, 50.0, true, 1, false);
        let at = pose(&n, &p, up()).unwrap().pos;
        turn_round(&mut p);
        assert!(!p.fwd);
        let now = pose(&n, &p, up()).unwrap().pos;
        assert!((now - at).length() < 1e-4, "turning round moved them {:.2} m", (now - at).length());
    }

    #[test]
    fn a_driver_escapes_from_the_door_onto_the_pavement_and_away() {
        let n = net(vec![straight(300.0, false)]);
        // The car on the carriageway at 150 m, its door 2 m off the
        // centreline; the shooter behind it, back along the road.
        let door = Vec3::new(150.0, 0.0, 2.0);
        let threat = Vec3::new(130.0, 0.0, 6.0);
        let p = escapee(&n, 0, 150.0, door, threat, 77, up()).expect("an escapee on a usable road");
        assert_eq!(p.state, State::Flee);
        assert!(p.fwd, "running away from the shooter, along +x");
        let start = pose(&n, &p, up()).unwrap().pos;
        assert!((start - door).length() < 0.05, "starts at the door: {start:?}");
        let mut peds = vec![p];
        for tick in 0..90 {
            step(&n, &mut peds, 1.0 / 30.0, up(), &[], &[], None, &[], tick, Vec3::new(150.0, 0.0, 0.0));
        }
        let end = pose(&n, &peds[0], up()).unwrap().pos;
        assert!(end.x > door.x + 6.0, "ran away along the road: {end:?}");
        assert!(end.z.abs() > door.z.abs() + 1.0, "headed for the pavement: {end:?}");
        assert!(peds[0].shown && peds[0].rank == 0.0, "never thinned away");
    }

    #[test]
    fn a_busy_street_keeps_over_a_hundred_people_and_a_small_lod_budget() {
        let mut paths = Vec::new();
        for k in 0..4 {
            let mut p = straight(700.0, true);
            p.class = if k == 0 { RC_PRIMARY } else { RC_MINOR };
            p.pts = vec![Vec3::new(k as f32 * 50.0, 0.0, 0.0), Vec3::new(k as f32 * 50.0, 0.0, 700.0)];
            p.cum = vec![0.0, 700.0];
            p.local = vec![[0.0, 0.0], [0.0, 700.0]];
            paths.push(p);
        }
        let n = net(paths);
        let peds = spawn(&n, 11);
        assert!(peds.len() > 100, "only {} people on a busy street", peds.len());
        let mut out = Vec::new();
        for p in peds.iter().take(200) {
            let q = pose(&n, p, up()).unwrap();
            match lod((q.pos.length_squared() as f64).max(1.0)) {
                Lod::Near => out.extend((0..crate::avatar::PARTS as u32).map(|k| (crate::avatar::BASE + k, Inst { m: [[0.0; 4]; 3], tint: [0.0; 4], ext: [0.0, 1.0, 0.0, 2.0] }))),
                Lod::Far => far_instance(Vec3::ZERO.as_dvec3(), Vec3::new(-10.0, 0.0, 0.0).as_dvec3(), q.yaw, q.style, q.scale, q.lying, &mut out),
                Lod::Hidden => {}
            }
        }
        assert!(out.len() < 200 * crate::avatar::PARTS, "the LOD did not thin the crowd");
        // 30 frames of a 120-person crowd, all paired: well inside a 60 Hz
        // frame's simulation share even in a debug build.
        let mut peds = peds;
        let start = std::time::Instant::now();
        for tick in 0..30 {
            step(&n, &mut peds, 1.0 / 60.0, up(), &[], &[], None, &[], tick, Vec3::new(100.0, 0.0, 100.0));
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / 30.0;
        println!("crowd budget: {} pedestrians, 30 ticks, {ms:.3} ms/tick", peds.len());
        assert!(ms < 25.0, "a busy street no longer fits the frame budget: {ms:.3} ms/tick");
        // Worst-case drawing: 120 people all inside the near LOD, each with the
        // 16-part avatar rig, for ten frames.
        let start = std::time::Instant::now();
        let mut near_insts = 0usize;
        for frame in 0..10u32 {
            for (k, p) in peds.iter().take(120).enumerate() {
                let q = pose(&n, p, up()).expect("pose");
                let rig = crate::avatar::pose(&crate::avatar::Motion { phase: q.phase, speed: q.speed, forward: q.speed, time: frame as f64 / 60.0 + k as f64, ..Default::default() });
                crate::avatar::instances_scaled(DVec3::new(0.0, 0.0, 1.0), DVec3::new(0.0, 0.0, -8.0), q.yaw, &rig, q.style, q.scale, &mut out);
                near_insts += crate::avatar::PARTS;
            }
        }
        let draw_ms = start.elapsed().as_secs_f64() * 1000.0 / 10.0;
        println!("crowd budget: 120 near avatars, {near_insts} instances in 10 frames, {draw_ms:.3} ms/frame");
        assert!(draw_ms < 25.0, "drawing 120 near pedestrians no longer fits a frame: {draw_ms:.3} ms/frame");
    }

    #[test]
    fn far_pedestrian_meshes_are_finite_and_indexed() {
        let models = far_meshes();
        assert_eq!(models.len(), FAR_MESHES);
        for (k, (v, i)) in models.iter().enumerate() {
            assert!(!v.is_empty() && !i.is_empty(), "model {k}");
            assert!(i.iter().all(|n| (*n as usize) < v.len()), "model {k}");
            assert!(v.iter().all(|p| p.pos.iter().chain(p.nrm.iter()).all(|f| f.is_finite())), "model {k}");
            let hi = v.iter().map(|p| p.pos[1]).fold(f32::MIN, f32::max);
            let lo = v.iter().map(|p| p.pos[1]).fold(f32::MAX, f32::min);
            assert!((hi - 1.70).abs() < 0.05 && lo.abs() < 0.01, "model {k} stands 1.7 m: {lo:.2}..{hi:.2}");
        }
        assert_eq!(far_mesh(0), MESH_BASE);
        assert_eq!(far_mesh(2), MESH_BASE + 2);
    }

    #[test]
    fn the_time_of_day_thins_the_crowd() {
        assert!(lod(FAR_LOD * FAR_LOD) == Lod::Near);
        assert!(lod(FAR_LOD * FAR_LOD + 1.0) == Lod::Far);
        assert!(lod(DRAW_FAR * DRAW_FAR) == Lod::Far);
        assert!(lod(DRAW_FAR * DRAW_FAR + 1.0) == Lod::Hidden);
        assert!(activity(13.0, District::Shopping) > activity(3.0, District::Shopping));
        assert!(activity(8.0, District::Residential) > activity(3.0, District::Residential));
        assert!((0.0..=1.0).contains(&activity(3.0, District::Park)));
        let p = straight(300.0, true);
        let d = district(&net(vec![p]));
        assert_eq!(d, District::Downtown);
    }
}
