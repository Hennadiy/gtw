//! The law in the running game: the wanted stars, the police who answer
//! them, getting busted or wasted, and the ammunition and first-aid kits
//! lying about the streets.
//!
//! The models are `wanted.rs` (stars, crimes, losing the police),
//! `police.rs` (patrol cars and officers) and `pickups.rs` (what lies where).
//! This is where they meet the game, through the systems the player already
//! uses:
//!
//! * crimes come from the crowd's witnesses and the weapons
//!   (`handle_crowd_events`, `firefight.rs`), and from hurting the police;
//! * police cars are `Vehicle`s and officers are `Character`s on the same
//!   world queries; police cars are solid to the player's car and body, and
//!   the player's car to them; their rams shove traffic as the player's do;
//! * officers' rounds are traced with the weapons' own ray (`Game::trace`)
//!   through cars, walls and the ground, and hurt the player on foot, or
//!   through the glass in a car; the player's rounds and blasts hurt
//!   officers and police cars, which burn and go up as traffic does;
//! * sirens and engines go into the ground mix, gunshots and the pickup
//!   chime are synthesiser events; police and pickups go on the minimap;
//! * a stopped police car can be taken like any other car
//!   (`steal_police_car`): it leaves the force with its light bar, its crew
//!   is pulled out, and in it the horn switches the siren.
//!
//! Busted: an officer cuffs a player standing still beside them (one or two
//! stars, or a stopped car at up to three). The spare rounds are taken and
//! the player is let go nearby. Wasted: dying with or without the police.
//! Either clears the stars and sends the police home.

use crate::geo;
use crate::i18n::t;
use crate::pickups::{self, Kind, PickupWorld};
use crate::police::{self, Force, PoliceEvent, Quarry};
use crate::render::Inst;
use crate::wanted::{self, Crime, Wanted, WantedEvent};
use crate::world::{TrafficBody, TrafficKind};
use crate::{audio, avatar, cars, crash, menu, render, Game, Mode};
use glam::{DVec3, Mat4, Vec3};

/// The big words across the screen.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Banner {
    Wasted,
    Busted,
}

/// The law's part of the game's state.
pub(crate) struct Law {
    pub wanted: Wanted,
    pub force: Force,
    pub pickups: pickups::Pickups,
    /// Seconds to the next car sent, the next sight check, the next
    /// pickup placement, and the next crowd alarm.
    spawn_t: f64,
    sight_t: f64,
    pickup_t: f64,
    alarm_t: f64,
    /// Seconds since gunfire was last counted as a crime, and a police
    /// car last rammed.
    gunfire_t: f64,
    ram_t: f64,
    /// When shooting at the police last counted as a crime (a burst into a
    /// police car is one offence, not one per round).
    assault_t: f64,
    /// Seconds to the next look for police getting nowhere (`police_catch_up`).
    catchup_t: f64,
    /// A car has been sent since the stars last came on.
    dispatched: bool,
    /// A car has come within sight range of the search since the stars
    /// came on: until then the stars cannot cool inside the circle.
    arrived: bool,
    /// What to show across the screen, and since when.
    pub banner: Option<(Banner, f64)>,
    /// The `--police` script: its step and when the step began.
    pub script: Option<(u32, f64)>,
    pub stats: Stats,
}

#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct Stats {
    pub units: u32,
    pub deployed: u32,
    pub shots: u32,
    pub hits_on_player: u32,
    pub officers_down: u32,
    pub cars_destroyed: u32,
    pub busted: u32,
    pub wasted: u32,
    pub pickups: u32,
    pub lost: u32,
    /// Cars moved closer, and officers put back in their car, out of sight.
    pub relocated: u32,
    pub reboarded: u32,
    /// Police cars the player took.
    pub stolen: u32,
}

/// The player takes a police car from within this far of its sides (m),
/// going no faster than `STEAL_SPEED` (m/s).
const STEAL_REACH: f64 = 1.6;
const STEAL_SPEED: f64 = 4.0;

impl Law {
    pub fn new(script: bool) -> Self {
        Self { wanted: Wanted::default(), force: Force::new(0x9e37_79b9_7f4a_7c15), pickups: Default::default(), spawn_t: 2.0, sight_t: 0.0, pickup_t: 0.0, alarm_t: 0.0, gunfire_t: 0.0, ram_t: 0.0, assault_t: -10.0, catchup_t: 1.0, dispatched: false, arrived: false, banner: None, script: script.then_some((0, 0.0)), stats: Stats::default() }
    }
}

/// The world as pickups see it: its ground, pavements and buildings.
struct Ground<'a>(&'a crate::world::World);

impl PickupWorld for Ground<'_> {
    fn ground(&self, p: DVec3) -> Option<(f64, bool)> {
        let (lat, lon, _) = geo::pos_to_lla(p);
        self.0.surface(lat, lon).map(|s| (s.h, s.water))
    }
    fn kerb(&self, p: DVec3, reach: f32) -> Option<DVec3> {
        self.0.kerb_spot(p, reach)
    }
    fn solid(&self, p: DVec3) -> bool {
        self.0.solid_at(p).is_some()
    }
}

impl Game {
    /// Commit a crime at `at`: the stars may go up.
    pub(crate) fn crime(&mut self, c: Crime, at: DVec3) {
        if c == Crime::ShootPolice {
            if self.real - self.law.assault_t < 2.0 && self.law.wanted.stars() >= 2 {
                return;
            }
            self.law.assault_t = self.real;
        }
        if let Some(stars) = self.law.wanted.commit(c, at) {
            if self.law.script.is_some() {
                println!("police [{:.1}s]: {stars} star(s)", self.real);
            }
        }
    }

    /// A shot fired by the player: a crime where people or police are about.
    pub(crate) fn law_gunfire(&mut self, at: DVec3) {
        let police_near = self.law.force.units.iter().any(|u| (u.car.pos - at).length() < 120.0) || self.law.force.officers.iter().any(|o| o.alive() && (o.body.pos - at).length() < 100.0);
        if police_near {
            // They heard that.
            if self.law.wanted.stars() == 0 {
                self.crime(Crime::Witness, at);
            }
        } else if self.world.crowd_level > 0.02 && self.real - self.law.gunfire_t > 0.25 {
            self.law.gunfire_t = self.real;
            self.crime(Crime::Gunfire, at);
        }
    }

    /// The player as the police see them.
    fn quarry(&self) -> Quarry {
        let w = &self.law.wanted;
        let base = |pos: DVec3, vel: DVec3, car: Option<TrafficBody>| Quarry { pos, vel, car, stars: w.stars(), seen: w.seen, last_seen: w.last_seen, search_radius: w.search_radius() };
        match (self.mode, self.vehicle.as_ref()) {
            (Mode::Drive, Some(v)) => base(v.pos, v.vel, Some(TrafficBody { kind: TrafficKind::Player, tile: geo::TileId::new(0, 0, 0), index: 0, model: v.model, colour: v.colour, pos: v.pos, yaw: v.yaw, half: v.half(), velocity: v.vel })),
            _ => base(self.character.pos, self.character.vel, None),
        }
    }

