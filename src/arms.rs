//! Ground weapons: the fists, the rifle and the rocket launcher the player
//! carries on foot, the rockets in flight, and the burning wrecks they leave.
//! The player always has a weapon: with nothing else in hand, the fists.
//!
//! This module is the model only: magazines, the rate of fire and reloading
//! ([`Arsenal`]), the shot's path through the world ([`cast`]), a rocket's
//! flight ([`Rocket`]) and a destroyed car's tumble ([`Wreck`]). It needs no
//! GPU, network or streamed world: everything it asks of the world goes
//! through [`ShotWorld`], which `World` implements from the same terrain and
//! building footprints the player walks on and the tests implement with flat
//! synthetic ground. `firefight.rs` turns the results into damage, particles,
//! sound and the HUD.
//!
//! Both weapons are generic and fictional, not models of a particular
//! product. The figures are game figures in the range of the real classes of
//! weapon: a 5.56 mm-class carbine fires at roughly 600-900 rounds a minute
//! from a 30-round magazine; a shoulder-fired rocket leaves the tube at about
//! 80-120 m/s (a WWII bazooka about 80, an RPG-7 about 115 before its
//! sustainer) and has an effective range of a few hundred metres.
//!
//! Ground weapons are always available on foot and do not depend on the
//! arcade setting; aircraft ordnance stays in `weapons.rs`, behind it.

use crate::geo::{self, TileId};
use crate::render::MeshVertex;
use glam::{DQuat, DVec3, Vec3};
use std::sync::OnceLock;

/// What the player has in hand. There is always something: the fists.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum Weapon {
    #[default]
    Fists,
    Rifle,
    Bazooka,
}

impl Weapon {
    pub const ALL: [Weapon; 3] = [Weapon::Fists, Weapon::Rifle, Weapon::Bazooka];

    pub fn index(self) -> usize {
        match self {
            Weapon::Fists => 0,
            Weapon::Rifle => 1,
            Weapon::Bazooka => 2,
        }
    }

    /// The name in the save file. (The fists keep the name the bare hands
    /// had before they could punch, so saves stay readable both ways.)
    pub fn code(self) -> &'static str {
        match self {
            Weapon::Fists => "unarmed",
            Weapon::Rifle => "rifle",
            Weapon::Bazooka => "bazooka",
        }
    }

    pub fn parse(s: &str) -> Option<Weapon> {
        if s == "fists" {
            return Some(Weapon::Fists);
        }
        Weapon::ALL.into_iter().find(|w| w.code() == s)
    }

    /// The next one in the cycle: fists, rifle, rocket launcher, fists.
    pub fn next(self) -> Weapon {
        Weapon::ALL[(self.index() + 1) % Weapon::ALL.len()]
    }

    pub fn prev(self) -> Weapon {
        Weapon::ALL[(self.index() + Weapon::ALL.len() - 1) % Weapon::ALL.len()]
    }

    pub fn spec(self) -> Option<&'static Spec> {
        match self {
            Weapon::Fists => None,
            Weapon::Rifle => Some(&RIFLE),
            Weapon::Bazooka => Some(&BAZOOKA),
        }
    }
}

/// How a weapon handles.
#[derive(Debug)]
pub struct Spec {
    /// Rounds in a full magazine (or tube).
    pub mag: u32,
    /// The most spare rounds carried, and what a fresh start carries.
    pub reserve_max: u32,
    pub reserve_start: u32,
    /// Seconds between shots.
    pub interval: f64,
    /// Fires for as long as the trigger is held.
    pub auto: bool,
    /// Seconds to reload.
    pub reload: f64,
    /// How far a shot can reach (m).
    pub range: f64,
    /// Hit points a bullet takes from a person (rifle); the blast's
    /// strength for a rocket (1 = a standard warhead).
    pub damage: f32,
    /// Half-angle of the cone shots land in (rad): from the hip, and
    /// aimed. Sustained fire opens it up to `bloom_max` more.
    pub spread_hip: f64,
    pub spread_aim: f64,
    pub bloom: f64,
    pub bloom_max: f64,
    /// How far each shot kicks the view up (rad).
    pub recoil: f64,
}

/// A generic 5.56 mm-class carbine: 30 rounds, about 650 rounds a minute.
pub const RIFLE: Spec = Spec {
    mag: 30,
    reserve_max: 300,
    reserve_start: 180,
    interval: 60.0 / 650.0,
    auto: true,
    reload: 2.3,
    range: 420.0,
    damage: 38.0,
    spread_hip: 0.028,
    spread_aim: 0.006,
    bloom: 0.004,
    bloom_max: 0.03,
    recoil: 0.010,
};

/// A generic reloadable shoulder-fired rocket launcher: one rocket in the tube.
pub const BAZOOKA: Spec = Spec {
    mag: 1,
    reserve_max: 20,
    reserve_start: 9,
    interval: 0.9,
    auto: false,
    reload: 2.6,
    range: ROCKET_SPEED * ROCKET_LIFE,
    damage: 1.0,
    spread_hip: 0.012,
    spread_aim: 0.003,
    bloom: 0.0,
    bloom_max: 0.0,
    recoil: 0.06,
};

/// The fists: a jab every `PUNCH_INTERVAL` seconds while fire is held, with
/// `PUNCH_REACH` metres of reach from the chest. A jab takes `PUNCH_DAMAGE`
/// hit points from a person (five put someone down for good) and
/// `PUNCH_CAR` from a car, which is mostly for the noise.
pub const PUNCH_INTERVAL: f64 = 0.42;
pub const PUNCH_REACH: f64 = 1.35;
pub const PUNCH_DAMAGE: f32 = 22.0;
pub const PUNCH_CAR: f32 = 0.5;

/// The rocket's speed off the launcher (m/s) and how long it flies before it
/// self-destructs (s).
pub const ROCKET_SPEED: f64 = 95.0;
pub const ROCKET_LIFE: f64 = 4.6;
/// The rocket's motor holds most of its weight up: it drops at this much of g.
pub const ROCKET_DROP: f64 = 0.35;
/// The blast: the radius it hurts people and cars in (m), the radius that is
/// always fatal for a person in the open, and the energy it puts into a
/// building it goes off against (J). A few kilograms of explosive: it blows a
/// shed apart, breaks out part of a house and holes anything bigger (see
/// `destruct::resistance`).
pub const BLAST_RADIUS: f64 = 9.0;
pub const BLAST_KILL: f64 = 3.0;
pub const BLAST_ENERGY: f64 = 4.0e6;
/// The crater a rocket leaves in open ground (m).
pub const BLAST_CRATER: f32 = 1.6;
/// A car's hit points against weapons: rifle hits take `CAR_BULLET` each, and
/// once it is down to nothing it catches fire and goes up after `CAR_FUSE`
/// seconds. A rocket, or a burning car next to it, sets it off at once.
pub const CAR_HEALTH: f32 = 100.0;
pub const CAR_BULLET: f32 = 7.0;
pub const CAR_FUSE: (f64, f64) = (3.5, 6.0);
/// A damaged car smokes below this much health.
pub const CAR_SMOKE: f32 = 55.0;
/// A wreck burns this long after going up (s), and is cleared after `WRECK_LIFE`.
pub const WRECK_BURN: f64 = 28.0;
pub const WRECK_LIFE: f64 = 150.0;
/// The most wrecks kept: the oldest go first.
pub const MAX_WRECKS: usize = 24;
/// A car's blast: a little weaker than a rocket's, but bigger and hotter.
pub const CAR_BLAST: f32 = 0.85;

