//! The police: patrol cars that hunt the player down, and the officers who
//! get out of them to make an arrest or open fire.
//!
//! This is the model only. A police car is the player's own car
//! ([`Vehicle`]) driven by a simple pursuit driver; an officer is the
//! player's own body ([`Character`]) run by a chase-and-shoot brain. Both
//! move over the world the player moves over, through [`PoliceWorld`]
//! (terrain, roads and building footprints in the game, flat synthetic
//! ground in the tests): there is no second world for the police. `chase.rs`
//! spawns them, traces their shots with the game's own weapon ray, applies
//! damage, draws them and plays their sirens.
//!
//! How hard they come depends on the stars (`wanted.rs`):
//!
//! | stars | cars | they |
//! | --- | --- | --- |
//! | 1 | 1 | chase and arrest; no shooting |
//! | 2 | 2 | arrest if close, shoot if not |
//! | 3 | 3 | shoot on sight, ram the player's car, fire from the car |
//! | 4 | 4 | faster, more accurate |
//! | 5 | 6 | everything they have |
//!
//! A car drives at the player when it can see them or is close, and
//! otherwise follows the road network towards them (or towards where they
//! were last seen) through [`PoliceWorld::road_guide`]. It steers round cars
//! in its way (`steer_clear`), and each car keeps to its own side of the
//! player (`flank`) so that several close in from behind and both sides
//! rather than queueing. From three stars the passenger leans out and fires
//! at a player in sight from the moving car. It backs out when
//! stuck. Cars and officers also keep track of whether they are getting any
//! closer (`stall`): `chase.rs` moves a car that is getting nowhere to a
//! road nearer the player, and puts an officer stuck on foot back in the
//! car, but only where the camera cannot see it happen. Near a player on foot, or a player whose car has stopped, it pulls
//! up and two officers get out. Officers run at the player, stand and shoot
//! bursts when in range and sight, and handcuff a player who stands still
//! next to them. When the player drives off, or the stars clear, they run
//! back and get in.
//!
//! A police car can be stolen (`take_unit`): it leaves the force, anyone
//! still in it is pulled out, and officers left without a car carry on the
//! chase on foot.
//!
//! Not simulated: cover or tactics on foot; police helicopters and road
//! blocks; officers do not hit bystanders (their shots pass through the
//! crowd) and police cars do not hurt pedestrians.

use crate::arms::{self, ShotWorld};
use crate::character::{self, Character, CharacterControls};
use crate::geo;
use crate::surface::SurfaceWeather;
use crate::vehicle::{Vehicle, VehicleControls};
use crate::world::{TrafficBody, TrafficKind, WorldQuery};
use glam::{DVec3, Vec3};
use std::f64::consts::PI;

/// What the police need to know about the world beyond what the player's
/// body and car already ask.
pub trait PoliceWorld: WorldQuery + ShotWorld {
    /// A point `look` metres ahead along the roads from `pos` (moving along
    /// `fwd`) that leads towards `target`, or none off the road network.
    fn road_guide(&self, pos: DVec3, fwd: DVec3, target: DVec3, look: f64) -> Option<DVec3>;
}

/// The patrol car: the sedan, in white (linear RGB).
pub const MODEL: u8 = 0;
pub const COLOUR: [f32; 3] = [0.78, 0.79, 0.82];
/// The officers' uniform (`avatar::palette`).
pub const STYLE: u8 = 4;
/// Officers to a car.
pub const CREW: u8 = 2;
/// An officer's hit points (a rifle round takes 38: three put one down).
pub const OFFICER_HEALTH: f32 = 100.0;
/// How far a car and an officer can see the player (m), with a clear line.
pub const SIGHT_CAR: f64 = 120.0;
pub const SIGHT_FOOT: f64 = 85.0;
/// Close enough to be noticed whatever is in the way (m).
pub const SENSE: f64 = 14.0;
/// A car pulls up and lets its crew out this close to a player on foot (m).
pub const DEPLOY: f64 = 24.0;
/// The officers get back in once a driving player is this far off (m).
pub const REBOARD: f64 = 55.0;
/// An officer handcuffs a still player this close (m) after this long (s).
pub const ARREST_DIST: f64 = 1.7;
pub const ARREST_TIME: f64 = 1.6;
/// The player counts as still below this speed (m/s), a car below `CAR_STILL`.
pub const STILL: f64 = 2.6;
pub const CAR_STILL: f64 = 1.2;
/// Officers open fire within this range (m).
pub const ENGAGE: f64 = 38.0;
/// A body lies this long before it is cleared (s).
pub const BODY_TIME: f64 = 25.0;
/// Units further than this are recalled (m).
pub const RECALL: f64 = 650.0;
/// A police car's hit points against weapons (as traffic, `arms::CAR_HEALTH`).
pub const CAR_HEALTH: f32 = 140.0;

/// How many cars the stars send.
pub fn units_for(stars: u8) -> usize {
    [0, 1, 2, 3, 4, 6][stars.min(5) as usize]
}

/// How fast a pursuing car is driven (m/s): 110 km/h at one star, nearly
/// the patrol sedan's top speed (52 m/s) at five.
pub fn pursuit_speed(stars: u8) -> f64 {
    26.0 + 4.5 * stars.min(5) as f64
}

/// The patrol sedan's top speed (`vehicle::tuning`, model 0), the most a
/// car left far behind is pushed to.
pub const TOP_SPEED: f64 = 52.0;

/// A pursuing car's passenger fires from the window within this range (m),
/// from this many stars.
pub const DRIVE_BY: f64 = 45.0;
pub const DRIVE_BY_STARS: u8 = 3;

/// Which side of the player a car closes in on: the first car straight
/// behind, then one to each side in turn (-1 left, 0 behind, +1 right).
pub fn flank(slot: u8) -> f64 {
    match slot % 3 {
        0 => 0.0,
        1 => -1.0,
        _ => 1.0,
    }
}

/// Whether officers shoot at this many stars, and whether they still try to
/// arrest a player standing next to them.
pub fn shoots(stars: u8) -> bool {
    stars >= 2
}

pub fn arrests(stars: u8) -> bool {
    stars <= 2
}

/// The cone an officer's shots land in (rad): wider with the range and how
/// fast the player moves, tighter with the stars.
pub fn spread(dist: f64, target_speed: f64, stars: u8) -> f64 {
    let base = 0.10 - 0.01 * stars.min(5) as f64;
    base + dist * 0.0008 + target_speed * 0.006
}

/// Hit points a police round takes from the player.
pub fn damage(stars: u8) -> f32 {
    4.0 + 1.2 * stars.min(5) as f32
}

/// Who the police are after, as they see them this step.
#[derive(Copy, Clone, Debug)]
pub struct Quarry {
    /// Feet (on foot) or the car's ground contact (planet frame).
    pub pos: DVec3,
    pub vel: DVec3,
    /// In a car: its box, so police cars collide with it and ram it.
    pub car: Option<TrafficBody>,
    /// The stars now.
    pub stars: u8,
    /// Any police see them (`Force::sees`, decided by the game).
    pub seen: bool,
    /// Where they were last seen, to search round.
    pub last_seen: Option<DVec3>,
    pub search_radius: f64,
}

impl Quarry {
    pub fn in_car(&self) -> bool {
        self.car.is_some()
    }

    pub fn speed(&self) -> f64 {
        let up = self.pos.normalize_or_zero();
        (self.vel - up * self.vel.dot(up)).length()
    }