    /// Once a frame on the ground: the stars, the police, and the pickups.
    pub(crate) fn step_law(&mut self, dt: f64) {
        if !(dt > 0.0) {
            return;
        }
        self.step_police_script();
        // Dead in the car (shot through the glass): out and wasted.
        if self.mode == Mode::Drive && self.character.health <= 0.0 {
            self.wasted();
        }
        let q0 = self.quarry();
        // Can they see the player? (Not every frame: a sight line is a march.)
        self.law.sight_t -= dt;
        if self.law.sight_t <= 0.0 {
            self.law.sight_t = 0.2;
            // Just after the stars go up, before any car is about, the call
            // has given them a fix on the player.
            let fix = self.law.wanted.since_raised < 10.0 && !self.law.dispatched;
            let seen = fix || self.law.force.sees(&self.world, &q0);
            let at = q0.pos;
            if let Some(c) = self.law.wanted.last_seen {
                self.law.arrived |= self.law.force.units.iter().any(|u| (u.car.pos - c).length() < police::SIGHT_CAR);
            }
            // Nobody has got there yet: the player cannot hide from police who
            // have not come looking (leaving the circle still works).
            let inside = self.law.wanted.last_seen.is_some_and(|c| (c - at).length() < self.law.wanted.search_radius());
            let mut ev = Vec::new();
            if !seen && inside && !self.law.arrived && self.law.wanted.active() {
                self.law.wanted.since_raised += 0.2;
            } else {
                self.law.wanted.step(0.2, seen, at, &mut ev);
            }
            for e in ev {
                self.wanted_event(e);
            }
        }
        self.dispatch(dt);
        // The force.
        let q = self.quarry();
        let wx = self.ground_weather();
        let mut events = Vec::new();
        {
            let world = &self.world;
            let wrecks = &self.arms.wrecks;
            let last = if self.mode == Mode::Drive { None } else { self.last_car.as_ref() };
            let mut bodies = |p: DVec3, r: f64, out: &mut Vec<TrafficBody>| {
                world.traffic_bodies_near(p, r, out);
                crate::firefight::wrecks_as_bodies(wrecks, p, r, out);
                if let Some(v) = last.filter(|v| (v.pos - p).length() < r + 6.0) {
                    out.push(TrafficBody { kind: TrafficKind::Player, tile: geo::TileId::new(0, 0, 0), index: 0, model: v.model, colour: v.colour, pos: v.pos, yaw: v.yaw, half: v.half(), velocity: v.vel });
                }
            };
            self.law.force.step(dt, world, &wx, &q, &mut bodies, &mut events);
        }
        for e in events {
            self.police_event(e);
        }
        self.law.catchup_t -= dt;
        if self.law.catchup_t <= 0.0 {
            self.law.catchup_t = 1.0;
            self.police_catch_up();
        }
        // Recall cars that left, and cars boxed in for good, once nobody is
        // looking (dispatch sends another in place of a boxed-in one).
        let cam = self.cam_pos;
        let world = &self.world;
        let officers = &self.law.force.officers;
        self.law.force.units.retain(|u| {
            let gone = u.mode == police::UnitMode::Leave || (u.tries >= 3 && u.mode == police::UnitMode::Pursue);
            let d = (u.car.pos - cam).length();
            let unseen = !world.in_view(u.car.pos - cam, 4.0) || (u.tries >= 6 && d > 60.0);
            !(gone && !officers.iter().any(|o| o.unit == u.id && o.alive()) && d > if u.tries >= 3 { 40.0 } else { 90.0 } && unseen)
        });
        // Officers whose car was taken or destroyed walk off once nobody
        // looks: as soon as the stars clear, or when left far behind.
        let stars = self.law.wanted.stars();
        let focus = self.focus_pos();
        let units: Vec<u32> = self.law.force.units.iter().map(|u| u.id).collect();
        self.law.force.officers.retain(|o| {
            if units.contains(&o.unit) {
                return true;
            }
            let gone = stars == 0 || !o.alive() || (o.body.pos - focus).length() > 150.0;
            let d = (o.body.pos - cam).length();
            !(gone && d > 30.0 && !world.in_view(o.body.pos - cam, 2.0))
        });
        // The player's car runs officers down.
        if self.mode == Mode::Drive {
            if let Some((pos, yaw, half, vel)) = self.vehicle.as_ref().map(|v| (v.pos, v.yaw, v.half(), v.vel)) {
                for (id, _dmg, killed) in self.law.force.run_over(pos, yaw, half, vel) {
                    self.officer_hurt(id, killed, pos);
                    if let Some(a) = &self.audio {
                        a.event(audio::Event::Crash(0.6));
                        a.event(audio::Event::Voice { kind: audio::VoiceKind::Scream, gain: 0.8, pan: 0.0 });
                    }
                }
            }
        }
        // The crowd stops and watches the police.
        self.law.alarm_t -= dt;
        if self.law.alarm_t <= 0.0 {
            self.law.alarm_t = 3.0;
            let spots: Vec<DVec3> = self.law.force.units.iter().filter(|u| u.mode != police::UnitMode::Leave).map(|u| u.car.pos).take(3).collect();
            for p in spots {
                self.world.crowd_police(p);
            }
        }
        self.step_pickups(dt);
    }

    fn wanted_event(&mut self, e: WantedEvent) {
        match e {
            WantedEvent::Lost => {
                self.law.force.stand_down();
                self.law.stats.lost += 1;
                self.status = t!("police.lost").into();
                self.status_until = self.real + 3.5;
                self.flash.push((t!("police.lost").to_string(), self.real));
                if self.law.script.is_some() {
                    println!("police [{:.1}s]: lost them", self.real);
                }
            }
            WantedEvent::Searching => {
                self.status = t!("police.searching").into();
                self.status_until = self.real + 2.5;
            }
            WantedEvent::Spotted => {
                self.status = t!("police.spotted").into();
                self.status_until = self.real + 2.0;
            }
        }
    }