/// Something the player's weapons did this step.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ArmsEvent {
    /// A round left the barrel, or a rocket the tube.
    Fired(Weapon),
    /// The trigger was pulled on an empty weapon with nothing left to load.
    Dry(Weapon),
    ReloadStart(Weapon),
    ReloadDone(Weapon),
}

/// What the player carries: the weapon in hand, each weapon's magazine and
/// spare rounds, and the trigger's timing.
#[derive(Clone, Debug, PartialEq)]
pub struct Arsenal {
    pub current: Weapon,
    pub mag: [u32; 3],
    pub reserve: [u32; 3],
    /// Seconds until the next shot can go.
    cooldown: f64,
    /// Seconds left of a reload in progress (0: not reloading).
    pub reload_left: f64,
    /// The trigger was held on the previous step (for single shots).
    held: bool,
    /// How far sustained fire has opened the cone (rad).
    pub bloom: f64,
    /// Seconds since the last shot.
    pub since_shot: f64,
}

impl Default for Arsenal {
    fn default() -> Self {
        Self::new()
    }
}

impl Arsenal {
    /// A fresh start: both weapons loaded, the starting spare rounds, fists.
    pub fn new() -> Self {
        Self {
            current: Weapon::Fists,
            mag: [0, RIFLE.mag, BAZOOKA.mag],
            reserve: [0, RIFLE.reserve_start, BAZOOKA.reserve_start],
            cooldown: 0.0,
            reload_left: 0.0,
            held: false,
            bloom: 0.0,
            since_shot: 99.0,
        }
    }

    /// From a save: clamped to what each weapon holds.
    pub fn restored(current: Weapon, mag: [u32; 3], reserve: [u32; 3]) -> Self {
        let mut a = Self::new();
        for w in [Weapon::Rifle, Weapon::Bazooka] {
            let s = w.spec().unwrap();
            a.mag[w.index()] = mag[w.index()].min(s.mag);
            a.reserve[w.index()] = reserve[w.index()].min(s.reserve_max);
        }
        a.current = current;
        a
    }

    /// A firearm in hand (not the fists): rounds, reloads and the crosshair.
    pub fn armed(&self) -> bool {
        self.current != Weapon::Fists
    }

    pub fn reloading(&self) -> bool {
        self.reload_left > 0.0
    }

    /// Rounds in hand and spare, for the HUD.
    pub fn ammo(&self) -> (u32, u32) {
        let i = self.current.index();
        (self.mag[i], self.reserve[i])
    }

    /// Take a weapon in hand. A reload in progress is abandoned.
    pub fn select(&mut self, w: Weapon) -> bool {
        if w == self.current {
            return false;
        }
        // (a jab's recovery does not hold up drawing a firearm)
        let from_fists = self.current == Weapon::Fists;
        self.current = w;
        self.reload_left = 0.0;
        self.cooldown = if from_fists { 0.25 } else { self.cooldown.max(0.25) };
        self.bloom = 0.0;
        true
    }

    pub fn cycle(&mut self, forward: bool) -> Weapon {
        let w = if forward { self.current.next() } else { self.current.prev() };
        self.select(w);
        w
    }

    /// Start a reload, if the weapon is not full and there is something to load.
    pub fn reload(&mut self, events: &mut Vec<ArmsEvent>) -> bool {
        let Some(s) = self.current.spec() else { return false };
        let i = self.current.index();
        if self.reloading() || self.mag[i] >= s.mag || self.reserve[i] == 0 {
            return false;
        }
        self.reload_left = s.reload;
        events.push(ArmsEvent::ReloadStart(self.current));
        true
    }

    /// The cone shots land in now (rad).
    pub fn spread(&self, aiming: bool) -> f64 {
        let Some(s) = self.current.spec() else { return 0.0 };
        (if aiming { s.spread_aim } else { s.spread_hip }) + self.bloom
    }

    /// Advance the trigger and the reload by `dt`. Returns how many rounds
    /// were fired this step (each also reported as [`ArmsEvent::Fired`]).
    pub fn step(&mut self, dt: f64, trigger: bool, events: &mut Vec<ArmsEvent>) -> u32 {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.25) } else { 0.0 };
        let edge = trigger && !self.held;
        self.held = trigger;
        self.since_shot += dt;
        self.cooldown -= dt;
        let Some(s) = self.current.spec() else {
            // The fists: a jab on the press, then one each interval while held.
            if self.current == Weapon::Fists && trigger && self.cooldown <= 0.0 {
                self.cooldown = PUNCH_INTERVAL;
                self.since_shot = 0.0;
                events.push(ArmsEvent::Fired(Weapon::Fists));
                return 1;
            }
            self.cooldown = self.cooldown.max(0.0);
            return 0;
        };
        let i = self.current.index();
        self.bloom = (self.bloom - dt * s.bloom_max * 2.5).max(0.0);
        if self.reload_left > 0.0 {
            self.reload_left -= dt;
            if self.reload_left <= 0.0 {
                self.reload_left = 0.0;
                let take = (s.mag - self.mag[i]).min(self.reserve[i]);
                self.mag[i] += take;
                self.reserve[i] -= take;
                events.push(ArmsEvent::ReloadDone(self.current));
            }
            self.cooldown = self.cooldown.max(0.0);
            return 0;
        }
        let mut shots = 0;
        if trigger && (s.auto || edge) {
            if self.mag[i] == 0 {
                if edge {
                    if self.reserve[i] > 0 {
                        self.reload(events);
                    } else {
                        events.push(ArmsEvent::Dry(self.current));
                    }
                }
            } else {
                // A short frame can let more than one round go at a high rate.
                while self.cooldown <= 0.0 && self.mag[i] > 0 && shots < 4 {
                    self.mag[i] -= 1;
                    self.cooldown += s.interval;
                    shots += 1;
                    self.bloom = (self.bloom + s.bloom).min(s.bloom_max);
                    self.since_shot = 0.0;
                    events.push(ArmsEvent::Fired(self.current));
                    if !s.auto {
                        break;
                    }
                }
                // The last round out starts the reload by itself.
                if self.mag[i] == 0 && self.reserve[i] > 0 {
                    self.reload_left = s.reload;
                    events.push(ArmsEvent::ReloadStart(self.current));
                }
            }
        }
        if !trigger || shots == 0 {
            self.cooldown = self.cooldown.max(0.0);
        }
        shots
    }
}

/// A shot's direction inside a cone of half-angle `spread` around `dir`,
/// from two uniform numbers in 0..1 (the cone is filled, denser at its centre).
pub fn scatter(dir: DVec3, spread: f64, u: f64, v: f64) -> DVec3 {
    let dir = dir.normalize_or_zero();
    if spread <= 0.0 || dir == DVec3::ZERO {
        return dir;
    }
    let a = dir.any_orthonormal_vector();
    let b = dir.cross(a);
    let r = spread * u.clamp(0.0, 1.0);
    let t = v * std::f64::consts::TAU;
    (dir + (a * t.cos() + b * t.sin()) * r.tan()).normalize()
}