    /// The chest, for aiming and sight lines.
    pub fn chest(&self) -> DVec3 {
        self.pos + self.pos.normalize_or_zero() * if self.in_car() { 1.0 } else { 1.3 }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UnitMode {
    /// Driving at the player (or where they were last seen).
    Pursue,
    /// Pulled up with the crew out.
    Deployed,
    /// The stars are gone: driving off to be recalled.
    Leave,
}

/// A police car and its crew aboard.
#[derive(Clone, Debug)]
pub struct Unit {
    pub id: u32,
    pub car: Vehicle,
    pub health: f32,
    /// Officers in the car.
    pub aboard: u8,
    pub mode: UnitMode,
    /// Seconds into the current progress check, where it started, and
    /// seconds of backing out left.
    stuck: f64,
    stuck_from: DVec3,
    reverse: f64,
    /// The wheel while backing out.
    rev_steer: f64,
    /// Backing-out attempts in a row that got nowhere: a car boxed in for
    /// good is taken away out of sight and another sent.
    pub tries: u8,
    /// The point being searched while the player is out of sight.
    search: Option<DVec3>,
    search_t: f64,
    /// Seconds in this mode.
    pub mode_t: f64,
    /// What the driver asked for last (for the brake lights and the sound).
    pub controls: VehicleControls,
    /// Seconds since it last got meaningfully closer to the player (or to
    /// where they were last seen), and the closest it has been.
    pub stall: f64,
    best: f64,
    /// Which side of the player it closes in on (`flank`).
    pub slot: u8,
    /// The passenger's shooting from the window: seconds to the next round,
    /// rounds left in the burst, and the burst's aim error.
    fire_cd: f64,
    burst: u8,
    sway: (f64, f64),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum OfficerMode {
    /// Running at the player.
    Chase,
    /// Standing and shooting.
    Engage,
    /// Running back to the car to get in.
    Board,
    /// Down.
    Dead,
}

/// An officer on foot.
#[derive(Clone, Debug)]
pub struct Officer {
    pub id: u32,
    /// The car they came in.
    pub unit: u32,
    pub body: Character,
    pub health: f32,
    pub mode: OfficerMode,
    /// Seconds to the next shot, and rounds left in this burst.
    fire_cd: f64,
    burst: u8,
    /// Up (+) or down from level (rad), for the pose.
    pub pitch: f32,
    /// 0 lowered .. 1 shouldered, eased.
    pub raise: f32,
    /// Seconds since the last hit (a stagger), and since going down.
    pub hit_t: f64,
    pub dead_t: f64,
    /// How the body lies: head over heels and about the spine (rad), and
    /// which way round.
    pub lie: (f32, f32, bool),
    /// Sideways step while shooting, -1..1, and when it changes.
    strafe: f64,
    strafe_t: f64,
    /// The officer's own aim error this burst.
    sway: (f64, f64),
    /// Seconds since they last got closer to where they are going (the
    /// player, or their car's door), and the closest they have been.
    pub stall: f64,
    best: f64,
}

impl Officer {
    pub fn alive(&self) -> bool {
        self.mode != OfficerMode::Dead
    }

    /// The muzzle, roughly at the right shoulder pointing at `at`.
    pub fn muzzle(&self) -> DVec3 {
        let c = &self.body;
        let up = c.pos.normalize();
        let f = c.forward();
        let right = f.cross(up).normalize_or_zero();
        c.pos + up * 1.42 + right * 0.18 + f * 0.65
    }

    pub fn eye(&self) -> DVec3 {
        self.body.eye()
    }
}

/// Something the police did this step, for the game to act on.
#[derive(Copy, Clone, Debug)]
pub enum PoliceEvent {
    /// An officer fired: from the muzzle along `dir` (already scattered).
    /// The game traces it through the world and hurts what it meets.
    Shot { officer: u32, from: DVec3, dir: DVec3 },
    /// A car pulled up and its crew got out.
    Deployed { pos: DVec3 },
    /// A police car ran into a car (traffic, parked, a wreck or the player's):
    /// the impulse to give it, as the player's car gives traffic.
    Rammed { body: TrafficBody, speed: f64, velocity: DVec3, shove: DVec3 },
    /// The officers have the player in handcuffs.
    Busted,
}

/// The police near the player.
#[derive(Clone, Debug, Default)]
pub struct Force {
    pub units: Vec<Unit>,
    pub officers: Vec<Officer>,
    next_id: u32,
    /// 0..1: how far an arrest has got.
    pub arrest: f64,
    rng: u64,
}

impl Force {
    pub fn new(seed: u64) -> Self {
        Self { rng: seed | 1, ..Default::default() }
    }

    fn rand(&mut self) -> f64 {
        // xorshift64*
        let mut x = self.rng.max(1);
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Cars still after the player (not leaving).
    pub fn active_units(&self) -> usize {
        self.units.iter().filter(|u| u.mode != UnitMode::Leave).count()
    }

    pub fn unit(&self, id: u32) -> Option<&Unit> {
        self.units.iter().find(|u| u.id == id)
    }

    pub fn unit_mut(&mut self, id: u32) -> Option<&mut Unit> {
        self.units.iter_mut().find(|u| u.id == id)
    }

    pub fn officer_mut(&mut self, id: u32) -> Option<&mut Officer> {
        self.officers.iter_mut().find(|o| o.id == id)
    }

    /// Put a crewed car down at `pos` facing `yaw`, rolling at `speed`.
    pub fn spawn_unit(&mut self, pos: DVec3, yaw: f64, speed: f64) -> u32 {
        self.next_id += 1;
        let car = patrol_car(pos, yaw, speed);
        let id = self.next_id;
        // The next free side: behind first, then left and right.
        let slot = (0..3u8).find(|s| !self.units.iter().any(|u| u.mode == UnitMode::Pursue && u.slot == *s)).unwrap_or((id % 3) as u8);
        self.units.push(Unit { id, car, health: CAR_HEALTH, aboard: CREW, mode: UnitMode::Pursue, stuck: 0.0, stuck_from: pos, reverse: 0.0, rev_steer: 0.0, tries: 0, search: None, search_t: 0.0, mode_t: 0.0, controls: VehicleControls::default(), stall: 0.0, best: f64::MAX, slot, fire_cd: 2.0, burst: 3, sway: (0.0, 0.0) });
        id
    }

    /// Move a car that is getting nowhere to `pos`, facing `yaw` and rolling
    /// at `speed`: the game's catch-up, done where nobody sees it. It keeps
    /// its crew, hit points and damage; its stuck and progress checks start
    /// again.
    pub fn relocate_unit(&mut self, id: u32, pos: DVec3, yaw: f64, speed: f64) -> bool {
        let Some(u) = self.unit_mut(id) else { return false };
        if !pos.is_finite() || !yaw.is_finite() {
            return false;
        }
        let mut car = patrol_car(pos, yaw, speed);
        car.damage = u.car.damage;
        u.car = car;
        u.stuck = 0.0;
        u.stuck_from = pos;
        u.reverse = 0.0;
        u.tries = 0;
        u.stall = 0.0;
        u.best = f64::MAX;
        u.search = None;
        u.search_t = 0.0;
        true
    }

    /// An officer stuck on foot (behind a wall, or long lost) gets back in
    /// their car at once: the game's catch-up, done out of sight. The car
    /// then takes up the chase. Returns whether there was a car to get into.
    pub fn reboard_officer(&mut self, id: u32) -> bool {
        let Some(i) = self.officers.iter().position(|o| o.id == id && o.alive()) else { return false };
        let unit = self.officers[i].unit;
        let Some(u) = self.unit_mut(unit) else { return false };
        u.aboard = (u.aboard + 1).min(CREW);
        self.officers.remove(i);
        true
    }

    /// The police car `id` is stolen: it leaves the force with its damage,
    /// and anyone still aboard is pulled out onto the street beside the
    /// door `door` (planet frame), staggered, and goes after the thief on
    /// foot. Returns the car and how many were pulled out.
    pub fn take_unit<W: WorldQuery>(&mut self, id: u32, door: DVec3, world: &W) -> Option<(Vehicle, u8)> {
        let i = self.units.iter().position(|u| u.id == id)?;
        let u = self.units.remove(i);
        let up = u.car.up();
        let fwd = u.car.forward();
        let side = u.car.right() * if (door - u.car.pos).dot(u.car.right()) >= 0.0 { 1.0 } else { -1.0 };
        for k in 0..u.aboard {
            // Thrown clear of the door, a step apart, facing the thief.
            let at = door + side * (0.9 + 0.5 * k as f64) - fwd * (0.8 * k as f64);
            let at = character::safe_point(world, at).unwrap_or(at);
            self.next_id += 1;
            let mut body = Character::spawn(at, bearing(at, door));
            body.spawn_grace = 1.0;
            body.vel = side * 2.0 + up * 0.5;
            let jitter = self.rand();
            let mut o = new_officer(self.next_id, u.id, body, 1.5 + jitter);
            o.hit_t = 0.0;
            self.officers.push(o);
        }
        let mut car = u.car;
        car.police = true;
        car.siren = false;
        Some((car, u.aboard))
    }

    /// Everyone goes home: every car leaves and the officers get back in.
    pub fn stand_down(&mut self) {
        for u in &mut self.units {
            if u.mode != UnitMode::Leave {
                u.mode = UnitMode::Leave;
                u.mode_t = 0.0;
            }
        }
        for o in &mut self.officers {
            if o.alive() {
                o.mode = OfficerMode::Board;
            }
        }
        self.arrest = 0.0;
    }

    /// Clear everything at once (a respawn).
    pub fn clear(&mut self) {
        self.units.clear();
        self.officers.clear();
        self.arrest = 0.0;
    }

    /// The police cars as solid boxes, but for `skip`.
    pub fn bodies(&self, near: DVec3, radius: f64, skip: Option<u32>, out: &mut Vec<TrafficBody>) {
        for u in &self.units {
            if Some(u.id) == skip || (u.car.pos - near).length() > radius + u.car.half()[1] {
                continue;
            }
            out.push(unit_body(u));
        }
    }

    /// Whether any police can see the player now: a car with someone in it
    /// or an officer on foot, in range with a clear line, or right beside them.
    pub fn sees<W: ShotWorld>(&self, world: &W, q: &Quarry) -> bool {
        let target = q.chest();
        let look = |eye: DVec3, range: f64| {
            let d = (target - eye).length();
            d < SENSE || (d < range && clear_line(world, eye, target))
        };
        self.units.iter().any(|u| u.aboard > 0 && look(u.car.pos + u.car.up() * 1.3, SIGHT_CAR)) || self.officers.iter().any(|o| o.alive() && look(o.eye(), SIGHT_FOOT))
    }

    /// Advance the force by `dt`. `bodies` fills in the world's cars round a
    /// point (traffic, parked cars and wrecks), for the police cars to hit.
    pub fn step<W: PoliceWorld>(&mut self, dt: f64, world: &W, wx: &SurfaceWeather, q: &Quarry, bodies: &mut dyn FnMut(DVec3, f64, &mut Vec<TrafficBody>), events: &mut Vec<PoliceEvent>) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.25) } else { 0.0 };
        if dt <= 0.0 {
            return;
        }
        if q.stars == 0 {
            self.stand_down();
        }
        self.step_units(dt, world, wx, q, bodies, events);
        self.step_officers(dt, world, wx, q, events);
        self.step_arrest(dt, q, events);
        // Recall what is far off (from the player, and from where they were
        // last seen while that is being searched), the dead after a while,
        // and units that left and whose crew is back aboard once well away.
        let p = q.pos;
        let search = if q.stars > 0 { q.last_seen } else { None };
        let near = |at: DVec3| (at - p).length() < RECALL || search.is_some_and(|c| (at - c).length() < RECALL);
        self.officers.retain(|o| !(o.mode == OfficerMode::Dead && o.dead_t > BODY_TIME) && near(o.body.pos));
        let officers = &self.officers;
        self.units.retain(|u| {
            let d = (u.car.pos - p).length();
            let crew_out = officers.iter().any(|o| o.unit == u.id && o.alive());
            near(u.car.pos) && !(u.mode == UnitMode::Leave && !crew_out && d > 320.0)
        });
    }

    fn step_units<W: PoliceWorld>(&mut self, dt: f64, world: &W, wx: &SurfaceWeather, q: &Quarry, bodies: &mut dyn FnMut(DVec3, f64, &mut Vec<TrafficBody>), events: &mut Vec<PoliceEvent>) {
        let mut traffic = Vec::new();
        for k in 0..self.units.len() {
            let alive_crew = self.officers.iter().filter(|o| o.unit == self.units[k].id && o.alive()).count();
            let r1 = self.rand();
            let r2 = self.rand();
            let r3 = self.rand();
            // The world's cars, the other police cars and the player's car are
            // solid, and what the driver steers round.
            let pos = self.units[k].car.pos;
            let id = self.units[k].id;
            traffic.clear();
            bodies(pos, 40.0, &mut traffic);
            for o in &self.units {
                if o.id != id && (o.car.pos - pos).length() < 40.0 {
                    traffic.push(unit_body(o));
                }
            }
            if let Some(b) = q.car {
                if (b.pos - pos).length() < 40.0 {
                    traffic.push(b);
                }
            }
            let u = &mut self.units[k];
            u.mode_t += dt;
            let up = u.car.up();
            let to = q.pos - u.car.pos;
            let flat = to - up * to.dot(up);
            let dist = flat.length();
            // A car with nobody in it and nobody coming back stands where it is.
            let crewless = u.aboard == 0 && alive_crew == 0;
            // Whether the driver should weave round the cars ahead, and
            // whether the player's car is one of them (it is the target of a
            // ram from three stars).
            let mut weave = None;
            let controls = if crewless {
                VehicleControls { brake: if u.car.speed().abs() > 0.5 { 1.0 } else { 0.0 }, handbrake: true, ..Default::default() }
            } else {
                match u.mode {
                    UnitMode::Deployed => {
                        // Waiting for the crew; once they are all back in, the chase resumes.
                        if u.aboard as usize >= alive_crew.max(1) && u.mode_t > 1.0 {
                            u.mode = if q.stars == 0 { UnitMode::Leave } else { UnitMode::Pursue };
                            u.mode_t = 0.0;
                        }
                        VehicleControls { brake: if u.car.speed().abs() > 0.3 { 1.0 } else { 0.0 }, handbrake: true, ..Default::default() }
                    }
                    UnitMode::Leave if alive_crew > 0 => {
                        // The crew is still walking back.
                        VehicleControls { brake: if u.car.speed().abs() > 0.3 { 1.0 } else { 0.0 }, handbrake: true, ..Default::default() }
                    }
                    UnitMode::Leave => {
                        // Away from the player, along the road if there is one.
                        let away = u.car.pos + (u.car.pos - q.pos).normalize_or(u.car.forward()) * 300.0;
                        let aim = world.road_guide(u.car.pos, u.car.forward(), away, 25.0).unwrap_or(away);
                        weave = Some(false);
                        drive_toward(&u.car, aim, 14.0)
                    }
                    UnitMode::Pursue => {
                        let stopped_car = q.car.is_some() && q.speed() < CAR_STILL * 2.0;
                        let close = dist < if q.in_car() { 16.0 } else { DEPLOY };
                        if q.stars > 0 && close && (!q.in_car() || stopped_car) && q.seen && u.aboard > 0 {
                            // Pull up and let the crew out once stopped.
                            if u.car.speed().abs() < 1.6 {
                                u.mode = UnitMode::Deployed;
                                u.mode_t = 0.0;
                                events.push(PoliceEvent::Deployed { pos: u.car.pos });
                            }
                            VehicleControls { brake: 1.0, handbrake: u.car.speed().abs() > 3.0, ..Default::default() }
                        } else {
                            // Where to go: the player when seen, else round where they were last seen.
                            let goal = if q.seen {
                                q.pos
                            } else {
                                let centre = q.last_seen.unwrap_or(q.pos);
                                u.search_t -= dt;
                                let reached = u.search.is_some_and(|s| (s - u.car.pos).length() < 18.0);
                                if u.search.is_none() || reached || u.search_t <= 0.0 {
                                    let (e, n, _) = geo::enu(centre);
                                    let a = r1 * 2.0 * PI;
                                    let r = q.search_radius * 0.65 * r2.sqrt();
                                    u.search = Some(centre + (e * a.sin() + n * a.cos()) * r);
                                    u.search_t = 14.0;
                                }
                                u.search.unwrap_or(centre)
                            };
                            let gd = (goal - u.car.pos).length();
                            // Left far behind, it is driven harder to catch up.
                            let behind = ((dist - 90.0) / 150.0).clamp(0.0, 1.0);
                            let speed = (pursuit_speed(q.stars) * (1.0 + 0.2 * behind)).min(TOP_SPEED);
                            let look = (u.car.speed().abs() * 1.1).clamp(12.0, 32.0);
                            let road = world.road_guide(u.car.pos, u.car.forward(), goal, look);
                            // Straight at the goal when close, in plain view, or
                            // when the road would only lead away from it.
                            let away = road.is_some_and(|a| (a - u.car.pos).normalize_or_zero().dot((goal - u.car.pos).normalize_or_zero()) < -0.1);
                            let direct = gd < 45.0 || ((gd < 160.0 || (away && gd < 260.0)) && clear_line(world, u.car.pos + up * 1.2, goal + up * 1.0)) || (away && gd < 120.0);
                            let ram = q.in_car() && q.stars >= 3;
                            let (aim, want) = if direct {
                                // Lead a moving car a little, and ram it at three stars and up.
                                let lead = if q.seen { q.vel * (gd / 25.0).min(1.2) } else { DVec3::ZERO };
                                // Close in on its own side of the player: from
                                // behind, or alongside. Below three stars the
                                // flankers ride alongside; from three they
                                // close the gap and hit the side.
                                let side = flank(u.slot);
                                let offset = if !q.seen || side == 0.0 {
                                    DVec3::ZERO
                                } else if let Some(b) = q.car {
                                    let (e, n, _) = geo::enu(b.pos);
                                    let fwd = e * b.yaw.sin() + n * b.yaw.cos();
                                    let right = fwd.cross(b.pos.normalize()).normalize_or_zero();
                                    let gap = b.half[0] + u.car.half()[0] + 1.4;
                                    let width = if ram { gap * ((gd - 7.0) / 25.0).clamp(0.0, 1.0) } else { gap };
                                    right * side * width
                                } else {
                                    // On foot: come in from different directions.
                                    let across = flat.normalize_or_zero().cross(up);
                                    across * side * 9.0 * ((gd - DEPLOY) / 40.0).clamp(0.0, 1.0)
                                };
                                let want = if q.in_car() {
                                    if ram { speed } else { (q.speed() + (gd - 6.0).max(0.0) * 0.5).min(speed) }
                                } else {
                                    // Brake in time to pull up short of them.
                                    (2.0 * 4.5 * (gd - 15.0).max(0.0)).sqrt().clamp(2.5, speed)
                                };
                                (goal + lead + offset, want)
                            } else {
                                (road.unwrap_or(goal), speed)
                            };
                            weave = Some(!ram);
                            drive_toward(&u.car, aim, want)
                        }
                    }
                }
            };
            // Getting any closer? (Only a crewed car on the chase counts.)
            if u.mode == UnitMode::Pursue && u.aboard > 0 && q.stars > 0 {
                let target = if q.seen { q.pos } else { q.last_seen.unwrap_or(q.pos) };
                let d = (target - u.car.pos).length();
                if d < 45.0 || d < u.best - 6.0 {
                    u.best = d;
                    u.stall = 0.0;
                } else {
                    u.stall += dt;
                }
            } else {
                u.best = f64::MAX;
                u.stall = 0.0;
            }
            // Round the cars in the way.
            let controls = match weave {
                Some(avoid_player) => steer_clear(&u.car, controls, &traffic, avoid_player),
                None => controls,
            };
            // Stuck against something (pushing on but getting nowhere): back
            // out with the wheel the other way, then try again.
            let mut c = controls;
            if u.reverse > 0.0 {
                u.reverse -= dt;
                c = VehicleControls { throttle: 0.0, brake: 1.0, steer: u.rev_steer, handbrake: false };
                u.stuck = 0.0;
                u.stuck_from = u.car.pos;
            } else if c.throttle > 0.3 {
                u.stuck += dt;
                if u.stuck > 1.5 {
                    if (u.car.pos - u.stuck_from).length() < 3.0 {
                        u.tries = u.tries.saturating_add(1);
                        u.reverse = 1.6;
                        // Back away turning the other way from where it wants
                        // to go (so the nose swings towards it), or either way.
                        u.rev_steer = if c.steer.abs() > 0.15 { -c.steer.signum() } else if r1 < 0.5 { -1.0 } else { 1.0 };
                    }
                    else {
                        u.tries = 0;
                    }
                    u.stuck = 0.0;
                    u.stuck_from = u.car.pos;
                }
            } else {
                u.stuck = 0.0;
                u.stuck_from = u.car.pos;
            }
            u.controls = c;
            // The passenger fires from the window at a player in sight, from
            // three stars, in bursts.
            u.fire_cd -= dt;
            let target = q.chest();
            let window = u.car.pos + up * 1.3 + u.car.right() * if (target - u.car.pos).dot(u.car.right()) >= 0.0 { 0.95 } else { -0.95 };
            let drive_by = u.mode == UnitMode::Pursue && u.aboard >= 2 && q.stars >= DRIVE_BY_STARS && q.seen && dist < DRIVE_BY && dist > 4.0;
            if !drive_by {
                u.fire_cd = u.fire_cd.max(0.8);
                u.burst = 3;
            } else if u.fire_cd <= 0.0 && clear_line(world, window, target) {
                if u.burst == 3 {
                    u.sway = ((r2 - 0.5) * 2.0, (r3 - 0.5) * 2.0);
                }
                let aim = (target - window).normalize_or(u.car.forward());
                // Harder from a moving car: half as wide again.
                let rel = (u.car.vel - q.vel).length();
                let cone = spread(dist, rel, q.stars) * 1.5;
                let (e, n, _) = geo::enu(window);
                let off = (e * u.sway.0 + n * u.sway.1 + up * (r1 - 0.5)) * cone;
                events.push(PoliceEvent::Shot { officer: 0, from: window + aim * 0.4, dir: (aim + off).normalize_or(aim) });
                u.burst -= 1;
                if u.burst == 0 {
                    u.burst = 3;
                    u.fire_cd = 1.8 + r3 * 1.4;
                } else {
                    u.fire_cd = 0.18;
                }
            }
            let s = u.car.step(dt, &c, world, wx, &traffic);
            let mut shoves = Vec::new();
            for h in &s.traffic_hits {
                if h.body.kind == TrafficKind::Police {
                    shoves.push((h.body.index as u32, h.velocity, h.shove));
                } else {
                    events.push(PoliceEvent::Rammed { body: h.body, speed: h.speed, velocity: h.velocity, shove: h.shove });
                }
            }
            for (other, v, shove) in shoves {
                if let Some(o) = self.unit_mut(other) {
                    o.car.vel += v;
                    o.car.pos += shove;
                }
            }
        }
    }

    fn step_officers<W: PoliceWorld>(&mut self, dt: f64, world: &W, wx: &SurfaceWeather, q: &Quarry, events: &mut Vec<PoliceEvent>) {
        // Crews of cars that just pulled up get out, one each side.
        let deploy: Vec<(u32, DVec3, DVec3, DVec3, u8)> = self.units.iter().filter(|u| u.mode == UnitMode::Deployed && u.aboard > 0 && u.mode_t < 0.6).map(|u| (u.id, u.car.pos, u.car.right(), u.car.forward(), u.aboard)).collect();
        for (unit, pos, right, fwd, n) in deploy {
            for i in 0..n {
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                let half = crate::cars::player_geom(MODEL).half;
                let at = pos + right * side * (half[0] + 0.7) + fwd * (0.6 - 1.2 * (i / 2) as f64);
                let at = character::safe_point(world, at).unwrap_or(at);
                let yaw = bearing(at, q.pos);
                self.next_id += 1;
                let mut body = Character::spawn(at, yaw);
                body.spawn_grace = 1.0;
                let jitter = self.rand();
                self.officers.push(new_officer(self.next_id, unit, body, 1.2 + jitter));
            }
            if let Some(u) = self.unit_mut(unit) {
                u.aboard = 0;
            }
        }
        let shoot = shoots(q.stars);
        let target = q.chest();
        for k in 0..self.officers.len() {
            let (r1, r2, r3) = (self.rand(), self.rand(), self.rand());
            let unit_pos = self.unit(self.officers[k].unit).map(|u| (u.car.pos, u.car.right()));
            let o = &mut self.officers[k];
            o.hit_t += dt;
            if o.mode == OfficerMode::Dead {
                o.dead_t += dt;
                o.raise = 0.0;
                continue;
            }
            let pos = o.body.pos;
            let up = pos.normalize();
            let to = q.pos - pos;
            let dist = (to - up * to.dot(up)).length();
            // Decide what to do.
            let was = o.mode;
            // Back to the car when the stars are gone, or the player has
            // driven off or outrun them on foot. Officers whose car was
            // stolen or destroyed carry on on foot, and stand down where
            // they are once the stars clear (the game recalls them).
            let board = q.stars == 0 || (unit_pos.is_some() && ((q.in_car() && dist > REBOARD) || dist > REBOARD * 2.0 || (!q.seen && dist > REBOARD)));
            if board {
                o.mode = OfficerMode::Board;
            } else if o.mode == OfficerMode::Board {
                o.mode = OfficerMode::Chase;
            }
            let sight = q.seen && dist < ENGAGE && clear_line(world, o.eye(), target);
            if o.mode != OfficerMode::Board {
                let arrest_close = arrests(q.stars) && dist < 6.0 && !q.in_car();
                o.mode = if shoot && sight && !arrest_close { OfficerMode::Engage } else { OfficerMode::Chase };
            }
            if o.mode != was {
                o.best = f64::MAX;
                o.stall = 0.0;
            }
            let mut c = CharacterControls::default();
            let mut face = None;
            match o.mode {
                OfficerMode::Board => {
                    if let Some((car, right)) = unit_pos {
                        let door = car + right * if (pos - car).dot(right) >= 0.0 { 1.4 } else { -1.4 };
                        let d = (door - pos).length();
                        if d < 2.2 {
                            // In.
                            o.health = -1.0;
                        } else {
                            c.forward = 1.0;
                            c.sprint = d > 8.0;
                            c.heading = Some(bearing(pos, door));
                        }
                    }
                    o.raise = (o.raise - dt as f32 * 3.0).max(0.0);
                }
                OfficerMode::Chase => {
                    let goal = if q.seen || dist < SENSE { q.pos } else { q.last_seen.unwrap_or(q.pos) };
                    let gd = (goal - pos).length();
                    // Up to the player to cuff them, or within range to shoot.
                    let stop = if arrests(q.stars) && !q.in_car() { 0.9 } else if q.in_car() { 2.4 } else { 3.0 };
                    if gd > stop {
                        c.forward = 1.0;
                        c.sprint = gd > 10.0;
                        c.heading = Some(bearing(pos, goal));
                    }
                    face = Some(bearing(pos, goal));
                    o.raise = (o.raise - dt as f32 * 3.0).max(if shoot { 0.4 } else { 0.0 });
                }
                OfficerMode::Engage => {
                    // Side steps now and then, facing the player.
                    o.strafe_t -= dt;
                    if o.strafe_t <= 0.0 {
                        o.strafe = if r1 < 0.45 { 0.0 } else if r2 < 0.5 { -0.55 } else { 0.55 };
                        o.strafe_t = 1.2 + r3 * 1.8;
                    }
                    let b = bearing(pos, q.pos);
                    c.heading = Some(b);
                    c.right = o.strafe;
                    // Close the distance if far, back off if right on top.
                    c.forward = if dist > ENGAGE * 0.7 { 0.5 } else if dist < 4.0 { -0.5 } else { 0.0 };
                    c.hold_facing = true;
                    face = Some(b);
                    o.raise = (o.raise + dt as f32 * 4.0).min(1.0);
                    // Bursts of three.
                    o.fire_cd -= dt;
                    if o.fire_cd <= 0.0 && o.raise > 0.8 && o.hit_t > 0.5 {
                        if o.burst == 3 {
                            o.sway = ((r1 - 0.5) * 2.0, (r2 - 0.5) * 2.0);
                        }
                        let from = o.muzzle();
                        let aim = (target - from).normalize_or(o.body.forward());
                        let cone = spread(dist, q.speed(), q.stars);
                        let (e, n, _) = geo::enu(from);
                        // A burst wanders round one error, rather than each round at random.
                        let off = (e * o.sway.0 + n * o.sway.1 + up * (r3 - 0.5)) * cone;
                        let dir = (aim + off).normalize_or(aim);
                        events.push(PoliceEvent::Shot { officer: o.id, from, dir });
                        o.burst -= 1;
                        if o.burst == 0 {
                            o.burst = 3;
                            o.fire_cd = 1.4 + r3 * 1.2;
                        } else {
                            o.fire_cd = 0.16;
                        }
                    }
                }
                OfficerMode::Dead => {}
            }
            // A fresh hit staggers.
            if o.hit_t < 0.35 {
                c.forward *= 0.2;
                c.right *= 0.2;
                c.sprint = false;
            }
            o.body.health = character::MAX_HEALTH;
            let _ = o.body.step(dt, &c, world, wx);
            o.body.health = character::MAX_HEALTH;
            // Getting any closer to where they are going?
            let goal = match (o.mode, unit_pos) {
                (OfficerMode::Board, Some((car, _))) => Some(car),
                (OfficerMode::Chase, _) => Some(if q.seen { q.pos } else { q.last_seen.unwrap_or(q.pos) }),
                _ => None,
            };
            match goal {
                Some(g) => {
                    let d = (g - o.body.pos).length();
                    if d < 4.0 || d < o.best - 1.5 {
                        o.best = d;
                        o.stall = 0.0;
                    } else {
                        o.stall += dt;
                    }
                }
                None => {
                    o.best = f64::MAX;
                    o.stall = 0.0;
                }
            }
            if let Some(b) = face {
                o.body.yaw = crate::follow_angle(o.body.yaw, b, 10.0, dt).rem_euclid(2.0 * PI);
            }
            if o.mode == OfficerMode::Engage || o.raise > 0.0 {
                let eye = o.eye();
                let d = target - eye;
                o.pitch = (d.normalize_or_zero().dot(up)).clamp(-1.0, 1.0).asin() as f32;
            }
        }
        // Officers who reached their car get in.
        let mut boarded = Vec::new();
        self.officers.retain(|o| {
            if o.mode == OfficerMode::Board && o.health < 0.0 {
                boarded.push(o.unit);
                false
            } else {
                true
            }
        });
        for id in boarded {
            if let Some(u) = self.unit_mut(id) {
                u.aboard = (u.aboard + 1).min(CREW);
            }
        }
        // Keep the living apart.
        let n = self.officers.len();
        for i in 0..n {
            for j in i + 1..n {
                if !self.officers[i].alive() || !self.officers[j].alive() {
                    continue;
                }
                let d = self.officers[j].body.pos - self.officers[i].body.pos;
                let up = self.officers[i].body.pos.normalize();
                let flat = d - up * d.dot(up);
                let len = flat.length();
                if len < 0.75 && len > 1e-6 {
                    let push = flat / len * (0.75 - len) * 0.5;
                    self.officers[i].body.pos -= push;
                    self.officers[j].body.pos += push;
                }
            }
        }
    }

    fn step_arrest(&mut self, dt: f64, q: &Quarry, events: &mut Vec<PoliceEvent>) {
        if q.stars == 0 {
            self.arrest = 0.0;
            return;
        }
        let still = if q.in_car() { q.speed() < CAR_STILL } else { q.speed() < STILL };
        let reach = match q.car {
            Some(b) => b.half[0] + 1.3,
            None => ARREST_DIST,
        };
        let cuffing = arrests(q.stars) || (q.in_car() && q.stars <= 3);
        let close = self.officers.iter().any(|o| {
            o.alive() && o.hit_t > 1.0 && {
                let d = q.pos - o.body.pos;
                let up = q.pos.normalize();
                (d - up * d.dot(up)).length() < reach
            }
        });
        if cuffing && still && close {
            self.arrest += dt / ARREST_TIME;
            if self.arrest >= 1.0 {
                self.arrest = 0.0;
                events.push(PoliceEvent::Busted);
            }
        } else {
            self.arrest = (self.arrest - dt * 0.8).max(0.0);
        }
    }

    /// A bullet or blast fragment hits officer `id` for `amount` coming
    /// from `from`. Returns whether that killed them.
    pub fn hurt_officer(&mut self, id: u32, amount: f32, from: DVec3) -> Option<bool> {
        let r = self.rand();
        let o = self.officer_mut(id)?;
        if !o.alive() {
            return Some(false);
        }
        o.health -= amount;
        o.hit_t = 0.0;
        let away = (o.body.pos - from).normalize_or_zero();
        let up = o.body.pos.normalize();
        o.body.vel += (away - up * away.dot(up)) * (amount as f64 * 0.03).min(4.0);
        if o.health <= 0.0 {
            o.mode = OfficerMode::Dead;
            o.dead_t = 0.0;
            // Thrown back onto the back, or forward onto the face.
            let back = away.dot(o.body.forward()) < 0.0;
            o.lie = (if back { -1.57 } else { 1.57 }, (r as f32 - 0.5) * 0.6, r > 0.5);
            o.health = 0.0;
            return Some(true);
        }
        Some(false)
    }

    /// A police car takes `amount` of damage. Returns its health left.
    pub fn hurt_unit(&mut self, id: u32, amount: f32, push: DVec3) -> Option<f32> {
        let u = self.unit_mut(id)?;
        u.health -= amount;
        u.car.vel += push;
        u.car.damage.crumple = (u.car.damage.crumple + amount / CAR_HEALTH * 0.6).min(1.0);
        Some(u.health)
    }

    /// Take a police car out of the force (destroyed); the crew aboard die
    /// with it. Returns the car and how many were aboard.
    pub fn remove_unit(&mut self, id: u32) -> Option<(Vehicle, u8)> {
        let i = self.units.iter().position(|u| u.id == id)?;
        let u = self.units.remove(i);
        Some((u.car, u.aboard))
    }

    /// A car (the player's) moving with `vel`, its box at `pos`/`yaw`/`half`,
    /// runs into officers: who was hit and how hard (hit points).
    pub fn run_over(&mut self, pos: DVec3, yaw: f64, half: [f64; 2], vel: DVec3) -> Vec<(u32, f32, bool)> {
        let mut out = Vec::new();
        let up = pos.normalize();
        let (e, n, _) = geo::enu(pos);
        let fwd = e * yaw.sin() + n * yaw.cos();
        let right = fwd.cross(up).normalize_or_zero();
        let ids: Vec<u32> = self
            .officers
            .iter()
            .filter(|o| {
                let d = o.body.pos - pos;
                o.alive() && o.hit_t > 0.6 && d.dot(fwd).abs() < half[1] + 0.35 && d.dot(right).abs() < half[0] + 0.35 && d.dot(up).abs() < 2.0
            })
            .map(|o| o.id)
            .collect();
        for id in ids {
            let rel = self.officers.iter().find(|o| o.id == id).map_or(DVec3::ZERO, |o| vel - o.body.vel);
            let closing = (rel - up * rel.dot(up)).length();
            // (an officer running into a crawling car is not run down)
            if closing < 2.0 || (vel - up * vel.dot(up)).length() < 3.0 {
                continue;
            }
            let dmg = ((closing - 2.0) * 16.0) as f32;
            let from = pos - vel.normalize_or_zero() * 2.0;
            let killed = self.hurt_officer(id, dmg, from).unwrap_or(false);
            if let Some(o) = self.officer_mut(id) {
                o.body.vel += vel * 0.6 + up * (closing * 0.2).min(4.0);
            }
            out.push((id, dmg, killed));
        }
        out
    }

    /// The first living officer a ray meets within `max`: the distance and
    /// who (a capsule from the feet to the top of the head, as the crowd's).
    pub fn ray(&self, from: DVec3, dir: DVec3, max: f64) -> Option<(f64, u32)> {
        let mut best: Option<(f64, u32)> = None;
        let d = dir.normalize_or_zero().as_vec3();
        for o in self.officers.iter().filter(|o| o.alive()) {
            let up = o.body.pos.normalize();
            let rel = o.body.pos - from;
            let along = rel.dot(dir);
            if along < -1.0 || along > max + 2.0 || (rel - dir * along).length() > 2.5 {
                continue;
            }
            let a = (rel + up * 0.25).as_vec3();
            let b = (rel + up * 1.75).as_vec3();
            if let Some(t) = crate::pedestrians::ray_capsule(Vec3::ZERO, d, a, b, 0.3) {
                let t = t as f64;
                if t <= max && best.is_none_or(|(bt, _)| t < bt) {
                    best = Some((t, o.id));
                }
            }
        }
        best
    }
}

/// A patrol car at `pos` facing `yaw`, rolling at `speed`: the sedan in
/// police white, with its light bar.
fn patrol_car(pos: DVec3, yaw: f64, speed: f64) -> Vehicle {
    let mut car = Vehicle::spawn(MODEL, COLOUR, pos, yaw);
    car.vel = car.forward() * speed;
    car.police = true;
    car.arcade = false;
    car
}

/// An officer on foot, `id`, from car `unit`, first firing after `fire_cd`.
fn new_officer(id: u32, unit: u32, body: Character, fire_cd: f64) -> Officer {
    Officer { id, unit, body, health: OFFICER_HEALTH, mode: OfficerMode::Chase, fire_cd, burst: 3, pitch: 0.0, raise: 0.0, hit_t: 9.0, dead_t: 0.0, lie: (0.0, 0.0, false), strafe: 0.0, strafe_t: 0.0, sway: (0.0, 0.0), stall: 0.0, best: f64::MAX }
}

/// Weave round the cars ahead: the nearest one in the car's path, within a
/// couple of seconds and closing, has the wheel turned away from it (to the
/// side the driver wanted anyway when that is clear), and the throttle eased
/// if it is too close to get round. `avoid_player` counts the player's car
/// as an obstacle (it is the target of a ram otherwise).
pub fn steer_clear(car: &Vehicle, c: VehicleControls, obstacles: &[TrafficBody], avoid_player: bool) -> VehicleControls {
    let v = car.longitudinal();
    if v < 2.0 {
        return c;
    }
    let fwd = car.forward();
    let right = car.right();
    let half = car.half();
    let look = (v * 1.8).clamp(10.0, 45.0);
    // The nearest blocker: how far ahead, its offset across, how far apart
    // the two must pass, and where it is.
    let mut best: Option<(f64, f64, f64, DVec3)> = None;
    for b in obstacles {
        if b.kind == TrafficKind::Player && !avoid_player {
            continue;
        }
        let d = b.pos - car.pos;
        let along = d.dot(fwd);
        let across = d.dot(right);
        let (e, n, _) = geo::enu(b.pos);
        let bf = e * b.yaw.sin() + n * b.yaw.cos();
        // How far its box reaches across our path, whatever way it faces.
        let reach = b.half[0] * bf.dot(fwd).abs() + b.half[1] * bf.dot(right).abs();
        let clear = half[0] + reach + 0.7;
        if along < half[1] || along > look + b.half[1] || across.abs() > clear {
            continue;
        }
        // Moving away as fast as us (a car ahead in the same lane at speed) is no block.
        let closing = (car.vel - b.velocity).dot(fwd);
        if closing < 1.5 && along > half[1] + 6.0 {
            continue;
        }
        if best.is_none_or(|(a, _, _, _)| along < a) {
            best = Some((along, across, clear, b.pos));
        }
    }
    let Some((along, across, clear, at)) = best else { return c };
    // Pass on the side the driver is already heading for, unless the
    // blocker sits on that side.
    let want = if c.steer.abs() > 0.1 { c.steer.signum() } else if across >= 0.0 { -1.0 } else { 1.0 };
    let dir = if across.abs() < clear * 0.35 || across.signum() != want { want } else { -across.signum() };
    // Aim beside it, with room to spare; the nearer it is, the more that
    // aim wins over where the driver was going.
    let pass = at + right * (dir * (clear + 0.6)) - car.pos;
    let ang = pass.dot(right).atan2(pass.dot(fwd));
    let urgency = (1.0 - (along - half[1]) / look).clamp(0.0, 1.0);
    let w = (0.6 + urgency).min(1.0);
    let steer = (c.steer * (1.0 - w) + (ang * 2.5).clamp(-1.0, 1.0) * w).clamp(-1.0, 1.0);
    // Too close to swerve at this speed: ease off.
    let gap = along - half[1];
    let tight = gap < v * 0.6;
    VehicleControls { steer, throttle: if tight { c.throttle * 0.3 } else { c.throttle }, brake: if tight && gap < v * 0.35 { c.brake.max(0.4) } else { c.brake }, handbrake: false }
}

/// A police car as a solid box (`TrafficKind::Police`, the unit id in `index`).
pub fn unit_body(u: &Unit) -> TrafficBody {
    TrafficBody { kind: TrafficKind::Police, tile: geo::TileId::new(0, 0, 0), index: u.id as usize, model: u.car.model, colour: u.car.colour, pos: u.car.pos, yaw: u.car.yaw, half: u.car.half(), velocity: u.car.vel }
}

/// Whether nothing solid (a building, the ground) lies between `a` and `b`.
pub fn clear_line<W: ShotWorld>(world: &W, a: DVec3, b: DVec3) -> bool {
    let d = b - a;
    let len = d.length();
    if !(len > 0.5) {
        return true;
    }
    arms::cast(world, a, d / len, len, &[]).t >= len - 0.6
}

/// The bearing (radians from north, clockwise) from `a` to `b`.
pub fn bearing(a: DVec3, b: DVec3) -> f64 {
    let (e, n, _) = geo::enu(a);
    let d = b - a;
    d.dot(e).atan2(d.dot(n))
}

/// The pursuit driver: steer at `aim` and hold `want` m/s, slowing for
/// sharp turns and throwing the tail out with the handbrake through them.
pub fn drive_toward(car: &Vehicle, aim: DVec3, want: f64) -> VehicleControls {
    let up = car.up();
    let d = aim - car.pos;
    let d = d - up * d.dot(up);
    if d.length() < 0.5 {
        return VehicleControls { brake: 1.0, ..Default::default() };
    }
    let ang = d.dot(car.right()).atan2(d.dot(car.forward()));
    let v = car.longitudinal();
    let steer = (ang * 2.0).clamp(-1.0, 1.0);
    // Round a sharp bend at a sensible speed; turn on the spot-ish when the
    // aim is behind.
    let bend = (1.0 - ang.abs() / PI * 1.5).max(0.28);
    let want = (want * bend).max(if ang.abs() > 1.6 { 5.0 } else { 0.0 });
    let throttle = if v < want - 0.6 { 1.0 } else if v < want { 0.35 } else { 0.0 };
    let brake = if v > want + 0.8 && v > 1.0 { ((v - want) / 4.0).clamp(0.15, 1.0) } else { 0.0 };
    let handbrake = ang.abs() > 1.15 && v > 11.0;
    VehicleControls { throttle, brake, steer, handbrake }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::TileId;
    use crate::surface::Surface;
    use crate::surface::SurfaceHit;

    /// Flat grass at sea level, with one optional block of building.
    struct Flat {
        /// A wall: east-west extent and north-south extent (m) about the origin's ENU, any height.
        wall: Option<([f64; 2], [f64; 2])>,
    }

    fn origin() -> DVec3 {
        geo::lla_to_pos((-34.6f64).to_radians(), (-58.4f64).to_radians(), 0.0)
    }

    fn en(p: DVec3) -> (f64, f64) {
        let (e, n, _) = geo::enu(origin());
        let d = p - origin();
        (d.dot(e), d.dot(n))
    }

    fn at(east: f64, north: f64) -> DVec3 {
        let (e, n, _) = geo::enu(origin());
        let p = origin() + e * east + n * north;
        p.normalize() * geo::R
    }

    impl Flat {
        fn inside(&self, p: DVec3) -> bool {
            self.push(p, 0.0).is_some()
        }

        /// Out of the wall through its nearest face, for a body of radius `r`.
        fn push(&self, p: DVec3, r: f64) -> Option<DVec3> {
            let (x, y) = self.wall?;
            let (pe, pn) = en(p);
            if !(pe > x[0] - r && pe < x[1] + r && pn > y[0] - r && pn < y[1] + r) {
                return None;
            }
            let (e, n, _) = geo::enu(origin());
            let faces = [(x[0] - r - pe, e), (x[1] + r - pe, e), (y[0] - r - pn, n), (y[1] + r - pn, n)];
            let (d, axis) = faces.into_iter().min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))?;
            Some(axis * d)
        }
    }

    impl WorldQuery for Flat {
        fn surface_at(&self, _p: DVec3) -> Option<SurfaceHit> {
            Some(SurfaceHit { h: 0.0, kind: Surface::Asphalt, water: false, road: true, sidewalk: false, bridge: false })
        }
        fn building_push_sphere(&self, p: DVec3, r: f64) -> Option<DVec3> {
            self.push(p, r)
        }
        fn building_push_box(&self, p: DVec3, h: [f64; 2], _y: f64) -> Option<DVec3> {
            self.push(p, h[0].max(h[1]))
        }
        fn tree_push_sphere(&self, _p: DVec3, _r: f64) -> Option<DVec3> {
            None
        }
        fn tree_push_box(&self, _p: DVec3, _h: [f64; 2], _y: f64) -> Option<DVec3> {
            None
        }
    }

    impl ShotWorld for Flat {
        fn ground_alt(&self, _p: DVec3) -> Option<f64> {
            Some(0.0)
        }
        fn solid_at(&self, p: DVec3) -> Option<(TileId, usize)> {
            self.inside(p).then(|| (TileId::new(14, 0, 0), 0))
        }
    }

    impl PoliceWorld for Flat {
        fn road_guide(&self, _pos: DVec3, _fwd: DVec3, _target: DVec3, _look: f64) -> Option<DVec3> {
            None
        }
    }

    fn quarry(pos: DVec3, stars: u8) -> Quarry {
        Quarry { pos, vel: DVec3::ZERO, car: None, stars, seen: true, last_seen: Some(pos), search_radius: 120.0 }
    }

    fn no_bodies() -> impl FnMut(DVec3, f64, &mut Vec<TrafficBody>) {
        |_, _, out: &mut Vec<TrafficBody>| out.clear()
    }

    fn run(f: &mut Force, w: &Flat, q: &Quarry, secs: f64, ev: &mut Vec<PoliceEvent>) {
        let wx = SurfaceWeather::default();
        let mut b = no_bodies();
        for _ in 0..(secs * 30.0) as usize {
            f.step(1.0 / 30.0, w, &wx, q, &mut b, ev);
        }
    }

    #[test]
    fn the_stars_set_how_many_cars_and_how_they_treat_the_player() {
        assert_eq!((1..=5).map(units_for).collect::<Vec<_>>(), vec![1, 2, 3, 4, 6]);
        assert!(!shoots(1) && shoots(2) && shoots(5));
        assert!(arrests(1) && arrests(2) && !arrests(3));
        assert!(pursuit_speed(5) > pursuit_speed(1));
        assert!(spread(10.0, 0.0, 5) < spread(10.0, 0.0, 2), "more stars, better shots");
        assert!(spread(80.0, 7.0, 3) > spread(10.0, 0.0, 3), "far and moving is harder");
    }

    #[test]
    fn a_car_drives_to_a_player_on_foot_pulls_up_and_lets_its_crew_out() {
        let w = Flat { wall: None };
        let mut f = Force::new(7);
        // 150 m south, facing east: it has to turn to the player.
        f.spawn_unit(at(0.0, -150.0), PI / 2.0, 0.0);
        let q = quarry(at(0.0, 0.0), 1);
        let mut ev = Vec::new();
        run(&mut f, &w, &q, 30.0, &mut ev);
        let u = &f.units[0];
        let d = (u.car.pos - q.pos).length();
        assert!(d < DEPLOY + 6.0, "pulled up near the player: {d:.1} m");
        assert_eq!(u.mode, UnitMode::Deployed);
        assert!(ev.iter().any(|e| matches!(e, PoliceEvent::Deployed { .. })));
        assert_eq!(f.officers.len(), CREW as usize, "two officers out");
        assert!(u.car.pos.is_finite() && f.officers.iter().all(|o| o.body.pos.is_finite()));
    }

    #[test]
    fn officers_handcuff_a_player_who_stands_still_at_one_star() {
        let w = Flat { wall: None };
        let mut f = Force::new(3);
        f.spawn_unit(at(0.0, -60.0), 0.0, 0.0);
        let q = quarry(at(0.0, 0.0), 1);
        let mut ev = Vec::new();
        run(&mut f, &w, &q, 30.0, &mut ev);
        assert!(ev.iter().any(|e| matches!(e, PoliceEvent::Busted)), "busted");
        assert!(!ev.iter().any(|e| matches!(e, PoliceEvent::Shot { .. })), "one star: nobody shoots");
    }

    #[test]
    fn a_running_player_is_not_busted() {
        let w = Flat { wall: None };
        let mut f = Force::new(3);
        f.spawn_unit(at(0.0, -40.0), 0.0, 0.0);
        let mut q = quarry(at(0.0, 0.0), 1);
        q.vel = geo::enu(q.pos).0 * character::SPRINT;
        let mut ev = Vec::new();
        run(&mut f, &w, &q, 20.0, &mut ev);
        assert!(!ev.iter().any(|e| matches!(e, PoliceEvent::Busted)));
    }

    #[test]
    fn at_three_stars_officers_shoot_and_their_shots_go_at_the_player() {
        let w = Flat { wall: None };
        let mut f = Force::new(11);
        f.spawn_unit(at(0.0, -70.0), 0.0, 0.0);
        let q = quarry(at(0.0, 0.0), 3);
        let mut ev = Vec::new();
        run(&mut f, &w, &q, 25.0, &mut ev);
        let shots: Vec<_> = ev.iter().filter_map(|e| if let PoliceEvent::Shot { from, dir, .. } = e { Some((*from, *dir)) } else { None }).collect();
        assert!(shots.len() >= 6, "they fire bursts: {}", shots.len());
        // Each round goes within a few degrees of the player's chest.
        for (from, dir) in &shots {
            let to = (q.chest() - *from).normalize();
            assert!(dir.dot(to) > 0.98, "aimed at the player: {:.3}", dir.dot(to));
        }
        assert!(!ev.iter().any(|e| matches!(e, PoliceEvent::Busted)), "three stars: no arrest on foot");
    }

    #[test]
    fn a_wall_blocks_their_sight_and_their_shots() {
        // A block of building between them and the player.
        let w = Flat { wall: Some(([-30.0, 30.0], [-12.0, -6.0])) };
        let f = {
            let mut f = Force::new(5);
            f.spawn_unit(at(0.0, -40.0), 0.0, 0.0);
            f
        };
        let q = quarry(at(0.0, 0.0), 3);
        assert!(!f.sees(&w, &q), "the wall hides the player");
        let open = Flat { wall: None };
        assert!(f.sees(&open, &q));
        // Close enough to hear them, the wall does not matter.
        let mut near = Force::new(5);
        near.spawn_unit(at(0.0, -10.0), 0.0, 0.0);
        assert!(near.sees(&w, &q));
    }

    #[test]
    fn officers_go_down_to_rifle_rounds_and_the_dead_are_cleared() {
        let w = Flat { wall: None };
        let mut f = Force::new(9);
        f.spawn_unit(at(0.0, -20.0), 0.0, 0.0);
        let q = quarry(at(0.0, 0.0), 3);
        let mut ev = Vec::new();
        run(&mut f, &w, &q, 6.0, &mut ev);
        let id = f.officers.first().expect("crew out").id;
        let from = q.chest();
        assert_eq!(f.hurt_officer(id, arms::RIFLE.damage, from), Some(false));
        assert_eq!(f.hurt_officer(id, arms::RIFLE.damage, from), Some(false));
        assert_eq!(f.hurt_officer(id, arms::RIFLE.damage, from), Some(true), "three rounds");
        assert_eq!(f.hurt_officer(id, arms::RIFLE.damage, from), Some(false), "already down");
        // The ray finds the other officer but not the body.
        let other = f.officers.iter().find(|o| o.id != id).unwrap();
        let aim = (other.body.pos + other.body.pos.normalize() * 1.0 - from).normalize();
        assert_eq!(f.ray(from, aim, 100.0).map(|(_, who)| who), Some(other.id));
        run(&mut f, &w, &q, BODY_TIME + 1.0, &mut ev);
        assert!(f.officers.iter().all(|o| o.id != id), "the body is cleared");
    }

    #[test]
    fn when_the_stars_clear_the_crew_gets_back_in_and_the_car_leaves() {
        let w = Flat { wall: None };
        let mut f = Force::new(13);
        f.spawn_unit(at(0.0, -30.0), 0.0, 0.0);
        let mut q = quarry(at(0.0, 0.0), 2);
        q.vel = geo::enu(q.pos).0 * 3.0;
        let mut ev = Vec::new();
        run(&mut f, &w, &q, 8.0, &mut ev);
        assert!(!f.officers.is_empty(), "the crew got out");
        q.stars = 0;
        run(&mut f, &w, &q, 20.0, &mut ev);
        assert!(f.officers.is_empty(), "back in the car");
        assert!(f.units.iter().all(|u| u.mode == UnitMode::Leave && u.aboard == CREW));
        let before = (f.units[0].car.pos - q.pos).length();
        run(&mut f, &w, &q, 5.0, &mut ev);
        if let Some(u) = f.units.first() {
            assert!((u.car.pos - q.pos).length() > before, "driving away");
        }
    }

    #[test]
    fn a_car_chases_a_fleeing_car_and_rams_it_at_three_stars() {
        let w = Flat { wall: None };
        let mut f = Force::new(17);
        f.spawn_unit(at(0.0, -60.0), 0.0, 10.0);
        // The player's car rolling north slowly ahead of them.
        let mut pos = at(0.0, 0.0);
        let wx = SurfaceWeather::default();
        let mut rams = 0;
        let mut b = no_bodies();
        for _ in 0..(20.0 * 30.0) as usize {
            let north = geo::enu(pos).1;
            let vel = north * 8.0;
            pos = (pos + vel / 30.0).normalize() * geo::R;
            let body = TrafficBody { kind: TrafficKind::Player, tile: TileId::new(0, 0, 0), index: 0, model: 0, colour: [0.5; 3], pos, yaw: 0.0, half: crate::cars::player_geom(0).half, velocity: vel };
            let q = Quarry { pos, vel, car: Some(body), stars: 3, seen: true, last_seen: Some(pos), search_radius: 200.0 };
            let mut ev = Vec::new();
            f.step(1.0 / 30.0, &w, &wx, &q, &mut b, &mut ev);
            rams += ev.iter().filter(|e| matches!(e, PoliceEvent::Rammed { body, .. } if body.kind == TrafficKind::Player)).count();
        }
        assert!(rams > 0, "the police car caught up and hit the player's car");
    }

    #[test]
    fn a_stuck_car_backs_out() {
        // A wall right in front of the car, the player beyond it.
        let w = Flat { wall: Some(([-40.0, 40.0], [-31.0, -26.0])) };
        let mut f = Force::new(19);
        f.spawn_unit(at(0.0, -37.0), 0.0, 0.0);
        let q = quarry(at(0.0, 0.0), 2);
        let mut ev = Vec::new();
        let mut reversed = false;
        let wx = SurfaceWeather::default();
        let mut b = no_bodies();
        for _ in 0..(12.0 * 30.0) as usize {
            f.step(1.0 / 30.0, &w, &wx, &q, &mut b, &mut ev);
            reversed |= f.units[0].car.speed() < -0.5;
        }
        assert!(reversed, "it backed away from the wall");
    }

    #[test]
    fn a_car_getting_nowhere_is_flagged_and_moved_closer_drives_on() {
        // Boxed in behind a long wall: it backs out and tries again, but
        // never gets closer.
        let w = Flat { wall: Some(([-300.0, 300.0], [-31.0, -26.0])) };
        let mut f = Force::new(31);
        let id = f.spawn_unit(at(0.0, -60.0), 0.0, 0.0);
        let q = quarry(at(0.0, 0.0), 2);
        let mut ev = Vec::new();
        run(&mut f, &w, &q, 20.0, &mut ev);
        let u = f.unit(id).unwrap();
        assert!(u.stall > 8.0 || u.tries >= 2, "flagged as getting nowhere: stall {:.1} s, {} tries", u.stall, u.tries);
        // The game's catch-up puts it on the player's side of the wall; it
        // keeps its crew and hit points, and its checks start over.
        let health = u.health;
        assert!(f.relocate_unit(id, at(0.0, -20.0), 0.0, 8.0));
        let u = f.unit(id).unwrap();
        assert_eq!((u.stall, u.tries, u.aboard, u.health), (0.0, 0, CREW, health));
        run(&mut f, &w, &q, 10.0, &mut ev);
        assert!(ev.iter().any(|e| matches!(e, PoliceEvent::Deployed { .. })), "it reached the player and let its crew out");
    }

    #[test]
    fn an_officer_stuck_against_a_wall_stalls_and_can_get_back_in() {
        let w = Flat { wall: None };
        let mut f = Force::new(37);
        let id = f.spawn_unit(at(0.0, -40.0), 0.0, 0.0);
        let mut q = quarry(at(0.0, 0.0), 2);
        let mut ev = Vec::new();
        run(&mut f, &w, &q, 12.0, &mut ev);
        assert!(!f.officers.is_empty(), "the crew got out");
        // The player is now beyond a long wall the officers run straight into.
        let w = Flat { wall: Some(([-400.0, 400.0], [20.0, 24.0])) };
        q.pos = at(0.0, 70.0);
        q.last_seen = Some(q.pos);
        run(&mut f, &w, &q, 12.0, &mut ev);
        let stuck = f.officers.iter().find(|o| o.alive() && o.stall > 6.0).map(|o| o.id);
        let o = stuck.expect("an officer pinned at the wall is flagged");
        let aboard = f.unit(id).unwrap().aboard;
        assert!(f.reboard_officer(o));
        assert_eq!(f.unit(id).unwrap().aboard, aboard + 1, "back in the car");
        assert!(f.officers.iter().all(|x| x.id != o), "and off the street");
    }

    #[test]
    fn officers_head_back_to_the_car_once_the_player_is_out_of_sight() {
        let w = Flat { wall: None };
        let mut f = Force::new(41);
        f.spawn_unit(at(0.0, -40.0), 0.0, 0.0);
        let mut q = quarry(at(0.0, 0.0), 2);
        let mut ev = Vec::new();
        run(&mut f, &w, &q, 12.0, &mut ev);
        assert!(!f.officers.is_empty());
        // Gone round a corner 70 m off: not seen, beyond REBOARD.
        q.pos = at(70.0, 0.0);
        q.seen = false;
        q.last_seen = Some(at(0.0, 0.0));
        run(&mut f, &w, &q, 0.5, &mut ev);
        assert!(f.officers.iter().filter(|o| o.alive()).all(|o| o.mode == OfficerMode::Board), "they go back to the car to search");
    }

    #[test]
    fn the_players_car_knocks_officers_down() {
        let w = Flat { wall: None };
        let mut f = Force::new(23);
        f.spawn_unit(at(0.0, -20.0), 0.0, 0.0);
        let q = quarry(at(0.0, 0.0), 2);
        let mut ev = Vec::new();
        run(&mut f, &w, &q, 6.0, &mut ev);
        let o = f.officers.iter().find(|o| o.alive()).expect("an officer out").clone();
        let north = geo::enu(o.body.pos).1;
        let half = [0.4, 0.4];
        let slow = f.run_over(o.body.pos, 0.0, half, north * 1.0);
        assert!(slow.is_empty(), "a crawl does nothing");
        let hits = f.run_over(o.body.pos, 0.0, half, north * 15.0);
        assert!(hits.iter().any(|(id, dmg, killed)| *id == o.id && *dmg > 100.0 && *killed), "a fast car kills: {hits:?}");
    }

    fn parked(pos: DVec3, yaw: f64) -> TrafficBody {
        TrafficBody { kind: TrafficKind::Parked, tile: TileId::new(0, 0, 0), index: 0, model: 0, colour: [0.5; 3], pos, yaw, half: crate::cars::player_geom(0).half, velocity: DVec3::ZERO }
    }

    #[test]
    fn a_stolen_police_car_leaves_the_force_and_its_crew_chases_on_foot() {
        let w = Flat { wall: None };
        let mut f = Force::new(43);
        let id = f.spawn_unit(at(0.0, -10.0), 0.0, 0.0);
        let half = f.unit(id).unwrap().car.half();
        let door = at(-(half[0] + 0.7), -10.0);
        let (car, pulled) = f.take_unit(id, door, &w).expect("the car is there to take");
        assert!(car.police && !car.siren, "it keeps its light bar");
        assert_eq!(pulled, CREW, "both officers pulled out");
        assert!(f.units.is_empty(), "no longer a police unit");
        assert_eq!(f.officers.len(), CREW as usize);
        for o in &f.officers {
            assert!((o.body.pos - door).length() < 3.5, "out by the door");
            assert!(en(o.body.pos).0 < -half[0], "on the thief's side of the car");
        }
        // They go after the thief on foot, two stars: not frozen without a car.
        let mut q = quarry(at(0.0, 40.0), 2);
        let before: Vec<f64> = f.officers.iter().map(|o| (o.body.pos - q.pos).length()).collect();
        let mut ev = Vec::new();
        run(&mut f, &w, &q, 4.0, &mut ev);
        for (o, b) in f.officers.iter().zip(before) {
            assert!(o.mode != OfficerMode::Board, "no car to go back to");
            assert!((o.body.pos - q.pos).length() < b - 8.0, "running at the player");
        }
        // The stars clear: they stand down where they are.
        q.stars = 0;
        run(&mut f, &w, &q, 2.0, &mut ev);
        assert!(f.officers.iter().all(|o| o.mode == OfficerMode::Board && o.body.pos.is_finite()));
        assert!(f.take_unit(id, door, &w).is_none(), "taken once");
    }

    #[test]
    fn the_passenger_fires_from_a_pursuing_car_from_three_stars() {
        let w = Flat { wall: None };
        let wx = SurfaceWeather::default();
        for stars in [2u8, 3] {
            let mut f = Force::new(47);
            f.spawn_unit(at(0.0, -40.0), 0.0, 14.0);
            let mut pos = at(0.0, 0.0);
            let mut shots = Vec::new();
            let mut b = no_bodies();
            for _ in 0..(10.0 * 30.0) as usize {
                let vel = geo::enu(pos).1 * 14.0;
                pos = (pos + vel / 30.0).normalize() * geo::R;
                let body = TrafficBody { kind: TrafficKind::Player, tile: TileId::new(0, 0, 0), index: 0, model: 0, colour: [0.5; 3], pos, yaw: 0.0, half: crate::cars::player_geom(0).half, velocity: vel };
                let q = Quarry { pos, vel, car: Some(body), stars, seen: true, last_seen: Some(pos), search_radius: 200.0 };
                let mut ev = Vec::new();
                f.step(1.0 / 30.0, &w, &wx, &q, &mut b, &mut ev);
                for e in ev {
                    if let PoliceEvent::Shot { from, dir, .. } = e {
                        shots.push((from, dir, q.chest()));
                    }
                }
            }
            assert!(f.officers.is_empty(), "nobody got out of a moving chase");
            if stars < DRIVE_BY_STARS {
                assert!(shots.is_empty(), "two stars: no shooting from the car");
                continue;
            }
            assert!(shots.len() >= 3, "a burst from the window: {}", shots.len());
            for (from, dir, chest) in &shots {
                assert!(dir.dot((*chest - *from).normalize()) > 0.95, "at the player's car");
            }
        }
    }

    #[test]
    fn a_police_car_steers_round_a_car_stopped_in_its_way() {
        let w = Flat { wall: None };
        let mut f = Force::new(53);
        f.spawn_unit(at(0.0, -110.0), 0.0, 16.0);
        // A car stopped square across the lane, between the police and the player.
        let block = parked(at(0.0, -60.0), 0.0);
        let q = quarry(at(0.0, 0.0), 1);
        let wx = SurfaceWeather::default();
        let mut b = move |p: DVec3, r: f64, out: &mut Vec<TrafficBody>| {
            out.clear();
            if (block.pos - p).length() < r + 5.0 {
                out.push(block);
            }
        };
        let mut ev = Vec::new();
        for _ in 0..(20.0 * 30.0) as usize {
            f.step(1.0 / 30.0, &w, &wx, &q, &mut b, &mut ev);
        }
        let hits = ev.iter().filter(|e| matches!(e, PoliceEvent::Rammed { body, .. } if body.kind == TrafficKind::Parked)).count();
        assert_eq!(hits, 0, "it went round, not through");
        assert!(ev.iter().any(|e| matches!(e, PoliceEvent::Deployed { .. })), "and reached the player");
    }

    #[test]
    fn a_car_searching_far_from_the_player_is_not_recalled() {
        let w = Flat { wall: None };
        let mut f = Force::new(61);
        // The player slipped 900 m away; the car searches where they were seen.
        f.spawn_unit(at(0.0, -150.0), 0.0, 0.0);
        let mut q = quarry(at(900.0, 0.0), 2);
        q.seen = false;
        q.last_seen = Some(at(0.0, 0.0));
        let mut ev = Vec::new();
        run(&mut f, &w, &q, 3.0, &mut ev);
        assert_eq!(f.units.len(), 1, "still searching the circle");
        // Once the stars clear, it is far off and goes.
        q.stars = 0;
        run(&mut f, &w, &q, 0.5, &mut ev);
        assert!(f.units.is_empty());
    }

    #[test]
    fn the_cars_close_in_from_behind_and_both_sides() {
        let mut f = Force::new(59);
        for k in 0..3 {
            f.spawn_unit(at(k as f64 * 10.0, -100.0), 0.0, 0.0);
        }
        let mut sides: Vec<f64> = f.units.iter().map(|u| flank(u.slot)).collect();
        sides.sort_by(f64::total_cmp);
        assert_eq!(sides, vec![-1.0, 0.0, 1.0]);
    }

    #[test]
    fn the_driver_swerves_round_what_is_ahead_and_ignores_what_is_behind() {
        let mut car = Vehicle::spawn(MODEL, COLOUR, at(0.0, 0.0), 0.0);
        car.vel = car.forward() * 20.0;
        let go = VehicleControls { throttle: 1.0, ..Default::default() };
        // Dead ahead: a swerve one way or the other.
        let ahead = steer_clear(&car, go, &[parked(at(0.0, 18.0), PI / 2.0)], true);
        assert!(ahead.steer.abs() > 0.3, "swerves: {}", ahead.steer);
        // A little to the right: round it on the left.
        let right = steer_clear(&car, go, &[parked(at(1.2, 18.0), 0.0)], true);
        assert!(right.steer < -0.2, "passes on the left: {}", right.steer);
        // Behind, or well off to the side: nothing to do.
        assert_eq!(steer_clear(&car, go, &[parked(at(0.0, -12.0), 0.0)], true).steer, 0.0);
        assert_eq!(steer_clear(&car, go, &[parked(at(8.0, 18.0), 0.0)], true).steer, 0.0);
        // The player's car is not dodged when it is to be rammed.
        let mut p = parked(at(0.0, 18.0), 0.0);
        p.kind = TrafficKind::Player;
        assert_eq!(steer_clear(&car, go, &[p], false).steer, 0.0);
    }

    #[test]
    fn the_driver_steers_toward_its_aim() {
        let car = Vehicle::spawn(MODEL, COLOUR, at(0.0, 0.0), 0.0);
        let right = drive_toward(&car, at(20.0, 20.0), 15.0);
        let left = drive_toward(&car, at(-20.0, 20.0), 15.0);
        assert!(right.steer > 0.5 && left.steer < -0.5, "{} {}", right.steer, left.steer);
        assert!(right.throttle > 0.0);
        let mut fast = car.clone();
        fast.vel = fast.forward() * 30.0;
        assert!(drive_toward(&fast, at(0.0, 50.0), 10.0).brake > 0.0, "too fast: brake");
    }
}