    /// The police car the player could take from where they stand: the
    /// nearest stopped or crawling one with a side within reach.
    pub(crate) fn police_car_in_reach(&self) -> Option<u32> {
        let p = self.character.pos;
        self.law
            .force
            .units
            .iter()
            .filter(|u| u.car.vel.length() < STEAL_SPEED)
            .map(|u| {
                let d = p - u.car.pos;
                let h = u.car.half();
                let x = (d.dot(u.car.right()).abs() - h[0]).max(0.0);
                let z = (d.dot(u.car.forward()).abs() - h[1]).max(0.0);
                ((x * x + z * z).sqrt(), d.dot(u.car.up()).abs(), u.id)
            })
            .filter(|(gap, dy, _)| *gap < STEAL_REACH && *dy < 2.5)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, _, id)| id)
    }

    /// Take the police car in reach: anyone in it is pulled out, it is the
    /// player's car from now on (light bar and siren included), and it is a
    /// crime. Returns whether there was one to take.
    pub(crate) fn steal_police_car(&mut self) -> bool {
        let Some(id) = self.police_car_in_reach() else { return false };
        let door = self.character.pos;
        let Some((v, pulled)) = self.law.force.take_unit(id, door, &self.world) else { return false };
        let at = v.pos;
        self.enter_car(v);
        self.crime(Crime::StealPolice, at);
        self.law.stats.stolen += 1;
        self.status = if pulled > 0 { t!("police.car_stolen_crew") } else { t!("police.car_stolen") }.into();
        self.status_until = self.real + 3.0;
        if pulled > 0 {
            if let Some(a) = &self.audio {
                a.event(audio::Event::Voice { kind: audio::VoiceKind::Scream, gain: 0.7, pan: 0.0 });
            }
        }
        if self.law.script.is_some() {
            println!("police [{:.1}s]: stole a police car, {pulled} officer(s) pulled out", self.real);
        }
        true
    }

    /// Send cars until the stars' number is out; send home what is too many.
    fn dispatch(&mut self, dt: f64) {
        let stars = self.law.wanted.stars();
        if stars == 0 {
            self.law.dispatched = false;
            self.law.arrived = false;
        }
        let want = police::units_for(stars);
        let active = self.law.force.active_units();
        self.law.spawn_t -= dt;
        if active > want {
            // The farthest go home.
            let p = self.focus_pos();
            let mut ids: Vec<(f64, u32)> = self.law.force.units.iter().filter(|u| u.mode != police::UnitMode::Leave).map(|u| ((u.car.pos - p).length(), u.id)).collect();
            ids.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (_, id) in ids.into_iter().take(active - want) {
                if let Some(u) = self.law.force.unit_mut(id) {
                    u.mode = police::UnitMode::Leave;
                }
            }
            return;
        }
        if active >= want || self.law.spawn_t > 0.0 {
            return;
        }
        let Some((pos, yaw)) = self.police_spawn_spot() else {
            self.law.spawn_t = 1.0;
            return;
        };
        self.law.force.spawn_unit(pos, yaw, 12.0);
        self.law.dispatched = true;
        self.law.stats.units += 1;
        // Faster as the stars climb.
        self.law.spawn_t = 6.0 - 0.8 * stars as f64;
        if self.law.script.is_some() {
            println!("police [{:.1}s]: a car is coming from {:.0} m", self.real, (pos - self.focus_pos()).length());
        }
    }

    /// Police who are getting nowhere catch up, where the camera cannot see
    /// it happen. A car boxed in, lost in the road network, or left far
    /// behind is moved to a road 70-150 m from the player (or from where they
    /// were last seen), nearer than it was and facing them. An officer stuck
    /// on foot (against a wall, or running back to a car they cannot reach)
    /// gets back in the car, which then takes up the chase.
    fn police_catch_up(&mut self) {
        let stars = self.law.wanted.stars();
        if stars == 0 {
            return;
        }
        let cam = self.cam_pos;
        let unseen = |w: &crate::world::World, p: DVec3, near: f64| {
            let d = (p - cam).length();
            d > 260.0 || (d > near && !w.in_view(p - cam, 4.0))
        };
        let seen = self.law.wanted.seen;
        let target = if seen { self.focus_pos() } else { self.law.wanted.last_seen.unwrap_or(self.focus_pos()) };
        let reach = if seen { 60.0 } else { self.law.wanted.search_radius() + 40.0 };
        // Officers first: one back in the car frees it to drive.
        let stuck: Vec<u32> = self
            .law
            .force
            .officers
            .iter()
            .filter(|o| o.alive() && unseen(&self.world, o.body.pos, 30.0))
            .filter(|o| {
                let d = (o.body.pos - self.focus_pos()).length();
                (o.mode == police::OfficerMode::Board && o.stall > 4.0) || (o.mode == police::OfficerMode::Chase && o.stall > 6.0 && d > 12.0)
            })
            .map(|o| o.id)
            .collect();
        for id in stuck {
            if self.law.force.reboard_officer(id) {
                self.law.stats.reboarded += 1;
                if self.law.script.is_some() {
                    println!("police [{:.1}s]: an officer got back in the car", self.real);
                }
            }
        }
        // Then the cars: at most one a second, the worst first.
        let mut worst: Option<(f64, u32, f64)> = None;
        for u in &self.law.force.units {
            if u.mode != police::UnitMode::Pursue || u.aboard == 0 {
                continue;
            }
            let d = (u.car.pos - target).length();
            let stuck = u.tries >= 2 || (u.stall > 8.0 && d > reach) || d > 320.0;
            if !stuck || !unseen(&self.world, u.car.pos, 40.0) {
                continue;
            }
            let how = u.stall + u.tries as f64 * 5.0 + d / 50.0;
            if worst.is_none_or(|w| how > w.0) {
                worst = Some((how, u.id, d));
            }
        }
        let Some((_, id, d)) = worst else { return };
        let Some((pos, yaw)) = self.catch_up_spot(target, 70.0, 150.0, d - 30.0) else { return };
        let speed = police::pursuit_speed(stars) * 0.5;
        if self.law.force.relocate_unit(id, pos, yaw, speed) {
            self.law.stats.relocated += 1;
            if self.law.script.is_some() {
                println!("police [{:.1}s]: a car caught up from {d:.0} m to {:.0} m", self.real, (pos - target).length());
            }
        }
    }

    /// A road spot `min`..`max` metres from `centre`, out of the camera's
    /// view, clear of traffic and closer to it than `closer` metres, facing
    /// it; without roads, open dry ground.
    fn catch_up_spot(&mut self, centre: DVec3, min: f64, max: f64, closer: f64) -> Option<(DVec3, f64)> {
        let cam = self.cam_pos;
        let face = |p: DVec3, yaw: f64| {
            // The road's own heading, the way that points at the player.
            let want = police::bearing(p, centre);
            let d = (want - yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            if d.abs() > std::f64::consts::FRAC_PI_2 { (yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) } else { yaw }
        };
        let hidden = |w: &crate::world::World, p: DVec3| (p - cam).length() > 40.0 && !w.in_view(p - cam, 4.0);
        for _ in 0..10 {
            let pick = self.rng.f() as f64;
            let Some((p, yaw)) = self.world.road_spawn(centre, min, max, pick) else { break };
            if (p - centre).length() > closer || !hidden(&self.world, p) {
                continue;
            }
            let mut near = Vec::new();
            self.world.traffic_bodies_near(p, 9.0, &mut near);
            if !near.is_empty() || self.law.force.units.iter().any(|u| (u.car.pos - p).length() < 9.0) {
                continue;
            }
            return Some((p, face(p, yaw)));
        }
        let (e, n, _) = geo::enu(centre);
        for _ in 0..8 {
            let a = self.rng.f() as f64 * std::f64::consts::TAU;
            let r = min + (max - min) * self.rng.f() as f64;
            let p = centre + (e * a.sin() + n * a.cos()) * r;
            let Some(s) = self.world.surface_at(p + p.normalize() * 50.0) else { continue };
            let p = p.normalize() * (geo::R + s.h);
            if s.water || self.world.solid_at(p + p.normalize() * 1.0).is_some() || (p - centre).length() > closer || !hidden(&self.world, p) {
                continue;
            }
            return Some((p, police::bearing(p, centre)));
        }
        None
    }

    /// Where a police car comes in: on a road 140-260 m off, out of sight if
    /// it can be; without roads (open country, a test world), on open ground.
    fn police_spawn_spot(&mut self) -> Option<(DVec3, f64)> {
        // Round the player, or, while they are hiding, round where they were
        // last seen: a fresh car must not find them by luck.
        let centre = match (self.law.wanted.searching(), self.law.wanted.last_seen) {
            (true, Some(p)) => p,
            _ => self.focus_pos(),
        };
        let cam = self.cam_pos;
        let mut fallback = None;
        for _ in 0..6 {
            let pick = self.rng.f() as f64;
            let Some((p, yaw)) = self.world.road_spawn(centre, 140.0, 260.0, pick) else { break };
            // Not on top of a car on the road (it would be boxed in at once).
            let mut near = Vec::new();
            self.world.traffic_bodies_near(p, 9.0, &mut near);
            if !near.is_empty() {
                continue;
            }
            // The road's way that points towards the player.
            let want = police::bearing(p, centre);
            let off = (want - yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            let yaw = if off.abs() > std::f64::consts::FRAC_PI_2 { (yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) } else { yaw };
            if !self.world.in_view(p - cam, 4.0) {
                return Some((p, yaw));
            }
            fallback.get_or_insert((p, yaw));
        }
        if fallback.is_some() {
            return fallback;
        }
        let (e, n, _) = geo::enu(centre);
        for _ in 0..8 {
            let a = self.rng.f() as f64 * std::f64::consts::TAU;
            let p = centre + (e * a.sin() + n * a.cos()) * 170.0;
            let Some(s) = self.world.surface_at(p + p.normalize() * 50.0) else { continue };
            let p = p.normalize() * (geo::R + s.h);
            if s.water || self.world.solid_at(p + p.normalize() * 1.0).is_some() {
                continue;
            }
            return Some((p, police::bearing(p, centre)));
        }
        None
    }

    fn police_event(&mut self, e: PoliceEvent) {
        match e {
            PoliceEvent::Shot { officer, from, dir } => self.police_shot(officer, from, dir),
            PoliceEvent::Deployed { pos } => {
                self.law.stats.deployed += 1;
                self.world.crowd_police(pos);
                if self.law.script.is_some() {
                    println!("police [{:.1}s]: officers out {:.0} m away", self.real, (pos - self.focus_pos()).length());
                }
            }
            PoliceEvent::Rammed { body, speed, velocity, shove } => {
                match body.kind {
                    TrafficKind::Moving | TrafficKind::Parked => self.world.hit_traffic(&body, speed, shove, velocity),
                    TrafficKind::Player => {
                        let car = if self.mode == Mode::Drive { self.vehicle.as_mut() } else { self.last_car.as_mut() };
                        if let Some(v) = car {
                            v.vel += velocity;
                            v.pos += shove;
                        }
                        if speed > 3.0 && self.real - self.law.ram_t > 0.6 {
                            self.law.ram_t = self.real;
                            if let Some(a) = &self.audio {
                                a.event(audio::Event::Crash((speed / 9.0).clamp(0.3, 1.6) as f32));
                            }
                            if self.mode == Mode::Drive {
                                self.flash.push((t!("police.rammed").to_string(), self.real));
                            }
                        }
                    }
                    TrafficKind::Wreck => {
                        if let Some(w) = self.arms.wrecks.get_mut(body.index) {
                            w.vel += velocity * 0.3;
                            w.resting = false;
                        }
                    }
                    TrafficKind::Police => {}
                }
            }
            PoliceEvent::Busted => self.busted(),
        }
    }

    /// An officer's round: traced through the world, it hurts the player if
    /// it reaches them first.
    fn police_shot(&mut self, _officer: u32, from: DVec3, dir: DVec3) {
        self.law.stats.shots += 1;
        let range = 160.0;
        let hit = self.trace_with(from, dir, range, false, false);
        // The player: a capsule on foot, the car's box (and the driver
        // behind the glass) when driving.
        let player = match (self.mode, self.vehicle.as_ref()) {
            (Mode::Drive, Some(v)) => {
                let b = crate::arms::CarBox { pos: v.pos, yaw: v.yaw, half: v.half(), height: cars::height(v.model) as f64 };
                let c = crate::arms::cast(&self.world, from, dir, hit.t, &[b]);
                (c.what == crate::arms::Struck::Car(0)).then_some(c.t)
            }
            _ => {
                let c = &self.character;
                let up = c.pos.normalize();
                let a = (c.pos + up * 0.25 - from).as_vec3();
                let b = (c.pos + up * 1.75 - from).as_vec3();
                crate::pedestrians::ray_capsule(Vec3::ZERO, dir.as_vec3(), a, b, 0.32).map(|t| t as f64).filter(|t| *t <= hit.t)
            }
        };
        let right = self.audio_right(self.cam_pos);
        let (gain, pan) = audio::emitter_gain_pan(self.cam_pos, right, from);
        let near = (1.0 - (self.cam_pos - from).length() as f32 / 60.0).clamp(0.0, 1.0);
        if let Some(a) = &self.audio {
            a.event(audio::Event::Gunshot { gain: gain * 0.85, pan, near: near * 0.8 });
        }
        self.world.crowd_gunfire(from);
        // The muzzle flash and a tracer now and then.
        {
            let r = &mut self.rng;
            self.arms.fx.push((from, render::Particle { life: 0.05, size0: 0.16, size1: 0.3, kind: crash::FLASH, alpha: 1.3, ..Default::default() }));
            if r.f() < 0.35 {
                let t = player.unwrap_or(hit.t);
                let speed = 300.0f32;
                self.arms.fx.push((from + dir, render::Particle { vel: (dir.as_vec3() * speed).into(), life: (t as f32 / speed).clamp(0.02, 0.6), size0: 0.045, size1: 0.045, kind: crash::SPARK, alpha: 1.0, seed: r.f(), ..Default::default() }));
            }
        }
        let stars = self.law.wanted.stars();
        match player {
            Some(t) => {
                let at = from + dir * t;
                let dmg = police::damage(stars.max(1));
                let driving = self.mode == Mode::Drive;
                if driving {
                    // The body takes the round; one in three or so comes through the glass.
                    self.glass_and_sparks_at(at, -dir.as_vec3());
                    if let Some(v) = self.vehicle.as_mut() {
                        v.damage.crumple = (v.damage.crumple + 0.006).min(1.0);
                    }
                    if self.rng.f() < 0.35 {
                        self.character.hurt(dmg * 0.8);
                        self.player_hit();
                    }
                } else {
                    self.character.hurt(dmg);
                    let up = self.character.pos.normalize();
                    let away = dir - up * dir.dot(up);
                    self.character.vel += away * 0.35;
                    self.player_hit();
                }
                if let Some(a) = &self.audio {
                    a.event(audio::Event::BulletHit { metal: driving, gain: 1.0, pan: 0.0 });
                }
            }
            None => self.round_lands(&hit, dir),
        }
    }

    fn player_hit(&mut self) {
        self.law.stats.hits_on_player += 1;
        self.flash.push((t!("police.hit").to_string(), self.real));
    }

    /// Sparks off sheet metal (the player's car under fire).
    fn glass_and_sparks_at(&mut self, at: DVec3, n: Vec3) {
        let r = &mut self.rng;
        for _ in 0..4 {
            self.arms.fx.push((at, render::Particle { vel: ((n + r.dir() * 0.8).normalize_or(n) * r.range(3.0, 8.0)).into(), life: r.range(0.1, 0.3), size0: 0.035, size1: 0.01, kind: crash::SPARK, drag: 0.6, alpha: 0.95, seed: r.f(), ..Default::default() }));
        }
    }

    /// Where a police round that missed lands: a spit of grit, sparks off a car.
    fn round_lands(&mut self, hit: &crate::firefight::Trace, dir: DVec3) {
        use crate::firefight::Target;
        let metal = matches!(hit.what, Target::Car(_) | Target::Wreck(_) | Target::OwnCar | Target::CopCar(_));
        if matches!(hit.what, Target::Nothing) {
            return;
        }
        let n = hit.normal.as_vec3();
        let up = hit.pos.normalize().as_vec3();
        let r = &mut self.rng;
        for _ in 0..4 {
            let d = (n + r.dir() * 0.7 - dir.as_vec3() * 0.3).normalize_or(up);
            let kind = if metal { crash::SPARK } else { crash::DUST };
            self.arms.fx.push((hit.pos, render::Particle { vel: (d * r.range(1.5, 5.0)).into(), life: if metal { r.range(0.1, 0.3) } else { r.range(0.5, 1.2) }, size0: 0.04, size1: if metal { 0.01 } else { r.range(0.2, 0.45) }, kind, drag: 2.5, buoy: 0.05, seed: r.f(), alpha: r.range(0.35, 0.6), ..Default::default() }));
        }
        if let Some(a) = &self.audio {
            let right = self.audio_right(self.cam_pos);
            let (gain, pan) = audio::emitter_gain_pan(self.cam_pos, right, hit.pos);
            if gain > 0.15 {
                a.event(audio::Event::BulletHit { metal, gain, pan });
            }
        }
    }

    /// An officer was hurt by the player (shot, blasted or run down).
    pub(crate) fn officer_hurt(&mut self, id: u32, killed: bool, at: DVec3) {
        if killed {
            self.law.stats.officers_down += 1;
            if let Some(o) = self.law.force.officers.iter().find(|o| o.id == id) {
                let p = o.body.pos;
                self.law.pickups.drop_at(p, Kind::Rifle, pickups::OFFICER_DROP);
            }
            self.crime(Crime::KillPolice, at);
            self.status = t!("police.officer_down").into();
            self.status_until = self.real + 2.0;
            if self.law.script.is_some() {
                println!("police [{:.1}s]: officer down", self.real);
            }
        } else {
            self.crime(Crime::ShootPolice, at);
        }
    }

    /// A police car out of hit points catches fire (or goes up at once):
    /// it becomes a burning wreck and whoever is aboard dies with it.
    pub(crate) fn ignite_police_car(&mut self, id: u32, now: bool) -> Option<usize> {
        let (car, aboard) = self.law.force.remove_unit(id)?;
        let fuse = if now { 0.0 } else { crate::arms::CAR_FUSE.0 };
        let mut w = crate::arms::Wreck::burning(car.model, car.colour, car.pos, car.yaw, car.vel, fuse);
        w.by_player = true;
        self.law.stats.cars_destroyed += 1;
        let at = car.pos;
        self.crime(Crime::WreckPolice, at);
        for _ in 0..aboard {
            self.crime(Crime::KillPolice, at);
        }
        if !now {
            self.status = t!("arms.car_on_fire").into();
            self.status_until = self.real + 2.5;
        }
        Some(self.add_wreck(w))
    }

    /// Busted: the spare rounds are taken, the stars clear, and the player is
    /// let go nearby.
    pub(crate) fn busted(&mut self) {
        self.law.stats.busted += 1;
        if self.law.script.is_some() {
            println!("police [{:.1}s]: busted", self.real);
        }
        if self.mode == Mode::Drive {
            self.exit_car();
        }
        for w in [crate::arms::Weapon::Rifle, crate::arms::Weapon::Bazooka] {
            self.arms.arsenal.reserve[w.index()] = 0;
        }
        self.arms.arsenal.select(crate::arms::Weapon::Fists);
        self.law.wanted.clear();
        self.law.force.clear();
        let at = self.character.pos;
        self.character.respawn_near(&self.world, at);
        self.character.respawns = self.character.respawns.saturating_sub(1);
        self.law.banner = Some((Banner::Busted, self.real));
        self.status = t!("police.busted_hint").into();
        self.status_until = self.real + 5.0;
    }

    /// Wasted: the body died (it has already been moved to a safe place).
    pub(crate) fn wasted(&mut self) {
        self.law.stats.wasted += 1;
        if self.law.script.is_some() {
            println!("police [{:.1}s]: wasted", self.real);
        }
        if self.mode == Mode::Drive {
            self.exit_car();
            let at = self.character.pos;
            self.character.respawn_near(&self.world, at);
        }
        self.law.wanted.clear();
        self.law.force.clear();
        self.law.banner = Some((Banner::Wasted, self.real));
    }

    /// Place the pickups round the player, and take one in reach.
    fn step_pickups(&mut self, dt: f64) {
        self.law.pickups.step(dt);
        self.law.pickup_t -= dt;
        let focus = self.focus_pos();
        if self.law.pickup_t <= 0.0 {
            self.law.pickup_t = 0.5;
            self.law.pickups.refresh(&Ground(&self.world), focus, self.real);
        }
        let (pos, extra) = match (self.mode, self.vehicle.as_ref()) {
            (Mode::Drive, Some(v)) => (v.pos, v.half()[1]),
            (Mode::Walk, _) if self.character.car_bailout.is_none() => (self.character.pos, 0.0),
            _ => return,
        };
        let Some(s) = self.law.pickups.in_reach(pos, extra) else { return };
        let mut health = self.character.health;
        let given = pickups::give(s.kind, s.amount, &mut self.arms.arsenal, &mut health);
        self.character.health = health;
        let Some(n) = given else { return };
        self.law.pickups.take(&s, self.real);
        self.law.stats.pickups += 1;
        self.status = match s.kind {
            Kind::Rifle => t!("pickup.rifle", n),
            Kind::Rockets => t!("pickup.rockets", n),
            Kind::Health => t!("pickup.health", n),
        }
        .to_string();
        self.status_until = self.real + 2.5;
        if let Some(a) = &self.audio {
            a.event(audio::Event::Pickup(1.0));
        }
        if self.law.script.is_some() {
            println!("police [{:.1}s]: picked up {n} ({:?})", self.real, s.kind);
        }
    }

    /// The police cars as solid boxes for the player's car and body.
    pub(crate) fn police_bodies(&self, near: DVec3, radius: f64, out: &mut Vec<TrafficBody>) {
        self.law.force.bodies(near, radius, None, out);
    }

    /// The player's car hit police car `id`: it is shoved, and ramming the
    /// police is a crime.
    pub(crate) fn rammed_police(&mut self, id: u32, speed: f64, velocity: DVec3, shove: DVec3) {
        if let Some(u) = self.law.force.unit_mut(id) {
            u.car.vel += velocity;
            u.car.pos += shove;
        }
        if speed > 4.0 && self.real - self.law.ram_t > 1.0 {
            self.law.ram_t = self.real;
            let at = self.focus_pos();
            self.crime(Crime::RamPolice, at);
            if speed > 12.0 {
                if let Some(h) = self.law.force.hurt_unit(id, ((speed - 12.0) * 4.0) as f32, DVec3::ZERO) {
                    if h <= 0.0 {
                        self.ignite_police_car(id, false);
                    }
                }
            }
        }
    }

    /// Police cars, their light bars and officers, and the pickups, for the
    /// instanced-solid pass; the bars' and pickups' glow for the light pass.
    pub(crate) fn law_instances(&self, cam: DVec3, insts: &mut Vec<(u32, Inst)>, lights: &mut Vec<crate::airfield::Light>) {
        let fixed = |m: Mat4, mesh: u32, tint: [f32; 3], insts: &mut Vec<(u32, Inst)>| insts.push((mesh, Inst { m: crate::inst_rows(m), tint: [tint[0], tint[1], tint[2], 0.0], ext: [0.0, 1.0, 0.0, 0.0] }));
        let night = |p: DVec3| geo::enu(p).2.dot(self.sun_dir()) < 0.04;
        for u in &self.law.force.units {
            if (u.car.pos - cam).length() > 1200.0 {
                continue;
            }
            let Some(geom) = self.car_geom.get(u.car.model as usize) else { continue };
            crate::car_instances(cam, &u.car, geom, night(u.car.pos), insts);
            let on = u.mode != police::UnitMode::Leave && (u.aboard > 0 || self.law.force.officers.iter().any(|o| o.unit == u.id && o.alive()));
            light_bar(cam, &u.car, on, insts, lights);
        }
        // A police car the player took (the car itself is drawn with the player's).
        if crate::car_drawn(self.mode) {
            if let Some(v) = self.vehicle.as_ref().or(self.last_car.as_ref()).filter(|v| v.police && (v.pos - cam).length() < 1200.0) {
                light_bar(cam, v, v.siren, insts, lights);
            }
        }
        for o in &self.law.force.officers {
            let d = (o.body.pos - cam).length();
            if d > 300.0 {
                continue;
            }
            let c = &o.body;
            if !o.alive() {
                let fall = (o.dead_t / 0.45).clamp(0.0, 1.0) as f32;
                let rig = avatar::struck(&avatar::Struck { spin: o.lie.0 * fall, roll: o.lie.1 * fall, air: 0.0, crouch: 0.0, stand: 1.0 - fall, t: o.dead_t as f32, mirror: o.lie.2 });
                avatar::instances(cam, c.pos, c.yaw, &rig, police::STYLE, insts);
                continue;
            }
            let up = c.pos.normalize();
            let forward = c.forward();
            let left = up.cross(forward).normalize_or_zero();
            let armed = police::shoots(self.law.wanted.stars()) || o.raise > 0.05;
            let aim = armed.then_some(avatar::Aim { weapon: avatar::Held::Rifle, pitch: o.pitch, raise: o.raise, punch: 0.0 });
            let motion = avatar::Motion { phase: c.gait_phase(), speed: c.speed(), forward: c.vel.dot(forward), side: c.vel.dot(left), vertical: c.vel.dot(up), air: c.air, time: self.real + o.id as f64 * 0.7, aim, ..Default::default() };
            let rig = avatar::pose(&motion);
            avatar::instances(cam, c.pos, c.yaw, &rig, police::STYLE, insts);
            if let Some(aim) = aim {
                let m = avatar::weapon_mount(&rig, &aim);
                let at = crate::firefight::body_to_planet(c.pos, c.yaw, m.transform_point3(Vec3::ZERO));
                let axis = |v: Vec3| (crate::firefight::body_to_planet(c.pos, c.yaw, m.transform_point3(v)) - at).normalize_or_zero();
                let (l, u, f) = (axis(Vec3::X), axis(Vec3::Y), axis(Vec3::Z));
                let basis = Mat4::from_cols(l.as_vec3().extend(0.0), u.as_vec3().extend(0.0), f.as_vec3().extend(0.0), (at - cam).as_vec3().extend(1.0));
                insts.push((crate::arms::MESH_RIFLE, Inst { m: crate::inst_rows(basis), tint: [0.0; 4], ext: [0.0, 1.0, 0.0, 2.0] }));
            }
        }
        // The pickups: a crate turning and bobbing over the pavement, glowing
        // in its colour.
        for s in &self.law.pickups.near {
            let d = (s.pos - cam).length();
            if d > 260.0 {
                continue;
            }
            let up = s.pos.normalize();
            let (e, n, _) = geo::enu(s.pos);
            let spin = self.real * 1.6 + (s.id % 97) as f64;
            let f = e * spin.sin() + n * spin.cos();
            let r = f.cross(up).normalize_or_zero();
            let bob = 0.55 + 0.08 * (self.real * 2.2 + (s.id % 13) as f64).sin();
            let o = s.pos + up * bob - cam;
            let basis = Mat4::from_cols(r.as_vec3().extend(0.0), up.as_vec3().extend(0.0), f.as_vec3().extend(0.0), o.as_vec3().extend(1.0));
            let size = match s.kind {
                Kind::Rifle => Vec3::new(0.3, 0.16, 0.2),
                Kind::Rockets => Vec3::new(0.45, 0.14, 0.14),
                Kind::Health => Vec3::new(0.24, 0.24, 0.12),
            };
            fixed(basis * Mat4::from_scale(size), cars::M_CUBE, s.kind.colour(), insts);
            if s.kind == Kind::Health {
                // A white cross on its face.
                for sc in [Vec3::new(0.16, 0.05, 0.125), Vec3::new(0.05, 0.16, 0.125)] {
                    fixed(basis * Mat4::from_scale(sc), cars::M_CUBE, [0.9, 0.9, 0.9], insts);
                }
            }
            if lights.len() < render::MAX_DYN_LIGHTS && d < 160.0 {
                let c = s.kind.srgb();
                lights.push(crate::airfield::Light { pos: o.as_vec3().into(), inten: 70.0, dir: [0.0; 3], spread: 0.0, col: [c[0], c[1], c[2], 3], fx: [0, 0, 255, 1] });
            }
        }
    }

    /// The sirens and the police engines, for the ground mix.
    pub(crate) fn law_audio(&self, sirens: &mut Vec<DVec3>, traffic: &mut Vec<audio::Emitter>) {
        for u in &self.law.force.units {
            let speed = u.car.vel.length() as f32;
            if u.mode != police::UnitMode::Leave && (u.aboard > 0 || u.mode == police::UnitMode::Deployed) {
                sirens.push(u.car.pos);
            }
            if speed > 0.4 {
                traffic.push(audio::Emitter { pos: u.car.pos, kind: audio::EmitterKind::Traffic, speed, load: u.controls.throttle as f32 });
            }
        }
        // The player's own police car, siren on: the nearest of all.
        if let Some(v) = self.vehicle.as_ref().or(self.last_car.as_ref()).filter(|v| v.police && v.siren) {
            sirens.insert(0, v.pos);
        }
    }

    /// In a police car the horn switches the siren and the light bar
    /// instead. Returns whether it did.
    pub(crate) fn toggle_siren(&mut self) -> bool {
        if self.mode != Mode::Drive {
            return false;
        }
        let Some(v) = self.vehicle.as_mut().filter(|v| v.police) else { return false };
        v.siren = !v.siren;
        self.status = if v.siren { t!("ground.siren_on") } else { t!("ground.siren_off") }.into();
        self.status_until = self.real + 1.5;
        true
    }

    /// Minimap marks: police (flashing), pickups, and the search circle.
    pub(crate) fn law_blips(&self) -> crate::minimap::Blips {
        let mut b = crate::minimap::Blips::default();
        let flash = (self.real * 3.0).fract() < 0.5;
        for u in &self.law.force.units {
            let (lat, lon, _) = geo::pos_to_lla(u.car.pos);
            b.dots.push((lat, lon, if flash { [235, 50, 50] } else { [60, 110, 255] }, 5.0));
        }
        for o in self.law.force.officers.iter().filter(|o| o.alive()) {
            let (lat, lon, _) = geo::pos_to_lla(o.body.pos);
            b.dots.push((lat, lon, if flash { [60, 110, 255] } else { [235, 50, 50] }, 3.0));
        }
        for s in &self.law.pickups.near {
            let (lat, lon, _) = geo::pos_to_lla(s.pos);
            b.squares.push((lat, lon, s.kind.srgb()));
        }
        if self.law.wanted.searching() {
            if let Some(p) = self.law.wanted.last_seen {
                let (lat, lon, _) = geo::pos_to_lla(p);
                b.circle = Some((lat, lon, self.law.wanted.search_radius()));
            }
        }
        b
    }

    /// The stars, the arrest bar, and Busted / Wasted across the screen.
    pub(crate) fn law_hud(&self, ctx: &egui::Context) {
        use egui::{Align2, Color32, Pos2, RichText, Stroke, Vec2};
        let w = &self.law.wanted;
        let stars = w.stars();
        let show = stars > 0 || w.since_raised < 4.0;
        if show {
            egui::Area::new(egui::Id::unique("wanted stars")).anchor(Align2::RIGHT_TOP, [-24.0, 24.0]).interactable(false).show(ctx, |ui| {
                let size = 26.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::new(size * 5.0 + 4.0 * 6.0, size), egui::Sense::hover());
                let p = ui.painter();
                // Searching: the lit stars blink; just raised: they pulse.
                let blink = w.searching() && (self.real * 2.4).fract() < 0.45;
                let pulse = (w.since_raised < 1.2).then(|| 1.0 + 0.25 * (1.0 - w.since_raised as f32 / 1.2));
                for i in 0..wanted::MAX_STARS {
                    // Filled from the right, as the stars build leftwards.
                    let lit = (wanted::MAX_STARS - i) <= stars;
                    let c = Pos2::new(rect.left() + size * 0.5 + i as f32 * (size + 6.0), rect.center().y);
                    let s = if lit { pulse.unwrap_or(1.0) } else { 1.0 };
                    let pts = star(c, size * 0.5 * s, size * 0.22 * s);
                    let fill = if lit && !blink { Color32::from_rgb(255, 205, 60) } else { Color32::from_black_alpha(120) };
                    star_fill(p, c, size * 0.5 * s, size * 0.22 * s, fill);
                    p.add(egui::Shape::closed_line(pts, Stroke::new(1.6, if lit { Color32::from_rgb(40, 25, 0) } else { Color32::from_white_alpha(150) })));
                }
            });
            if w.searching() {
                egui::Area::new(egui::Id::unique("wanted hint")).anchor(Align2::RIGHT_TOP, [-24.0, 58.0]).interactable(false).show(ctx, |ui| {
                    egui::Frame::new().fill(Color32::from_black_alpha(140)).corner_radius(menu::R_WIDGET).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
                        ui.label(RichText::new(t!("police.evade")).font(menu::caption()).color(Color32::WHITE));
                        let (r, _) = ui.allocate_exact_size(Vec2::new(150.0, 4.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 2.0, Color32::from_gray(50));
                        let mut bar = r;
                        bar.set_width(r.width() * w.lose_progress());
                        ui.painter().rect_filled(bar, 2.0, menu::ACCENT);
                    });
                });
            }
        }
        if self.law.force.arrest > 0.03 {
            egui::Area::new(egui::Id::unique("arrest")).anchor(Align2::CENTER_CENTER, [0.0, 90.0]).interactable(false).show(ctx, |ui| {
                egui::Frame::new().fill(Color32::from_black_alpha(170)).corner_radius(menu::R_WIDGET).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                    ui.label(RichText::new(t!("police.arresting")).font(menu::semibold(15.0)).color(menu::BAD));
                    let (r, _) = ui.allocate_exact_size(Vec2::new(220.0, 6.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 3.0, Color32::from_gray(50));
                    let mut bar = r;
                    bar.set_width(r.width() * self.law.force.arrest.clamp(0.0, 1.0) as f32);
                    ui.painter().rect_filled(bar, 3.0, menu::BAD);
                });
            });
        }
        if let Some((what, since)) = self.law.banner {
            let age = (self.real - since) as f32;
            if age < 4.5 {
                let a = (age / 0.3).min(1.0) * ((4.5 - age) / 0.6).min(1.0);
                let screen = ctx.content_rect();
                let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("law banner")));
                let band = egui::Rect::from_center_size(screen.center() - Vec2::new(0.0, screen.height() * 0.08), Vec2::new(screen.width(), 120.0));
                p.rect_filled(band, 0.0, Color32::from_black_alpha((150.0 * a) as u8));
                let (text, col) = match what {
                    Banner::Wasted => (t!("police.wasted"), Color32::from_rgb(200, 30, 30)),
                    Banner::Busted => (t!("police.busted"), Color32::from_rgb(70, 130, 255)),
                };
                let col = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), (255.0 * a) as u8);
                p.text(band.center() + Vec2::new(3.0, 3.0), Align2::CENTER_CENTER, text, menu::bold(76.0), Color32::from_black_alpha((200.0 * a) as u8));
                p.text(band.center(), Align2::CENTER_CENTER, text, menu::bold(76.0), col);
            }
        }
    }

    /// `--police`: a scripted chase for the smoke test. One star and standing
    /// still: busted. Two stars: they come shooting, the rifle puts an officer
    /// down, the magazine is picked up; a stopped police car is stolen and
    /// left again; then the player gets clear away and loses them.
    fn step_police_script(&mut self) {
        let Some((step, since)) = self.law.script else { return };
        if self.loading.as_ref().is_some_and(|l| l.done.is_none()) {
            return;
        }
        if self.mode == Mode::Drive && step == 6 {
            // In the stolen car: siren on, then out again.
            let now = self.real;
            if now - since > 1.5 {
                self.toggle_siren();
                let siren = self.vehicle.as_ref().is_some_and(|v| v.police && v.siren);
                println!("police [{now:.1}s]: driving the police car, siren {}", if siren { "on" } else { "off" });
                self.exit_car();
                self.law.script = Some((7, now));
            }
            return;
        }
        if self.mode != Mode::Walk {
            return;
        }
        let now = self.real;
        let pos = self.character.pos;
        match step {
            0 if now > 0.6 => {
                self.crime(Crime::Assault, pos);
                self.law.script = Some((1, now));
            }
            1 => {
                // Stand still and wait for the cuffs.
                if self.law.stats.busted > 0 {
                    let spare = self.arms.arsenal.reserve[crate::arms::Weapon::Rifle.index()];
                    println!("police [{now:.1}s]: released with {} star(s), {spare} spare rifle rounds", self.law.wanted.stars());
                    self.law.script = Some((2, now));
                } else if now - since > 70.0 {
                    println!("police [{now:.1}s]: never busted");
                    self.law.script = Some((2, now));
                }
            }
            2 if now - since > 2.0 => {
                // Ammunition back for the fight, then shots at a police car's crew.
                self.arms.arsenal.reserve[crate::arms::Weapon::Rifle.index()] = 120;
                self.arms.arsenal.select(crate::arms::Weapon::Rifle);
                let at = self.character.pos;
                self.crime(Crime::ShootPolice, at);
                self.law.script = Some((3, now));
            }
            3 => {
                // Shoot the nearest officer on foot.
                // (at the head: over the car's roof they stand beside)
                let target = self.law.force.officers.iter().filter(|o| o.alive()).min_by(|a, b| (a.body.pos - pos).length().total_cmp(&(b.body.pos - pos).length())).map(|o| o.body.pos + o.body.pos.normalize() * 1.62);
                self.arms.script_trigger = false;
                if let Some(t) = target {
                    let eye = self.character.eye();
                    let dir = (t - eye).normalize_or(self.character.forward());
                    let (e, n, u) = geo::enu(eye);
                    self.cam_yaw = dir.dot(e).atan2(dir.dot(n));
                    self.cam_pitch = dir.dot(u).clamp(-1.0, 1.0).asin();
                    self.arms.aim_from = eye;
                    self.arms.aim_dir = dir;
                    self.arms.script_trigger = (t - eye).length() < 60.0;
                }
                if self.law.stats.officers_down > 0 {
                    self.arms.script_trigger = false;
                    println!("police [{now:.1}s]: under fire: {} rounds at the player, {} hits, health {:.0}", self.law.stats.shots, self.law.stats.hits_on_player, self.character.health);
                    self.law.script = Some((4, now));
                } else if now - since > 80.0 {
                    self.arms.script_trigger = false;
                    println!("police [{now:.1}s]: no officer went down");
                    self.law.script = Some((4, now));
                }
            }
            4 => {
                // Walk onto the dropped magazine.
                let drop = self.law.pickups.near.iter().find(|s| s.id > u64::MAX / 2).map(|s| s.pos);
                if let Some(p) = drop {
                    self.character.pos = p + p.normalize() * 0.05;
                    self.character.vel = DVec3::ZERO;
                }
                if self.law.stats.pickups > 0 || now - since > 6.0 {
                    self.law.script = Some((5, now));
                }
            }
            5 => {
                // Steal a stopped police car: stand at its door and interact.
                let car = self.law.force.units.iter().filter(|u| u.car.vel.length() < 1.0).min_by(|a, b| (a.car.pos - pos).length().total_cmp(&(b.car.pos - pos).length())).map(|u| (u.car.pos, u.car.right(), u.car.half()));
                if let Some((at, right, half)) = car {
                    let door = at - right * (half[0] + 0.7);
                    self.character.pos = crate::character::safe_point(&self.world, door).unwrap_or(door);
                    self.character.vel = DVec3::ZERO;
                    self.interact();
                    if self.mode == Mode::Drive {
                        self.law.script = Some((6, now));
                    }
                } else if now - since > 40.0 {
                    println!("police [{now:.1}s]: no police car to steal");
                    self.law.script = Some((7, now));
                }
            }
            6 => self.law.script = Some((7, now)),
            7 => {
                // Get clear away: far off and out of sight, the stars go.
                let (e, _, _) = geo::enu(pos);
                let away = pos + e * 900.0;
                let safe = crate::character::safe_point(&self.world, away).unwrap_or(away);
                self.character.pos = safe;
                self.character.last_safe = safe;
                self.character.vel = DVec3::ZERO;
                self.law.script = Some((8, now));
            }
            8 => {
                if !self.law.wanted.active() {
                    println!("police [{now:.1}s]: done; {} car(s) sent, {} deployed, {} officer(s) down, {} stolen, wasted {}, busted {}", self.law.stats.units, self.law.stats.deployed, self.law.stats.officers_down, self.law.stats.stolen, self.law.stats.wasted, self.law.stats.busted);
                    self.law.script = Some((9, now));
                } else if now - since > 90.0 {
                    println!("police [{now:.1}s]: they never lost the player");
                    self.law.script = Some((9, now));
                }
            }
            _ => {}
        }
    }

    pub(crate) fn police_done(&self) -> bool {
        self.law.script.is_some_and(|(s, _)| s >= 9)
    }
}