// ------------------------------------------------------------------ the world

/// What a shot needs to know about the world.
pub trait ShotWorld {
    /// The ground's altitude under `p` (m), or none while it is still loading.
    fn ground_alt(&self, p: DVec3) -> Option<f64>;
    /// The building (or bridge deck) whose solid volume holds `p`.
    fn solid_at(&self, p: DVec3) -> Option<(TileId, usize)>;
}

/// A car as a target: an oriented box standing on the ground.
#[derive(Copy, Clone, Debug)]
pub struct CarBox {
    /// Ground-contact centre (planet frame).
    pub pos: DVec3,
    /// Bearing: radians from north, clockwise.
    pub yaw: f64,
    /// Half width and half length (m).
    pub half: [f64; 2],
    pub height: f64,
}

/// What a shot stopped on.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Struck {
    /// Nothing within range: `pos` is the end of the range.
    Nothing,
    Ground,
    Building(TileId, usize),
    /// The car at this index of the list handed in.
    Car(usize),
}

#[derive(Copy, Clone, Debug)]
pub struct Hit {
    /// Distance along the ray (m).
    pub t: f64,
    pub pos: DVec3,
    /// The surface's outward normal there (planet frame).
    pub normal: DVec3,
    pub what: Struck,
}

/// The step a shot is marched along the world in (m). A wall is found to
/// within a centimetre afterwards by halving.
const MARCH: f64 = 0.6;

/// Where a ray from `from` along `dir` first meets the ground, a building or
/// one of `cars`, within `max` metres.
pub fn cast<W: ShotWorld>(world: &W, from: DVec3, dir: DVec3, max: f64, cars: &[CarBox]) -> Hit {
    let dir = dir.normalize_or_zero();
    let end = Hit { t: max, pos: from + dir * max, normal: -dir, what: Struck::Nothing };
    if !from.is_finite() || dir == DVec3::ZERO || !(max > 0.0) {
        return end;
    }
    // The nearest car the ray goes into: the march need not go past it.
    let mut best = end;
    for (i, c) in cars.iter().enumerate() {
        if let Some((t, n)) = ray_box(from, dir, c) {
            if t < best.t {
                best = Hit { t, pos: from + dir * t, normal: n, what: Struck::Car(i) };
            }
        }
    }
    // A shot that starts inside a building (the player standing in a
    // footprint the map draws round a monument or an arcade) leaves it
    // first; one that starts below the ground's surface (under a tree crown
    // or an awning where the 3D tiles' surface is the canopy) is only
    // stopped by the ground once it has come out above it.
    let alt0 = geo::pos_to_lla(from).2;
    let own = world.solid_at(from);
    let mut ground_on = world.ground_alt(from).is_none_or(|g| alt0 > g);
    let inside = |t: f64, ground_on: bool| -> (Option<Struck>, bool) {
        let p = from + dir * t;
        if let Some(b) = world.solid_at(p).filter(|b| Some(*b) != own) {
            return (Some(Struck::Building(b.0, b.1)), false);
        }
        let alt = geo::pos_to_lla(p).2;
        match world.ground_alt(p) {
            Some(g) if alt <= g => (ground_on.then_some(Struck::Ground), false),
            Some(_) => (None, true),
            None => (None, false),
        }
    };
    let mut t0 = 0.0;
    while t0 < best.t {
        let t1 = (t0 + MARCH).min(best.t);
        let (got, above) = inside(t1, ground_on);
        if let Some(mut what) = got {
            // Halve the step down to the surface.
            let (mut a, mut b) = (t0, t1);
            for _ in 0..7 {
                let m = 0.5 * (a + b);
                match inside(m, ground_on).0 {
                    Some(w) => {
                        b = m;
                        what = w;
                    }
                    None => a = m,
                }
            }
            let p = from + dir * b;
            let up = p.normalize();
            let normal = match what {
                Struck::Ground => up,
                // A wall faces back along the shot (its plane is not kept).
                _ => {
                    let h = -dir + up * dir.dot(up);
                    if h.length_squared() > 1e-6 { h.normalize() } else { up }
                }
            };
            return Hit { t: b, pos: p, normal, what };
        }
        ground_on |= above;
        t0 = t1;
    }
    best
}

/// A ray against a car's box: the distance in and the face's normal.
pub fn ray_box(from: DVec3, dir: DVec3, c: &CarBox) -> Option<(f64, DVec3)> {
    let up = c.pos.normalize();
    let (e, n, _) = geo::enu(c.pos);
    let fwd = e * c.yaw.sin() + n * c.yaw.cos();
    let right = fwd.cross(up).normalize_or_zero();
    let centre = c.pos + up * (c.height * 0.5);
    let axes = [(right, c.half[0]), (fwd, c.half[1]), (up, c.height * 0.5)];
    let rel = from - centre;
    let (mut tmin, mut tmax) = (0.0f64, f64::INFINITY);
    let mut normal = -dir;
    for (axis, h) in axes {
        let o = rel.dot(axis);
        let d = dir.dot(axis);
        if d.abs() < 1e-9 {
            if o.abs() > h {
                return None;
            }
            continue;
        }
        let (mut ta, mut tb) = ((-h - o) / d, (h - o) / d);
        let mut nrm = -axis;
        if ta > tb {
            std::mem::swap(&mut ta, &mut tb);
            nrm = axis;
        }
        if ta > tmin {
            tmin = ta;
            normal = nrm;
        }
        tmax = tmax.min(tb);
        if tmin > tmax {
            return None;
        }
    }
    // From inside the box the shot comes straight out: that counts as a hit
    // at the muzzle, so a car cannot be shot through from within.
    Some((tmin, normal))
}

// ------------------------------------------------------------------ rockets

/// A rocket in flight.
#[derive(Clone, Debug)]
pub struct Rocket {
    pub pos: DVec3,
    pub vel: DVec3,
    pub age: f64,
}

impl Rocket {
    /// Fired from `from` along `dir`, carrying the shooter's own velocity.
    pub fn launch(from: DVec3, dir: DVec3, carrier: DVec3) -> Self {
        let carrier = if carrier.is_finite() { carrier } else { DVec3::ZERO };
        Self { pos: from, vel: dir.normalize_or_zero() * ROCKET_SPEED + carrier, age: 0.0 }
    }

    /// The nose's direction.
    pub fn dir(&self) -> DVec3 {
        self.vel.normalize_or(self.pos.normalize())
    }

    /// Fly for `dt`: returns the segment flown this step (start, end).
    pub fn advance(&mut self, dt: f64) -> (DVec3, DVec3) {
        let p0 = self.pos;
        let up = p0.normalize();
        self.vel -= up * (9.81 * ROCKET_DROP * dt);
        self.pos += self.vel * dt;
        self.age += dt;
        (p0, self.pos)
    }

    pub fn spent(&self) -> bool {
        self.age >= ROCKET_LIFE
    }
}

// ------------------------------------------------------------------ wrecks

/// A car that has been destroyed: set alight and waiting to go up, or blown
/// up, tumbling and then burning out where it landed. It is taken out of the
/// traffic (or the player's own car) and lives here until it is cleared.
#[derive(Clone, Debug)]
pub struct Wreck {
    pub model: u8,
    pub colour: [f32; 3],
    /// Ground-contact centre (planet frame).
    pub pos: DVec3,
    pub vel: DVec3,
    /// Bearing, and how far it is pitched (nose up) and rolled (right side down).
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    /// Turn rates about those three (rad/s).
    pub spin: DVec3,
    /// Seconds left burning before it goes up; none once it has.
    pub fuse: Option<f64>,
    /// Seconds since it went up.
    pub age: f64,
    pub height: f64,
    pub half: [f64; 2],
    /// It has come to rest on the ground.
    pub resting: bool,
    /// The player did it (for the crowd's witnesses).
    pub by_player: bool,
}

/// What a wreck did this step.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum WreckEvent {
    /// The fuse burned down: it explodes now, here.
    Exploded(DVec3),
    /// It came down hard after being thrown (impact speed, m/s).
    Landed(DVec3, f64),
}

impl Wreck {
    /// A car set alight: it burns for `fuse` seconds and then goes up.
    pub fn burning(model: u8, colour: [f32; 3], pos: DVec3, yaw: f64, vel: DVec3, fuse: f64) -> Self {
        let half = crate::cars::player_geom(model).half;
        Self {
            model,
            colour,
            pos,
            vel: if vel.is_finite() { vel } else { DVec3::ZERO },
            yaw,
            pitch: 0.0,
            roll: 0.0,
            spin: DVec3::ZERO,
            fuse: Some(fuse.max(0.0)),
            age: 0.0,
            height: crate::cars::height(model) as f64,
            half,
            resting: false,
            by_player: true,
        }
    }

    /// Whether it is still waiting to go up.
    pub fn primed(&self) -> bool {
        self.fuse.is_some()
    }

    /// How hard it is still burning, 0..1.
    pub fn fire(&self) -> f64 {
        match self.fuse {
            Some(_) => 0.7,
            None => (1.0 - self.age / WRECK_BURN).clamp(0.0, 1.0),
        }
    }

    /// The middle of the body (planet frame).
    pub fn centre(&self) -> DVec3 {
        self.pos + self.pos.normalize() * (self.height * 0.5)
    }

    /// Go up now: the blast throws the body into the air with a tumble.
    /// `kick` is the push from what set it off (a rocket's direction); the
    /// two numbers 0..1 vary the throw.
    pub fn detonate(&mut self, kick: DVec3, u: f64, v: f64) {
        self.fuse = None;
        self.age = 0.0;
        self.resting = false;
        let up = self.pos.normalize();
        let k = if kick.is_finite() { kick - up * kick.dot(up) } else { DVec3::ZERO };
        // A car weighs over a tonne: it lifts a few metres, not over the roofs.
        self.vel += up * (5.5 + 3.0 * u) + k.clamp_length_max(1.0) * (2.0 + 2.5 * v);
        self.spin = DVec3::new((v - 0.5) * 1.2, (u - 0.5) * 3.0, (0.5 + u) * if v < 0.5 { -2.6 } else { 2.6 });
    }

    /// Advance the body: gravity, the ground, sliding to rest, settling flat
    /// (on its wheels or on its roof), and the fuse.
    pub fn step<W: ShotWorld>(&mut self, dt: f64, world: &W) -> Option<WreckEvent> {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
        let mut event = None;
        if let Some(f) = self.fuse.as_mut() {
            *f -= dt;
            if *f <= 0.0 {
                event = Some(WreckEvent::Exploded(self.centre()));
            }
        } else {
            self.age += dt;
        }
        let up = self.pos.normalize();
        let ground = world.ground_alt(self.pos);
        if self.resting {
            // Settle on whichever side it ended up on.
            let flat_roll = if self.roll.rem_euclid(std::f64::consts::TAU) > std::f64::consts::FRAC_PI_2 && self.roll.rem_euclid(std::f64::consts::TAU) < 1.5 * std::f64::consts::PI { std::f64::consts::PI } else { 0.0 };
            let r = wrap(self.roll);
            self.roll = r + (wrap(flat_roll - r)) * (dt * 4.0).min(1.0);
            self.pitch += -wrap(self.pitch) * (dt * 4.0).min(1.0);
            // Ground still streaming in: hold where it is.
            if let Some(g) = ground {
                let alt = geo::pos_to_lla(self.pos).2;
                self.pos += up * (g - alt);
            }
            // A car that was moving when it caught fire rolls to a stop.
            if self.vel.length_squared() > 1e-4 {
                let h = self.vel - up * self.vel.dot(up);
                let next = self.pos + h * dt;
                if world.solid_at(next + up * 0.5).is_none() {
                    self.pos = next;
                }
                self.vel = h * (-dt * 1.6).exp();
                if self.vel.length() < 0.05 {
                    self.vel = DVec3::ZERO;
                }
            }
            return event;
        }
        let Some(g) = ground else { return event };
        self.vel -= up * (9.81 * dt);
        let mut next = self.pos + self.vel * dt;
        // Walls stop it (it slides down them).
        if world.solid_at(next + up * (self.height * 0.5)).is_some() {
            let v_up = up * self.vel.dot(up);
            self.vel = v_up - (self.vel - v_up) * 0.2;
            next = self.pos + v_up * dt;
        }
        self.pos = next;
        self.yaw += self.spin.y * dt;
        self.pitch += self.spin.x * dt;
        self.roll += self.spin.z * dt;
        let alt = geo::pos_to_lla(self.pos).2;
        if alt <= g {
            self.pos += up * (g - alt);
            let down = -self.vel.dot(up);
            let h = self.vel - up * self.vel.dot(up);
            if down > 2.5 {
                // A bounce: most of the fall is lost, it keeps a little of the slide.
                self.vel = up * (down * 0.22) + h * 0.55;
                self.spin *= 0.45;
                event = event.or(Some(WreckEvent::Landed(self.pos, down)));
            } else {
                self.vel = h * 0.6;
                self.spin = DVec3::ZERO;
                self.resting = true;
            }
        }
        event
    }

    /// The body's orientation: (right, up, forward) in the planet frame, and
    /// where the mesh's origin goes (it turns about the middle of the body).
    pub fn frame(&self) -> (DVec3, DVec3, DVec3, DVec3) {
        let up0 = self.pos.normalize();
        let (e, n, _) = geo::enu(self.pos);
        let fwd0 = e * self.yaw.sin() + n * self.yaw.cos();
        let right0 = fwd0.cross(up0).normalize_or_zero();
        let q = DQuat::from_axis_angle(fwd0, self.roll) * DQuat::from_axis_angle(right0, self.pitch);
        let (right, up, fwd) = (q * right0, q * up0, q * fwd0);
        let mid = up0 * (self.height * 0.5);
        let origin = self.pos + mid - up * (self.height * 0.5);
        (right, up, fwd, origin)
    }

    /// As a target for shots and for the player's car.
    pub fn as_box(&self) -> CarBox {
        CarBox { pos: self.pos, yaw: self.yaw, half: self.half, height: self.height * if self.roll.cos() < 0.0 { 0.8 } else { 1.0 } }
    }
}