/// A police car's light bar across the roof: red on the left, blue on the
/// right, flashing and lighting the street round it when `on`.
fn light_bar(cam: DVec3, car: &crate::vehicle::Vehicle, on: bool, insts: &mut Vec<(u32, Inst)>, lights: &mut Vec<crate::airfield::Light>) {
    let Some((rot, o)) = crate::car_frame(cam, car) else { return };
    let basis = Mat4::from_cols(rot.x_axis.extend(0.0), rot.y_axis.extend(0.0), rot.z_axis.extend(0.0), o.extend(1.0));
    let roof = cars::height(car.model) + 0.04;
    for (side, col, lcol, phase) in [(-1.0f32, [0.9, 0.02, 0.01], crate::airfield::L_RED, 0u8), (1.0, [0.02, 0.08, 0.95], crate::airfield::L_BLUE, 128u8)] {
        let local = Vec3::new(side * 0.27, roof, 0.15);
        let m = basis * Mat4::from_translation(local) * Mat4::from_scale(Vec3::new(0.26, 0.055, 0.11));
        insts.push((cars::M_CUBE, Inst { m: crate::inst_rows(m), tint: [col[0], col[1], col[2], 0.0], ext: [0.0, 1.0, 0.0, 0.0] }));
        if on && lights.len() < render::MAX_DYN_LIGHTS {
            let p = o + rot * (local + Vec3::Y * 0.08);
            lights.push(crate::airfield::Light { pos: p.into(), inten: 260.0, dir: [0.0; 3], spread: 0.0, col: [lcol[0], lcol[1], lcol[2], 3], fx: [5, phase, 120, 1] });
        }
    }
}

/// A five-pointed star's outline round `c`.
fn star(c: egui::Pos2, outer: f32, inner: f32) -> Vec<egui::Pos2> {
    (0..10)
        .map(|k| {
            let r = if k % 2 == 0 { outer } else { inner };
            let a = std::f32::consts::PI * (k as f32 / 5.0) - std::f32::consts::FRAC_PI_2;
            c + egui::vec2(a.cos(), a.sin()) * r
        })
        .collect()
}

/// A star filled as five triangles round its middle (it is not convex).
fn star_fill(p: &egui::Painter, c: egui::Pos2, outer: f32, inner: f32, fill: egui::Color32) {
    let pts = star(c, outer, inner);
    for k in 0..10 {
        let a = pts[k];
        let b = pts[(k + 1) % 10];
        p.add(egui::Shape::convex_polygon(vec![c, a, b], fill, egui::Stroke::NONE));
    }
}