fn wrap(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// Damage a blast does at a distance: full inside the kill radius, falling
/// off to nothing at the edge (power 1 = a standard rocket).
pub fn blast_damage(d: f64, power: f32, radius: f64) -> f32 {
    if !(d.is_finite()) || d >= radius {
        return 0.0;
    }
    let kill = BLAST_KILL * (power as f64).sqrt();
    if d <= kill {
        return 250.0 * power;
    }
    let k = 1.0 - (d - kill) / (radius - kill).max(0.1);
    (160.0 * power as f64 * k * k) as f32
}

// ------------------------------------------------------------------ meshes

/// The meshes, in the instanced-solid library after the parachute's: the
/// rifle, the launcher and the rocket. They are drawn through the
/// character branch of `inst.wgsl` in fixed vertex colours.
pub const MESHES: usize = 3;
pub const MESH_BASE: u32 = crate::bailout::MESH_BASE + crate::bailout::MESHES as u32;
pub const MESH_RIFLE: u32 = MESH_BASE;
pub const MESH_LAUNCHER: u32 = MESH_BASE + 1;
pub const MESH_ROCKET: u32 = MESH_BASE + 2;

/// Where things are on the weapon models, in their own frame (m): +X the
/// holder's left, +Y up, +Z forward (along the bore), as the avatar's body.
/// The rifle's origin is the top of its pistol grip; the launcher's is where
/// it rests on the shoulder.
pub const RIFLE_MUZZLE: Vec3 = Vec3::new(0.0, 0.035, 0.57);
pub const RIFLE_BUTT: f32 = -0.30;
/// The right hand's grip and the left hand's hold on the handguard.
pub const RIFLE_GRIP: Vec3 = Vec3::new(0.0, -0.055, -0.01);
pub const RIFLE_FORE: Vec3 = Vec3::new(0.0, -0.01, 0.21);
pub const LAUNCHER_MUZZLE: Vec3 = Vec3::new(0.0, 0.0, 0.74);
pub const LAUNCHER_BREECH: Vec3 = Vec3::new(0.0, 0.0, -0.47);
pub const LAUNCHER_GRIP: Vec3 = Vec3::new(0.0, -0.11, 0.08);
pub const LAUNCHER_FORE: Vec3 = Vec3::new(0.0, -0.10, 0.34);
/// Where a loaded rocket's nose shows in the launcher's mouth.
pub const LAUNCHER_ROCKET: Vec3 = Vec3::new(0.0, 0.0, 1.0);

#[derive(Default)]
struct MB {
    v: Vec<MeshVertex>,
    i: Vec<u32>,
}

impl MB {
    fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, col: [f32; 4]) {
        let n = (b - a).cross(c - a).normalize_or(Vec3::Y);
        let base = self.v.len() as u32;
        for p in [a, b, c] {
            self.v.push(MeshVertex { pos: p.into(), nrm: n.into(), col });
        }
        self.i.extend([base, base + 1, base + 2]);
    }

    fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, col: [f32; 4]) {
        self.tri(a, b, c, col);
        self.tri(a, c, d, col);
    }

    /// An axis-aligned box.
    fn cuboid(&mut self, lo: Vec3, hi: Vec3, col: [f32; 4]) {
        let p = |x: bool, y: bool, z: bool| Vec3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z });
        self.quad(p(false, false, true), p(true, false, true), p(true, true, true), p(false, true, true), col);
        self.quad(p(true, false, false), p(false, false, false), p(false, true, false), p(true, true, false), col);
        self.quad(p(true, false, true), p(true, false, false), p(true, true, false), p(true, true, true), col);
        self.quad(p(false, false, false), p(false, false, true), p(false, true, true), p(false, true, false), col);
        self.quad(p(false, true, true), p(true, true, true), p(true, true, false), p(false, true, false), col);
        self.quad(p(false, false, false), p(true, false, false), p(true, false, true), p(false, false, true), col);
    }

    /// A box between two points across its length, `w` wide and `h` high
    /// (for slanted parts: a magazine, a grip).
    fn bar(&mut self, a: Vec3, b: Vec3, w: f32, h: f32, col: [f32; 4]) {
        let ax = (b - a).normalize_or(Vec3::Z);
        let side = Vec3::X * (w * 0.5);
        let upv = ax.cross(Vec3::X).normalize_or(Vec3::Y) * (h * 0.5);
        let c = [a - side - upv, a + side - upv, a + side + upv, a - side + upv];
        let d = [b - side - upv, b + side - upv, b + side + upv, b - side + upv];
        for k in 0..4 {
            let k1 = (k + 1) % 4;
            self.quad(c[k], c[k1], d[k1], d[k], col);
        }
        self.quad(c[3], c[2], c[1], c[0], col);
        self.quad(d[0], d[1], d[2], d[3], col);
    }

    /// A smooth tube along +Z from `z0` to `z1`, radius `r0` to `r1`,
    /// centred at (x, y); `caps` closes the ends.
    #[allow(clippy::too_many_arguments)]
    fn tube(&mut self, x: f32, y: f32, z0: f32, z1: f32, r0: f32, r1: f32, segs: usize, caps: bool, col: [f32; 4]) {
        let base = self.v.len() as u32;
        let slope = (r0 - r1) / (z1 - z0).max(1e-4);
        for k in 0..=segs {
            let a = k as f32 / segs as f32 * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            let n = Vec3::new(c, s, slope).normalize();
            for (z, r) in [(z0, r0), (z1, r1)] {
                self.v.push(MeshVertex { pos: [x + c * r, y + s * r, z], nrm: n.into(), col });
            }
        }
        for k in 0..segs as u32 {
            let (a, b, c, d) = (base + 2 * k, base + 2 * k + 1, base + 2 * k + 3, base + 2 * k + 2);
            self.i.extend([a, d, c, a, c, b]);
        }
        if caps {
            for (z, r, nz) in [(z0, r0, -1.0f32), (z1, r1, 1.0)] {
                if r <= 1e-4 {
                    continue;
                }
                let centre = self.v.len() as u32;
                self.v.push(MeshVertex { pos: [x, y, z], nrm: [0.0, 0.0, nz], col });
                for k in 0..=segs {
                    let a = k as f32 / segs as f32 * std::f32::consts::TAU;
                    self.v.push(MeshVertex { pos: [x + a.cos() * r, y + a.sin() * r, z], nrm: [0.0, 0.0, nz], col });
                }
                for k in 0..segs as u32 {
                    if nz > 0.0 {
                        self.i.extend([centre, centre + 1 + k, centre + 2 + k]);
                    } else {
                        self.i.extend([centre, centre + 2 + k, centre + 1 + k]);
                    }
                }
            }
        }
    }

    fn done(self) -> (Vec<MeshVertex>, Vec<u32>) {
        (self.v, self.i)
    }
}

const FIXED: f32 = crate::avatar::MAT_FIXED;

/// A generic carbine: black polymer furniture on a dark steel receiver and
/// barrel, a 30-round box magazine, a top rail with a small optic.
fn rifle_mesh() -> (Vec<MeshVertex>, Vec<u32>) {
    let poly = [0.030, 0.030, 0.033, FIXED];
    let steel = [0.055, 0.056, 0.060, FIXED];
    let worn = [0.10, 0.10, 0.105, FIXED];
    let glass = [0.02, 0.05, 0.06, FIXED];
    let mut m = MB::default();
    // Upper and lower receiver.
    m.cuboid(Vec3::new(-0.022, 0.0, -0.10), Vec3::new(0.022, 0.055, 0.15), steel);
    m.cuboid(Vec3::new(-0.020, -0.030, -0.06), Vec3::new(0.020, 0.0, 0.10), steel);
    // Handguard, a little wider, with a lighter worn edge on top.
    m.cuboid(Vec3::new(-0.027, -0.012, 0.15), Vec3::new(0.027, 0.050, 0.39), poly);
    m.cuboid(Vec3::new(-0.012, 0.050, 0.15), Vec3::new(0.012, 0.058, 0.39), worn);
    // Barrel, gas block and a flash hider.
    m.tube(0.0, 0.035, 0.39, 0.55, 0.0105, 0.0105, 10, false, steel);
    m.cuboid(Vec3::new(-0.014, 0.020, 0.40), Vec3::new(0.014, 0.050, 0.43), steel);
    m.tube(0.0, 0.035, 0.53, 0.575, 0.014, 0.014, 10, true, poly);
    // Top rail and a small optic.
    m.cuboid(Vec3::new(-0.011, 0.055, -0.09), Vec3::new(0.011, 0.068, 0.14), steel);
    m.tube(0.0, 0.098, -0.03, 0.08, 0.018, 0.020, 12, true, poly);
    m.cuboid(Vec3::new(-0.008, 0.066, -0.01), Vec3::new(0.008, 0.08, 0.06), steel);
    m.tube(0.0, 0.098, 0.0805, 0.0815, 0.014, 0.014, 10, true, glass);
    // Stock: a buffer tube with an adjustable butt.
    m.tube(0.0, 0.030, RIFLE_BUTT + 0.05, -0.10, 0.015, 0.015, 10, false, steel);
    m.cuboid(Vec3::new(-0.021, -0.045, RIFLE_BUTT), Vec3::new(0.021, 0.060, RIFLE_BUTT + 0.11), poly);
    m.cuboid(Vec3::new(-0.023, -0.050, RIFLE_BUTT - 0.012), Vec3::new(0.023, 0.065, RIFLE_BUTT), worn);
    // Pistol grip, raked back; trigger guard.
    m.bar(Vec3::new(0.0, -0.02, -0.035), Vec3::new(0.0, -0.11, -0.065), 0.028, 0.034, poly);
    m.cuboid(Vec3::new(-0.004, -0.050, -0.03), Vec3::new(0.004, -0.044, 0.03), steel);
    // The magazine, curved forward.
    m.bar(Vec3::new(0.0, -0.02, 0.055), Vec3::new(0.0, -0.13, 0.075), 0.022, 0.06, steel);
    m.bar(Vec3::new(0.0, -0.13, 0.075), Vec3::new(0.0, -0.19, 0.105), 0.022, 0.06, steel);
    m.done()
}

/// A generic reloadable rocket launcher: an olive tube with a flared
/// venturi at the back, two grips, a shoulder pad and an optical sight.
fn launcher_mesh() -> (Vec<MeshVertex>, Vec<u32>) {
    let olive = [0.16, 0.18, 0.10, FIXED];
    let dark = [0.05, 0.05, 0.05, FIXED];
    let steel = [0.09, 0.09, 0.095, FIXED];
    let wood = [0.24, 0.14, 0.07, FIXED];
    let mut m = MB::default();
    let (z0, z1) = (LAUNCHER_BREECH.z + 0.08, LAUNCHER_MUZZLE.z);
    m.tube(0.0, 0.0, z0, z1, 0.042, 0.042, 16, false, olive);
    // Inside of the mouth: a dark band so the bore reads as open.
    m.tube(0.0, 0.0, z1 - 0.06, z1 - 0.0005, 0.039, 0.039, 16, false, dark);
    // Reinforcing rings and the flared venturi at the back.
    for z in [-0.05f32, 0.26, 0.55] {
        m.tube(0.0, 0.0, z, z + 0.03, 0.047, 0.047, 16, true, steel);
    }
    m.tube(0.0, 0.0, LAUNCHER_BREECH.z, z0, 0.065, 0.044, 16, false, steel);
    m.tube(0.0, 0.0, LAUNCHER_BREECH.z - 0.002, LAUNCHER_BREECH.z, 0.058, 0.058, 16, false, dark);
    // Shoulder pad (wooden heat shield) round the tube over the shoulder.
    m.tube(0.0, 0.0, -0.12, 0.12, 0.052, 0.052, 16, true, wood);
    // Grips: the trigger grip and the fore grip.
    m.bar(Vec3::new(0.0, -0.035, 0.11), Vec3::new(0.0, -0.15, 0.08), 0.028, 0.036, dark);
    m.bar(Vec3::new(0.0, -0.035, 0.37), Vec3::new(0.0, -0.14, 0.35), 0.026, 0.032, dark);
    // An optical sight on the left side.
    m.cuboid(Vec3::new(0.040, 0.010, 0.08), Vec3::new(0.060, 0.050, 0.16), steel);
    m.tube(0.072, 0.050, 0.04, 0.19, 0.016, 0.016, 10, true, dark);
    m.done()
}

/// A rocket: a bulbous warhead with a pointed nose, a slim motor body and
/// four fins at the tail. Along +Z, its nose at the origin's +0.42.
fn rocket_mesh() -> (Vec<MeshVertex>, Vec<u32>) {
    let war = [0.20, 0.22, 0.13, FIXED];
    let tip = [0.12, 0.12, 0.12, FIXED];
    let body = [0.08, 0.09, 0.06, FIXED];
    let mut m = MB::default();
    m.tube(0.0, 0.0, 0.30, 0.42, 0.040, 0.004, 12, false, tip);
    m.tube(0.0, 0.0, 0.10, 0.30, 0.030, 0.040, 12, false, war);
    m.tube(0.0, 0.0, -0.40, 0.10, 0.020, 0.020, 10, true, body);
    for k in 0..4 {
        let a = k as f32 * std::f32::consts::FRAC_PI_2 + std::f32::consts::FRAC_PI_4;
        let (s, c) = a.sin_cos();
        let root = Vec3::new(c * 0.02, s * 0.02, 0.0);
        let out = Vec3::new(c * 0.065, s * 0.065, 0.0);
        let (za, zb) = (-0.40, -0.30);
        let f = [root + Vec3::Z * za, out + Vec3::Z * za, out + Vec3::Z * (za + 0.04), root + Vec3::Z * zb];
        m.quad(f[0], f[1], f[2], f[3], body);
        m.quad(f[3], f[2], f[1], f[0], body);
    }
    m.done()
}

pub fn meshes() -> &'static [(Vec<MeshVertex>, Vec<u32>)] {
    static M: OnceLock<Vec<(Vec<MeshVertex>, Vec<u32>)>> = OnceLock::new();
    M.get_or_init(|| vec![rifle_mesh(), launcher_mesh(), rocket_mesh()])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Flat ground at 0 m with optional box buildings (east, north, half
    /// size, height) around the origin of the equator/prime meridian.
    struct Flat {
        walls: Vec<(DVec3, f64, f64)>,
    }

    fn origin() -> DVec3 {
        geo::lla_to_pos(0.0, 0.0, 0.0)
    }

    fn at(e_m: f64, n_m: f64, up: f64) -> DVec3 {
        let (e, n, u) = geo::enu(origin());
        origin() + e * e_m + n * n_m + u * up
    }

    impl ShotWorld for Flat {
        fn ground_alt(&self, _: DVec3) -> Option<f64> {
            Some(0.0)
        }
        fn solid_at(&self, p: DVec3) -> Option<(TileId, usize)> {
            let (e, n, _) = geo::enu(origin());
            let alt = geo::pos_to_lla(p).2;
            for (i, (c, half, h)) in self.walls.iter().enumerate() {
                let d = p - *c;
                if d.dot(e).abs() <= *half && d.dot(n).abs() <= *half && alt >= 0.0 && alt <= *h {
                    return Some((TileId::new(14, 0, 0), i));
                }
            }
            None
        }
    }

    fn east() -> DVec3 {
        geo::enu(origin()).0
    }

    #[test]
    fn a_shot_down_finds_the_ground_to_within_a_centimetre() {
        let w = Flat { walls: vec![] };
        let from = at(0.0, 0.0, 1.5);
        let dir = (east() - from.normalize()).normalize();
        let hit = cast(&w, from, dir, 100.0, &[]);
        assert_eq!(hit.what, Struck::Ground);
        assert!(geo::pos_to_lla(hit.pos).2.abs() < 0.01, "on the ground: {}", geo::pos_to_lla(hit.pos).2);
        assert!((hit.t - 1.5 * 2f64.sqrt()).abs() < 0.03, "{}", hit.t);
        assert!(hit.normal.dot(hit.pos.normalize()) > 0.99);
    }

    #[test]
    fn a_wall_stops_a_level_shot_and_a_car_in_front_of_it_stops_it_first() {
        let w = Flat { walls: vec![(at(30.0, 0.0, 0.0), 5.0, 12.0)] };
        let from = at(0.0, 0.0, 1.5);
        let hit = cast(&w, from, east(), 200.0, &[]);
        assert!(matches!(hit.what, Struck::Building(_, 0)), "{:?}", hit.what);
        assert!((hit.t - 25.0).abs() < 0.05, "{}", hit.t);
        assert!(hit.normal.dot(-east()) > 0.99);
        let car = CarBox { pos: at(12.0, 0.0, 0.0), yaw: 0.0, half: [0.9, 2.3], height: 1.45 };
        let low = at(0.0, 0.0, 1.0);
        let hit = cast(&w, low, east(), 200.0, &[car]);
        assert_eq!(hit.what, Struck::Car(0));
        assert!((hit.t - 11.1).abs() < 0.05, "the car's flank is 0.9 m off its centre: {}", hit.t);
        // Over the roof of the car the wall is hit again.
        let high = at(0.0, 0.0, 2.5);
        assert!(matches!(cast(&w, high, east(), 200.0, &[car]).what, Struck::Building(..)));
    }

    #[test]
    fn a_shot_from_inside_a_building_or_under_a_canopy_gets_out() {
        // Standing in a small footprint (a monument the map draws as a building).
        let w = Flat { walls: vec![(at(0.0, 0.0, 0.0), 2.0, 60.0), (at(30.0, 0.0, 0.0), 5.0, 12.0)] };
        let from = at(0.0, 0.0, 1.5);
        let hit = cast(&w, from, east(), 200.0, &[]);
        assert!(matches!(hit.what, Struck::Building(_, 1)), "it leaves the one it is in: {:?}", hit.what);
        assert!((hit.t - 25.0).abs() < 0.05);
        // Under a canopy the ground's surface is above the muzzle: the shot
        // flies on until it has come out from under it.
        struct Canopy;
        impl ShotWorld for Canopy {
            fn ground_alt(&self, p: DVec3) -> Option<f64> {
                let e = (p - origin()).dot(geo::enu(origin()).0);
                Some(if e.abs() < 3.0 { 4.0 } else if e > 40.0 { 10.0 } else { 0.0 })
            }
            fn solid_at(&self, _: DVec3) -> Option<(TileId, usize)> {
                None
            }
        }
        let hit = cast(&Canopy, from, east(), 200.0, &[]);
        assert_eq!(hit.what, Struck::Ground);
        assert!((hit.t - 40.0).abs() < 0.05, "the rise at 40 m stops it, not the canopy: {}", hit.t);
    }

    #[test]
    fn nothing_in_range_ends_at_the_range() {
        let w = Flat { walls: vec![] };
        let from = at(0.0, 0.0, 1.5);
        let up = from.normalize();
        let hit = cast(&w, from, (east() + up * 0.1).normalize(), 50.0, &[]);
        assert_eq!(hit.what, Struck::Nothing);
        assert!((hit.t - 50.0).abs() < 1e-9);
    }

    #[test]
    fn the_rifle_fires_at_its_rate_empties_and_reloads_itself() {
        let mut a = Arsenal::new();
        let mut ev = Vec::new();
        // The fists throw a jab, which uses no rounds.
        assert_eq!(a.step(0.016, true, &mut ev), 1, "the fists jab");
        ev.clear();
        a.select(Weapon::Rifle);
        // One second of fire from a full magazine.
        let mut shots = 0;
        for _ in 0..60 {
            shots += a.step(1.0 / 60.0, true, &mut ev);
        }
        // (the 0.25 s draw first, then about 650 a minute)
        assert!((7..=9).contains(&shots), "{shots} rounds in a second");
        let mut t = 0.0;
        while a.mag[1] > 0 && t < 10.0 {
            a.step(1.0 / 60.0, true, &mut ev);
            t += 1.0 / 60.0;
        }
        assert!(a.reloading(), "the last round starts a reload");
        assert!(ev.contains(&ArmsEvent::ReloadStart(Weapon::Rifle)));
        let before = a.reserve[1];
        for _ in 0..(RIFLE.reload * 60.0) as usize + 2 {
            a.step(1.0 / 60.0, false, &mut ev);
        }
        assert_eq!(a.mag[1], 30);
        assert_eq!(a.reserve[1], before - 30);
        assert!(ev.contains(&ArmsEvent::ReloadDone(Weapon::Rifle)));
    }

    #[test]
    fn the_launcher_fires_once_per_pull_and_clicks_when_empty() {
        let mut a = Arsenal::new();
        let mut ev = Vec::new();
        a.select(Weapon::Bazooka);
        a.reserve[2] = 0;
        for _ in 0..30 {
            a.step(1.0 / 60.0, false, &mut ev);
        }
        let mut shots = 0;
        for _ in 0..120 {
            shots += a.step(1.0 / 60.0, true, &mut ev);
        }
        assert_eq!(shots, 1, "held down, it fires once");
        a.step(1.0 / 60.0, false, &mut ev);
        a.step(1.0 / 60.0, true, &mut ev);
        assert!(ev.contains(&ArmsEvent::Dry(Weapon::Bazooka)));
        assert!(!a.reloading());
    }

    #[test]
    fn switching_weapons_drops_a_reload_and_keeps_each_magazine() {
        let mut a = Arsenal::new();
        let mut ev = Vec::new();
        a.select(Weapon::Rifle);
        for _ in 0..30 {
            a.step(1.0 / 60.0, true, &mut ev);
        }
        let left = a.mag[1];
        assert!(left < 30);
        assert!(a.reload(&mut ev));
        assert_eq!(a.cycle(true), Weapon::Bazooka);
        assert!(!a.reloading());
        assert_eq!(a.cycle(true), Weapon::Fists);
        assert_eq!(a.cycle(true), Weapon::Rifle);
        assert_eq!(a.mag[1], left);
        assert_eq!(a.cycle(false), Weapon::Fists);
    }

    #[test]
    fn the_fists_are_always_in_hand_and_jab_at_their_own_pace() {
        let mut a = Arsenal::new();
        assert_eq!(a.current, Weapon::Fists, "a fresh start has the fists");
        assert!(!a.armed(), "the fists are not a firearm");
        let mut ev = Vec::new();
        // One jab on the press, then one per interval while it is held.
        let mut jabs = 0;
        for _ in 0..60 {
            jabs += a.step(1.0 / 60.0, true, &mut ev);
        }
        assert_eq!(jabs, 3, "a second of held fire throws three jabs");
        assert!(ev.iter().all(|e| *e == ArmsEvent::Fired(Weapon::Fists)));
        // No rounds, no reloads, never dry.
        assert!(!a.reload(&mut ev));
        assert!(!ev.iter().any(|e| matches!(e, ArmsEvent::Dry(_) | ArmsEvent::ReloadStart(_))));
        // Saved as the bare hands always were.
        assert_eq!(Weapon::Fists.code(), "unarmed");
        assert_eq!(Weapon::parse("unarmed"), Some(Weapon::Fists));
        assert_eq!(Weapon::parse("fists"), Some(Weapon::Fists));
        assert_eq!(Weapon::parse(Weapon::Fists.code()), Some(Weapon::Fists));
    }

    #[test]
    fn a_save_cannot_overfill_a_weapon() {
        let a = Arsenal::restored(Weapon::Bazooka, [5, 999, 7], [5, 9999, 999]);
        assert_eq!(a.mag, [0, 30, 1]);
        assert_eq!(a.reserve, [0, RIFLE.reserve_max, BAZOOKA.reserve_max]);
        assert_eq!(a.current, Weapon::Bazooka);
    }

    #[test]
    fn scattered_shots_stay_in_their_cone() {
        let d = east();
        for k in 0..50 {
            let s = scatter(d, 0.02, (k as f64 * 0.37) % 1.0, (k as f64 * 0.61) % 1.0);
            assert!(s.angle_between(d) <= 0.0201, "{}", s.angle_between(d));
        }
        assert_eq!(scatter(d, 0.0, 0.5, 0.5), d);
    }

    #[test]
    fn a_rocket_flies_level_for_a_while_and_drops_a_little() {
        let mut r = Rocket::launch(at(0.0, 0.0, 1.5), east(), DVec3::ZERO);
        let mut t = 0.0;
        while t < 2.0 {
            r.advance(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
        let alt = geo::pos_to_lla(r.pos).2;
        let drop = 1.5 - alt;
        // 0.5 g' t^2 with g' = 0.35 g: about 6.9 m over two seconds.
        assert!((5.5..8.5).contains(&drop), "dropped {drop} m");
        assert!(((r.pos - at(0.0, 0.0, 1.5)).length() - 190.0).abs() < 5.0);
        assert!(!r.spent());
    }

    #[test]
    fn a_blown_wreck_flies_up_lands_and_settles_flat() {
        let w = Flat { walls: vec![] };
        let mut wr = Wreck::burning(0, [0.5; 3], at(0.0, 0.0, 0.0), 0.0, DVec3::ZERO, 0.5);
        let mut exploded = false;
        let mut landed = false;
        let mut top: f64 = 0.0;
        for _ in 0..(8.0 * 60.0) as usize {
            match wr.step(1.0 / 60.0, &w) {
                Some(WreckEvent::Exploded(_)) => {
                    exploded = true;
                    wr.detonate(east(), 0.5, 0.7);
                }
                Some(WreckEvent::Landed(..)) => landed = true,
                None => {}
            }
            top = top.max(geo::pos_to_lla(wr.pos).2);
        }
        assert!(exploded && landed, "it went up and came down");
        assert!((1.0..6.0).contains(&top), "thrown {top} m up");
        assert!(wr.resting);
        assert!(geo::pos_to_lla(wr.pos).2.abs() < 0.01, "on the ground");
        let flat = wrap(wr.roll).abs().min((wrap(wr.roll).abs() - std::f64::consts::PI).abs());
        assert!(flat < 0.05 && wrap(wr.pitch).abs() < 0.05, "settled flat: roll {} pitch {}", wr.roll, wr.pitch);
        assert!(!wr.primed());
        assert!(wr.fire() > 0.5, "still burning");
    }

    #[test]
    fn a_wreck_waits_for_the_ground_to_load() {
        struct Nowhere;
        impl ShotWorld for Nowhere {
            fn ground_alt(&self, _: DVec3) -> Option<f64> {
                None
            }
            fn solid_at(&self, _: DVec3) -> Option<(TileId, usize)> {
                None
            }
        }
        let start = at(0.0, 0.0, 0.0);
        let mut wr = Wreck::burning(0, [0.5; 3], start, 0.0, DVec3::ZERO, 10.0);
        for _ in 0..120 {
            wr.step(1.0 / 60.0, &Nowhere);
        }
        assert!((wr.pos - start).length() < 1e-9, "it does not fall through a loading world");
    }

    #[test]
    fn blast_damage_kills_close_and_fades_to_nothing() {
        assert!(blast_damage(1.0, 1.0, BLAST_RADIUS) >= 200.0);
        let mid = blast_damage(6.0, 1.0, BLAST_RADIUS);
        assert!(mid > 5.0 && mid < 100.0, "{mid}");
        assert_eq!(blast_damage(BLAST_RADIUS, 1.0, BLAST_RADIUS), 0.0);
        assert_eq!(blast_damage(f64::NAN, 1.0, BLAST_RADIUS), 0.0);
    }

    #[test]
    fn the_meshes_are_whole_and_sized_like_the_real_things() {
        let m = meshes();
        assert_eq!(m.len(), MESHES);
        for (v, i) in m {
            assert!(!v.is_empty() && i.len() % 3 == 0);
            assert!(i.iter().all(|&k| (k as usize) < v.len()));
            assert!(v.iter().all(|p| p.pos.iter().chain(p.nrm.iter()).all(|x| x.is_finite())));
        }
        let len = |k: usize| {
            let zs = m[k].0.iter().map(|v| v.pos[2]);
            zs.clone().fold(f32::MIN, f32::max) - zs.fold(f32::MAX, f32::min)
        };
        assert!((0.8..0.95).contains(&len(0)), "a carbine is about 0.85 m: {}", len(0));
        assert!((1.1..1.35).contains(&len(1)), "the tube is about 1.2 m: {}", len(1));
        assert!((0.75..0.9).contains(&len(2)), "the rocket: {}", len(2));
    }
}
