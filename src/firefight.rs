//! Ground combat in the running game: the player's weapons on foot, what
//! their shots and rockets hit, explosions, burning cars and wrecks, and the
//! crosshair and ammunition on the HUD.
//!
//! The model (magazines, the ray through the world, a rocket's flight, a
//! wreck's tumble) is `arms.rs`; this is where it meets the rest of the game.
//! Everything goes through the systems the player already uses:
//!
//! * aiming and hits use `World`'s terrain and building footprints
//!   (`arms::ShotWorld`), the traffic's own collision boxes
//!   (`World::traffic_bodies_near`) and the crowd's bodies
//!   (`World::crowd_ray`): there is no separate physics world for bullets;
//! * a person hit goes through the crowd's own damage, death, reaction and
//!   witness path (`World::crowd_shoot`, `World::crowd_blast`), which feeds
//!   the wanted level as running someone over does;
//! * a car loses hit points (`World::damage_traffic`), smokes, catches fire
//!   and goes up, and the wreck it leaves is solid to the player's car;
//! * a rocket's blast breaks buildings through the destruction system the
//!   aircraft use (`Game::break_building`), knocks trees down, scorches a
//!   crater into open ground and throws the fireball, smoke and debris
//!   through the shared particle system;
//! * sounds are the synthesiser's events, placed with `emitter_gain_pan`.
//!
//! Input: the bound foot actions `fire`, `aim`, `weapon_next` and `reload`.
//! The left and right mouse buttons and the wheel, and the pad's RT, LT, X
//! and B, drive the same actions. The player always holds a weapon (with
//! nothing else, the fists), so on foot the mouse is always taken for the
//! view, as in the cockpit, and the keys move relative to it. With a
//! firearm, while aiming, or just after a punch, the body faces where the
//! view looks and A/D step sideways; otherwise it turns to where it runs.
//!
//! Not simulated: bullet penetration and ricochets, bullet drop, damage to
//! trees from bullets, persistent bullet holes and scorch decals on walls,
//! and per-part car damage (doors, tyres). A building broken by a rocket
//! becomes the destruction system's pieces, which shots then pass through.

use crate::arms::{self, ArmsEvent, CarBox, Struck, Weapon, Wreck, WreckEvent};
use crate::avatar;
use crate::crash;
use crate::geo::{self, TileId};
use crate::i18n::t;
use crate::render::{self, Inst};
use crate::world::{PedRef, TrafficBody, TrafficKind};
use crate::{audio, bind, menu, padmap, padui, Game, Mode};
use glam::{DVec3, Mat4, Vec3};

/// What a traced shot stopped on, in the game's terms.
#[derive(Copy, Clone, Debug)]
pub(crate) enum Target {
    Nothing,
    Ground,
    Building(TileId, usize),
    Car(TrafficBody),
    Wreck(usize),
    /// The player's own car, left standing.
    OwnCar,
    Ped(PedRef),
    Tree,
    /// A police officer on foot (`police::Officer::id`).
    Cop(u32),
    /// A police car (`police::Unit::id`).
    CopCar(u32),
}

#[derive(Copy, Clone, Debug)]
pub(crate) struct Trace {
    pub t: f64,
    pub pos: DVec3,
    pub normal: DVec3,
    pub what: Target,
}

/// The ground weapons' part of the game's state.
pub(crate) struct Arms {
    pub arsenal: arms::Arsenal,
    pub rockets: Vec<arms::Rocket>,
    pub wrecks: Vec<Wreck>,
    /// Particles to hand to the renderer this frame (planet frame).
    pub fx: Vec<(DVec3, render::Particle)>,
    /// 0 carried .. 1 shouldered, eased.
    pub raise: f32,
    /// The aim is held (zoomed over the shoulder, tighter spread).
    pub aiming: bool,
    /// The crosshair's ray: from the camera, through the middle of the view.
    pub aim_from: DVec3,
    pub aim_dir: DVec3,
    /// The weapon's frame as last drawn (planet frame): origin, and its
    /// left, up and forward axes. Shots leave the muzzle it puts on screen.
    pub frame: Option<(DVec3, [DVec3; 3])>,
    /// The view's vertical field of view on foot (degrees), for the crosshair.
    pub fov: f32,
    /// The mouse's buttons on foot: fire (left) and aim (right).
    pub mouse_fire: bool,
    pub mouse_aim: bool,
    /// The pad's triggers on foot.
    pub pad_fire: bool,
    pub pad_aim: bool,
    /// The last jab was thrown with the left hand (they alternate).
    pub punch_left: bool,
    /// Seconds to the next look round for damaged cars to smoke.
    smoke_t: f64,
    /// Rounds fired, hits and rockets, for the scripted check.
    pub stats: Stats,
    /// The `--firefight` script: its step, its own trigger, and when the
    /// current step began.
    pub script: Option<(u32, f64)>,
    pub script_trigger: bool,
    /// Blasts counted when the script's rocket left.
    script_blasts: u32,
    /// Where the script's car was last seen.
    script_car: Option<DVec3>,
}

#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct Stats {
    pub rounds: u32,
    pub car_hits: u32,
    pub ignited: u32,
    pub exploded: u32,
    pub rockets: u32,
    pub blasts: u32,
    pub ped_hits: u32,
    pub buildings: u32,
    pub punches: u32,
    pub punch_hits: u32,
}

impl Arms {
    pub fn new(script: bool) -> Self {
        Self {
            arsenal: arms::Arsenal::new(),
            rockets: Vec::new(),
            wrecks: Vec::new(),
            fx: Vec::new(),
            raise: 0.0,
            aiming: false,
            aim_from: DVec3::ZERO,
            aim_dir: DVec3::ZERO,
            frame: None,
            fov: 60.0,
            mouse_fire: false,
            mouse_aim: false,
            pad_fire: false,
            pad_aim: false,
            punch_left: true,
            smoke_t: 0.0,
            stats: Stats::default(),
            script: script.then_some((0, 0.0)),
            script_trigger: false,
            script_blasts: 0,
            script_car: None,
        }
    }
}

/// The body's frame (x left, y up, z forward, feet at the origin) to the
/// planet frame, as `avatar::instances` places the figure.
pub(crate) fn body_to_planet(root: DVec3, yaw: f64, p: Vec3) -> DVec3 {
    let up = root.normalize();
    let (east, north, _) = geo::enu(root);
    let fwd = east * yaw.sin() + north * yaw.cos();
    let left = up.cross(fwd).normalize_or_zero();
    root + left * p.x as f64 + up * p.y as f64 + fwd * p.z as f64
}

fn rows(m: Mat4) -> [[f32; 4]; 3] {
    let c = m.to_cols_array_2d();
    [[c[0][0], c[1][0], c[2][0], c[3][0]], [c[0][1], c[1][1], c[2][1], c[3][1]], [c[0][2], c[1][2], c[2][2], c[3][2]]]
}

impl Game {
    /// On foot and in control of the body (swimming included): not rolling
    /// out of a car or hanging under a canopy. The mouse turns the view and
    /// the keys move relative to it.
    pub(crate) fn shooter_mode(&self) -> bool {
        self.mode == Mode::Walk && self.character.car_bailout.is_none() && self.character.fall.is_none()
    }

    /// The weapon in hand can be used (there is always one: the fists): on
    /// foot, and not swimming.
    pub(crate) fn can_fight(&self) -> bool {
        self.shooter_mode() && !self.character.swimming
    }

    /// The body faces where the view looks and the camera sits over the
    /// shoulder: a firearm in hand, aim held, or a punch just thrown. With
    /// the fists otherwise, the body turns to where it runs.
    pub(crate) fn facing_view(&self) -> bool {
        self.can_fight() && (self.arms.arsenal.armed() || self.arms.aiming || self.arms.arsenal.since_shot < 0.6)
    }

    /// Where a punch goes for one jab: (0..1 reach, which hand) for the pose.
    fn jab(&self) -> f32 {
        let t = self.arms.arsenal.since_shot;
        let reach = if t < 0.08 { t / 0.08 } else if t < 0.3 { 1.0 - (t - 0.08) / 0.22 } else { 0.0 };
        reach as f32 * if self.arms.punch_left { -1.0 } else { 1.0 }
    }

    fn arms_trigger(&self) -> bool {
        self.foot_key_down("fire") || self.arms.mouse_fire || self.arms.pad_fire || self.arms.script_trigger
    }

    fn arms_aim_held(&self) -> bool {
        self.foot_key_down("aim") || self.arms.mouse_aim || self.arms.pad_aim
    }

    /// What the avatar's arms are doing with the weapon, for its pose.
    pub(crate) fn arms_pose(&self) -> Option<avatar::Aim> {
        if !self.can_fight() {
            return None;
        }
        let up = self.character.pos.normalize();
        let pitch = if self.arms.aim_dir != DVec3::ZERO { self.arms.aim_dir.dot(up).clamp(-1.0, 1.0).asin() } else { 0.0 };
        let weapon = match self.arms.arsenal.current {
            Weapon::Rifle => avatar::Held::Rifle,
            Weapon::Bazooka => avatar::Held::Launcher,
            Weapon::Fists => {
                // The guard comes up to fight; walking about, the arms swing.
                let punch = self.jab();
                if self.arms.raise < 0.01 && punch == 0.0 {
                    return None;
                }
                return Some(avatar::Aim { weapon: avatar::Held::Fists, pitch: pitch as f32, raise: self.arms.raise, punch });
            }
        };
        // (lowered while reloading)
        let raise = if self.arms.arsenal.reloading() { self.arms.raise.min(0.3) } else { self.arms.raise };
        Some(avatar::Aim { weapon, pitch: pitch as f32, raise, punch: 0.0 })
    }

    /// Take the next (or previous) weapon in hand.
    pub(crate) fn cycle_weapon(&mut self, forward: bool) {
        if self.mode != Mode::Walk {
            return;
        }
        let w = self.arms.arsenal.cycle(forward);
        let name = weapon_name(w);
        let key = |id: &str| bind::action_in(bind::Context::Foot, id).and_then(|a| self.binds.key_of(bind::Context::Foot, a)).map(bind::key_name).unwrap_or_default();
        let pad = |id: &str| padmap::FOOT_LAYOUT.iter().find(|(i, _)| *i == id).map(|(_, c)| c.spec()).unwrap_or_default();
        self.status = if w == Weapon::Fists {
            if padui::active() {
                t!("arms.fists_hint", name, pad("fire"), pad("aim")).to_string()
            } else {
                t!("arms.fists_hint", name, format!("LMB/{}", key("fire")), format!("RMB/{}", key("aim"))).to_string()
            }
        } else if padui::active() {
            t!("arms.switch_hint", name, pad("fire"), pad("aim"), pad("reload")).to_string()
        } else {
            t!("arms.switch_hint", name, format!("LMB/{}", key("fire")), format!("RMB/{}", key("aim")), key("reload")).to_string()
        };
        self.status_until = self.real + 3.0;
        if let Some(a) = &self.audio {
            a.event(audio::Event::DryFire(0.6));
        }
    }

    pub(crate) fn reload_weapon(&mut self) {
        if self.mode != Mode::Walk {
            return;
        }
        let mut ev = Vec::new();
        if self.arms.arsenal.reload(&mut ev) {
            self.arms_events(ev);
        }
    }

    /// The keyboard and pad on foot: move relative to the view. Facing the
    /// view (a firearm, aiming, a punch), A/D step sideways and the body
    /// keeps facing where the camera looks; otherwise it turns to run
    /// wherever the keys send it.
    pub(crate) fn shooter_controls(&self, mut c: crate::character::CharacterControls) -> crate::character::CharacterControls {
        let strafe = self.facing_view();
        if !padui::active() {
            let k = |id: &str| self.foot_key_down(id);
            let forward = (k("move_forward") as i32 - k("move_back") as i32) as f64;
            let right = (k("move_right") as i32 - k("move_left") as i32) as f64;
            let sprint = k("sprint") || self.pad_ground_sprint;
            c.forward = forward;
            c.right = right;
            c.turn = 0.0;
            c.sprint = sprint && (forward > 0.0 || (!strafe && right != 0.0)) && !self.arms.aiming;
        }
        c.heading = Some(self.cam_yaw);
        c.hold_facing = strafe;
        // Aiming slows the body to a walk.
        if self.arms.aiming {
            c.forward *= 0.45;
            c.right *= 0.45;
            c.sprint = false;
        }
        c
    }

    /// The weapons, rockets, wrecks and damaged cars, once a frame on the ground.
    pub(crate) fn step_arms(&mut self, dt: f64) {
        if !(dt > 0.0) {
            return;
        }
        self.step_firefight_script();
        let shooter = self.can_fight();
        self.arms.aiming = shooter && self.arms_aim_held();
        let want = if self.arms.aiming || self.arms.arsenal.since_shot < 0.9 { 1.0 } else { 0.0 };
        self.arms.raise += (want - self.arms.raise) * (dt as f32 * 8.0).min(1.0);
        if self.facing_view() {
            // The body turns with the view (quickly into a punch).
            let rate = if self.arms.arsenal.armed() { 16.0 } else { 22.0 };
            self.character.yaw = crate::follow_angle(self.character.yaw, self.cam_yaw, rate, dt).rem_euclid(std::f64::consts::TAU);
        }
        let trigger = shooter && self.arms_trigger();
        let mut ev = Vec::new();
        self.arms.arsenal.step(dt, trigger, &mut ev);
        self.arms_events(ev);
        self.step_rockets(dt);
        self.step_wrecks(dt);
        self.arms.smoke_t -= dt;
        if self.arms.smoke_t <= 0.0 {
            self.arms.smoke_t = 0.12;
            self.smoke_damaged_cars();
        }
        if !self.arms.fx.is_empty() {
            self.anchor_fx_within(self.focus_pos(), 100.0);
        }
    }

    fn arms_events(&mut self, ev: Vec<ArmsEvent>) {
        for e in ev {
            match e {
                ArmsEvent::Fired(w) => self.fire(w),
                ArmsEvent::Dry(_) => {
                    if let Some(a) = &self.audio {
                        a.event(audio::Event::DryFire(1.0));
                    }
                    self.status = t!("arms.empty").into();
                    self.status_until = self.real + 1.5;
                }
                ArmsEvent::ReloadStart(_) => {
                    if let Some(a) = &self.audio {
                        a.event(audio::Event::Reload(1.0));
                    }
                }
                ArmsEvent::ReloadDone(_) => {}
            }
        }
    }

    /// Where the weapon's muzzle is now (planet frame), and the direction
    /// it points.
    fn muzzle(&self, w: Weapon) -> (DVec3, DVec3) {
        let c = &self.character;
        let local = match w {
            Weapon::Bazooka => arms::LAUNCHER_MUZZLE,
            _ => arms::RIFLE_MUZZLE,
        };
        if let Some((o, [l, u, f])) = self.arms.frame {
            return (o + l * local.x as f64 + u * local.y as f64 + f * local.z as f64, f);
        }
        // No pose drawn yet (first frame): from the right shoulder.
        (body_to_planet(c.pos, c.yaw, Vec3::new(-0.18, 1.45, 0.6)), c.forward())
    }

    /// A jab with the fists: the first person, officer, car or wall within
    /// reach in front of the chest, where the view looks. People and
    /// officers go through the same damage, witness and wanted paths as a
    /// shot; cars take a dent's worth of wear.
    fn punch(&mut self) {
        let c = &self.character;
        let up = c.pos.normalize();
        let look = if self.arms.aim_dir != DVec3::ZERO { self.arms.aim_dir } else { c.forward() };
        let flat = (look - up * look.dot(up)).normalize_or(c.forward());
        let side = flat.cross(up).normalize_or_zero();
        self.arms.punch_left = !self.arms.punch_left;
        // A few lines from the shoulders, so a jab lands on someone a little
        // off the middle, lower down (a shorter person) or lying in reach.
        let chest = c.pos + up * 1.3;
        let reach = arms::PUNCH_REACH;
        // The nearest thing met; anything at all beats the ground a low line meets.
        let best = [(0.0, 0.0), (0.22, 0.0), (-0.22, 0.0), (0.0, -0.35), (0.0, -0.9)]
            .into_iter()
            .map(|(s, d)| {
                let dir = (flat + side * s + up * d).normalize();
                self.trace_with(chest, dir, reach / dir.dot(flat).max(0.5), false, true)
            })
            .filter(|h| !matches!(h.what, Target::Nothing))
            .min_by(|a, b| (matches!(a.what, Target::Ground), a.t).partial_cmp(&(matches!(b.what, Target::Ground), b.t)).unwrap_or(std::cmp::Ordering::Equal));
        let right = self.audio_right(self.cam_pos);
        let (gain, pan) = audio::emitter_gain_pan(self.cam_pos, right, chest);
        let (mut hit, mut flesh) = (false, false);
        if let Some(h) = best {
            match h.what {
                Target::Ped(who) => {
                    if self.world.crowd_shoot(who, arms::PUNCH_DAMAGE, chest).is_some() {
                        self.arms.stats.ped_hits += 1;
                    }
                    (hit, flesh) = (true, true);
                }
                Target::Cop(id) => {
                    if let Some(killed) = self.law.force.hurt_officer(id, arms::PUNCH_DAMAGE, chest) {
                        self.officer_hurt(id, killed, chest);
                    }
                    (hit, flesh) = (true, true);
                }
                Target::Car(body) => {
                    self.world.damage_traffic(&body, arms::PUNCH_CAR, flat * 0.05);
                    hit = true;
                }
                Target::CopCar(_) | Target::OwnCar | Target::Wreck(_) | Target::Building(..) | Target::Tree => hit = true,
                Target::Ground | Target::Nothing => {}
            }
            if hit {
                let r = &mut self.rng;
                for _ in 0..3 {
                    self.arms.fx.push((h.pos, render::Particle { vel: ((h.normal.as_vec3() + r.dir() * 0.7) * r.range(0.5, 1.5)).into(), life: r.range(0.2, 0.45), size0: 0.03, size1: 0.12, kind: crash::DUST, drag: 3.0, seed: r.f(), alpha: 0.25, ..Default::default() }));
                }
            }
        }
        if let Some(a) = &self.audio {
            a.event(audio::Event::Punch { hit, flesh, gain: gain.max(0.5), pan });
        }
        self.arms.stats.punches += 1;
        if flesh {
            self.arms.stats.punch_hits += 1;
        }
    }

    /// One round or rocket leaves the weapon (or a jab, with the fists).
    fn fire(&mut self, w: Weapon) {
        if w == Weapon::Fists {
            self.punch();
            return;
        }
        let Some(spec) = w.spec() else { return };
        let (muzzle, barrel) = self.muzzle(w);
        // The crosshair's ray, from beyond the player's own body, finds what
        // is aimed at; the shot then goes from the muzzle to it.
        let (from, mut dir) = (self.arms.aim_from, self.arms.aim_dir);
        if dir == DVec3::ZERO || !from.is_finite() {
            dir = barrel;
        }
        let spread = self.arms.arsenal.spread(self.arms.aiming);
        let (u, v) = (self.rng.f() as f64, self.rng.f() as f64);
        let dir = arms::scatter(dir, spread, u, v);
        let eye = self.character.eye();
        let skip = if dir == barrel { 0.0 } else { ((eye - from).dot(dir) + 0.4).max(0.0) };
        let aim = self.trace(from + dir * skip, dir, spec.range, false);
        let mut shot = (aim.pos - muzzle).normalize_or(dir);
        if (aim.pos - muzzle).dot(dir) < 1.0 {
            shot = dir;
        }
        self.arms.stats.rounds += 1;
        self.world.crowd_gunfire(muzzle);
        self.law_gunfire(muzzle);
        let right = self.audio_right(self.cam_pos);
        let (gain, pan) = audio::emitter_gain_pan(self.cam_pos, right, muzzle);
        let near = (1.0 - (self.cam_pos - muzzle).length() as f32 / 60.0).clamp(0.0, 1.0);
        let up = muzzle.normalize().as_vec3();
        match w {
            Weapon::Rifle => {
                let hit = self.trace(muzzle, shot, spec.range, false);
                self.bullet_hit(&hit, shot, muzzle);
                if let Some(a) = &self.audio {
                    a.event(audio::Event::Gunshot { gain: gain.max(0.4), pan, near: near.max(0.5) });
                }
                // The muzzle flash, and every third round a tracer.
                let r = &mut self.rng;
                self.arms.fx.push((muzzle, render::Particle { life: 0.05, size0: 0.18, size1: 0.35, kind: crash::FLASH, alpha: 1.4, ..Default::default() }));
                for _ in 0..3 {
                    self.arms.fx.push((muzzle, render::Particle { vel: (shot.as_vec3() * r.range(6.0, 14.0) + r.dir() * 2.0).into(), life: r.range(0.04, 0.1), size0: 0.03, size1: 0.01, kind: crash::SPARK, alpha: 0.9, seed: r.f(), ..Default::default() }));
                }
                self.arms.fx.push((muzzle, render::Particle { vel: (shot.as_vec3() * 1.5 + up * 0.4).into(), life: r.range(0.6, 1.2), size0: 0.06, size1: 0.5, kind: crash::MIST, drag: 2.0, buoy: 0.3, seed: r.f(), alpha: 0.12, ..Default::default() }));
                if self.arms.stats.rounds % 3 == 0 {
                    let speed = 320.0f32;
                    let life = (hit.t as f32 / speed).clamp(0.02, 0.9);
                    self.arms.fx.push((muzzle + shot * 1.0, render::Particle { vel: (shot.as_vec3() * speed).into(), life, size0: 0.05, size1: 0.05, kind: crash::SPARK, alpha: 1.0, seed: r.f(), ..Default::default() }));
                }
            }
            Weapon::Bazooka => {
                self.arms.rockets.push(arms::Rocket::launch(muzzle, shot, self.character.vel));
                self.arms.stats.rockets += 1;
                if let Some(a) = &self.audio {
                    a.event(audio::Event::RocketLaunch { gain: gain.max(0.5), pan });
                }
                // The flash out of the front and the back-blast out of the venturi.
                let back = self.arms.frame.map(|(o, [_, _, f])| o + f * arms::LAUNCHER_BREECH.z as f64).unwrap_or(muzzle - shot * 1.2);
                let r = &mut self.rng;
                self.arms.fx.push((muzzle, render::Particle { life: 0.08, size0: 0.4, size1: 1.0, kind: crash::FLASH, alpha: 1.6, ..Default::default() }));
                self.arms.fx.push((back, render::Particle { life: 0.12, size0: 0.6, size1: 1.6, kind: crash::FLASH, alpha: 1.4, ..Default::default() }));
                for _ in 0..22 {
                    let d = (-shot.as_vec3() + r.dir() * 0.35).normalize();
                    self.arms.fx.push((back, render::Particle { vel: (d * r.range(6.0, 18.0)).into(), life: r.range(1.2, 2.6), size0: r.range(0.12, 0.25), size1: r.range(0.8, 1.6), temp: r.range(0.0, 0.6), kind: crash::GAS, drag: r.range(1.8, 2.8), buoy: 0.5, seed: r.f(), alpha: r.range(0.25, 0.45), ..Default::default() }));
                }
            }
            Weapon::Fists => {}
        }
        // The kick.
        let k = if self.arms.aiming { 0.6 } else { 1.0 };
        self.cam_pitch = (self.cam_pitch + spec.recoil * k * (0.7 + 0.6 * self.rng.f() as f64)).min(1.3);
        self.cam_yaw += spec.recoil * 0.3 * (self.rng.f() as f64 - 0.5);
    }

    /// The car boxes a shot can meet: traffic and parked cars round the
    /// segment, the wrecks, and the player's own car.
    fn shot_targets(&self, from: DVec3, dir: DVec3, max: f64, police: bool) -> (Vec<CarBox>, Vec<Target>) {
        let mut bodies = Vec::new();
        let mid = from + dir * (max * 0.5);
        self.world.traffic_bodies_near(mid, max * 0.5 + 8.0, &mut bodies);
        let mut boxes = Vec::with_capacity(bodies.len() + self.arms.wrecks.len() + 1);
        let mut what = Vec::with_capacity(boxes.capacity());
        let seg = |p: DVec3, r: f64| {
            let along = (p - from).dot(dir).clamp(0.0, max);
            (from + dir * along - p).length() <= r
        };
        for b in bodies {
            if !seg(b.pos, b.half[1] + 3.0) {
                continue;
            }
            boxes.push(CarBox { pos: b.pos, yaw: b.yaw, half: b.half, height: crate::cars::height(b.model) as f64 });
            what.push(Target::Car(b));
        }
        for (i, w) in self.arms.wrecks.iter().enumerate() {
            if seg(w.pos, w.half[1] + 3.0) {
                boxes.push(w.as_box());
                what.push(Target::Wreck(i));
            }
        }
        if self.mode != Mode::Drive {
            if let Some(v) = self.last_car.as_ref().filter(|v| seg(v.pos, v.half()[1] + 3.0)) {
                boxes.push(CarBox { pos: v.pos, yaw: v.yaw, half: v.half(), height: crate::cars::height(v.model) as f64 });
                what.push(Target::OwnCar);
            }
        }
        if police {
            for u in self.law.force.units.iter().filter(|u| seg(u.car.pos, u.car.half()[1] + 3.0)) {
                boxes.push(CarBox { pos: u.car.pos, yaw: u.car.yaw, half: u.car.half(), height: crate::cars::height(u.car.model) as f64 });
                what.push(Target::CopCar(u.id));
            }
        }
        (boxes, what)
    }

    /// What a shot from `from` along `dir` meets first within `max` metres:
    /// a person, a car, a wreck, a wall, the ground. `trees`: also stop on a
    /// tree trunk at the end of the segment (rockets).
    pub(crate) fn trace(&self, from: DVec3, dir: DVec3, max: f64, trees: bool) -> Trace {
        self.trace_with(from, dir, max, trees, true)
    }

    /// The same; `people`: also stop on the crowd, the officers and the
    /// police cars (the player's shots). The police's own rounds pass
    /// through those: officers never hit bystanders or one another.
    pub(crate) fn trace_with(&self, from: DVec3, dir: DVec3, max: f64, trees: bool, people: bool) -> Trace {
        let dir = dir.normalize_or_zero();
        let (boxes, what) = self.shot_targets(from, dir, max, people);
        let hit = arms::cast(&self.world, from, dir, max, &boxes);
        let mut out = Trace {
            t: hit.t,
            pos: hit.pos,
            normal: hit.normal,
            what: match hit.what {
                Struck::Nothing => Target::Nothing,
                Struck::Ground => Target::Ground,
                Struck::Building(t, i) => Target::Building(t, i),
                Struck::Car(i) => what[i],
            },
        };
        // Under the 3D tiles a wall is the mesh, met as "ground" high above
        // the street: which of our buildings it is, for the blast.
        if matches!(out.what, Target::Ground) {
            if let Some((t, i)) = self.world.mesh_building_at(out.pos + dir * 0.3) {
                out.what = Target::Building(t, i);
            }
        }
        if people {
            if let Some((t, who)) = self.world.crowd_ray(from, dir, out.t) {
                out = Trace { t, pos: from + dir * t, normal: -dir, what: Target::Ped(who) };
            }
            if let Some((t, id)) = self.law.force.ray(from, dir, out.t) {
                out = Trace { t, pos: from + dir * t, normal: -dir, what: Target::Cop(id) };
            }
        }
        if trees && matches!(out.what, Target::Nothing) {
            use crate::world::WorldQuery;
            let end = from + dir * max;
            if self.world.tree_push_sphere(end, 0.3).is_some() {
                out = Trace { t: max, pos: end, normal: -dir, what: Target::Tree };
            }
        }
        out
    }

    /// A rifle round arrives.
    fn bullet_hit(&mut self, hit: &Trace, dir: DVec3, from: DVec3) {
        let right = self.audio_right(self.cam_pos);
        let (gain, pan) = audio::emitter_gain_pan(self.cam_pos, right, hit.pos);
        let up = hit.pos.normalize().as_vec3();
        let n = hit.normal.as_vec3();
        let mut metal = false;
        match hit.what {
            Target::Nothing => return,
            Target::Ped(who) => {
                if self.world.crowd_shoot(who, arms::RIFLE.damage, from).is_some() {
                    self.arms.stats.ped_hits += 1;
                }
                let r = &mut self.rng;
                for _ in 0..4 {
                    self.arms.fx.push((hit.pos, render::Particle { vel: (dir.as_vec3() * r.range(1.0, 3.0) + r.dir() * 0.6).into(), life: r.range(0.3, 0.7), size0: 0.05, size1: 0.25, kind: crash::DUST, drag: 3.0, seed: r.f(), alpha: 0.35, ..Default::default() }));
                }
            }
            Target::Car(body) => {
                metal = true;
                self.arms.stats.car_hits += 1;
                let left = self.world.damage_traffic(&body, arms::CAR_BULLET, dir * 0.15);
                self.glass_and_sparks(hit.pos, n, 1.0);
                // Whoever is driving gets out and runs, and reports it.
                if self.world.traffic_driver_flees(&body, from).is_some() {
                    self.crime(crate::wanted::Crime::ShootCar, body.pos);
                    if let Some(a) = &self.audio {
                        a.event(audio::Event::Voice { kind: audio::VoiceKind::Scream, gain: gain * 0.9, pan });
                    }
                }
                if left.is_some_and(|h| h <= 0.0) {
                    self.ignite_car(body, false);
                }
            }
            Target::Cop(id) => {
                if let Some(killed) = self.law.force.hurt_officer(id, arms::RIFLE.damage, from) {
                    self.arms.stats.ped_hits += 1;
                    self.officer_hurt(id, killed, from);
                }
                let r = &mut self.rng;
                for _ in 0..4 {
                    self.arms.fx.push((hit.pos, render::Particle { vel: (dir.as_vec3() * r.range(1.0, 3.0) + r.dir() * 0.6).into(), life: r.range(0.3, 0.7), size0: 0.05, size1: 0.25, kind: crash::DUST, drag: 3.0, seed: r.f(), alpha: 0.35, ..Default::default() }));
                }
                if let Some(a) = &self.audio {
                    a.event(audio::Event::Voice { kind: audio::VoiceKind::Scream, gain: gain * 0.8, pan });
                }
            }
            Target::CopCar(id) => {
                metal = true;
                self.arms.stats.car_hits += 1;
                self.glass_and_sparks(hit.pos, n, 1.0);
                let left = self.law.force.hurt_unit(id, arms::CAR_BULLET, dir * 0.15);
                self.crime(crate::wanted::Crime::ShootPolice, from);
                if left.is_some_and(|h| h <= 0.0) {
                    self.ignite_police_car(id, false);
                }
            }
            Target::Wreck(i) => {
                metal = true;
                self.glass_and_sparks(hit.pos, n, 0.3);
                if let Some(w) = self.arms.wrecks.get_mut(i) {
                    if let Some(f) = w.fuse.as_mut() {
                        *f = (*f - 0.35).max(0.0);
                    }
                }
            }
            Target::OwnCar => {
                metal = true;
                self.glass_and_sparks(hit.pos, n, 1.0);
                if let Some(v) = self.last_car.as_mut() {
                    v.damage.health = (v.damage.health - arms::CAR_BULLET).max(0.0);
                    v.damage.crumple = (v.damage.crumple + 0.01).min(1.0);
                }
                if self.last_car.as_ref().is_some_and(|v| v.damage.health <= 0.0) {
                    self.ignite_own_car(false);
                }
            }
            Target::Building(..) | Target::Ground | Target::Tree => {
                let snowy = self.snowy_at(hit.pos);
                let building = matches!(hit.what, Target::Building(..));
                let r = &mut self.rng;
                // A spit of grit or soil off the surface, a spark on stone.
                for _ in 0..6 {
                    let d = (n + r.dir() * 0.7 - dir.as_vec3() * 0.3).normalize_or(up);
                    let kind = if snowy && !building { crash::MIST } else if building { crash::GRIT } else { crash::DUST };
                    self.arms.fx.push((hit.pos, render::Particle { vel: (d * r.range(1.5, 5.0)).into(), life: r.range(0.5, 1.4), size0: 0.04, size1: r.range(0.25, 0.6), kind, drag: 2.5, buoy: 0.05, seed: r.f(), alpha: r.range(0.35, 0.6), ..Default::default() }));
                }
                if building && r.f() < 0.5 {
                    self.arms.fx.push((hit.pos, render::Particle { vel: ((n + r.dir() * 0.5) * r.range(4.0, 9.0)).into(), life: r.range(0.1, 0.25), size0: 0.03, size1: 0.01, kind: crash::SPARK, alpha: 0.9, seed: r.f(), ..Default::default() }));
                }
            }
        }
        if let Some(a) = &self.audio {
            a.event(audio::Event::BulletHit { metal, gain, pan });
        }
    }

    /// Sparks off sheet metal and a little glass.
    fn glass_and_sparks(&mut self, at: DVec3, n: Vec3, glass: f32) {
        let r = &mut self.rng;
        for _ in 0..5 {
            self.arms.fx.push((at, render::Particle { vel: ((n + r.dir() * 0.8).normalize_or(n) * r.range(3.0, 9.0)).into(), life: r.range(0.1, 0.35), size0: 0.035, size1: 0.01, kind: crash::SPARK, drag: 0.6, alpha: 0.95, seed: r.f(), ..Default::default() }));
        }
        if r.f() < 0.4 * glass {
            for _ in 0..4 {
                self.arms.fx.push((at, render::Particle { vel: ((n + r.dir() * 0.6) * r.range(1.0, 3.5)).into(), life: r.range(0.6, 1.2), size0: r.range(0.02, 0.05), size1: 0.02, kind: crash::GLASS, drag: 0.4, alpha: 1.0, seed: r.f(), ..Default::default() }));
            }
        }
    }

    /// A traffic or parked car with no hit points left catches fire: it
    /// leaves the traffic and burns until it goes up. `now`: it goes up at
    /// once (a rocket, a blast right next to it).
    fn ignite_car(&mut self, body: TrafficBody, now: bool) -> Option<usize> {
        if body.kind == TrafficKind::Wreck {
            return None;
        }
        // The driver of a moving car gets out first (unless already gone).
        self.world.traffic_driver_flees(&body, self.character.pos);
        if !self.world.remove_traffic(&body) {
            return None;
        }
        let fuse = if now { 0.0 } else { arms::CAR_FUSE.0 + (arms::CAR_FUSE.1 - arms::CAR_FUSE.0) * self.rng.f() as f64 };
        let w = Wreck::burning(body.model, body.colour, body.pos, body.yaw, body.velocity, fuse);
        self.arms.stats.ignited += 1;
        if !now {
            self.status = t!("arms.car_on_fire").into();
            self.status_until = self.real + 2.5;
        }
        // A destroyed car is always reported: by its driver, or the street.
        self.crime(crate::wanted::Crime::Arson, body.pos);
        Some(self.add_wreck(w))
    }

    /// The player's own car, left standing, is set alight.
    fn ignite_own_car(&mut self, now: bool) -> Option<usize> {
        let v = self.last_car.take()?;
        let fuse = if now { 0.0 } else { arms::CAR_FUSE.0 };
        let w = Wreck::burning(v.model, v.colour, v.pos, v.yaw, v.vel, fuse);
        self.status = t!("arms.own_car_destroyed").into();
        self.status_until = self.real + 3.0;
        Some(self.add_wreck(w))
    }

    pub(crate) fn add_wreck(&mut self, w: Wreck) -> usize {
        if self.arms.wrecks.len() >= arms::MAX_WRECKS {
            // The oldest burnt-out one goes; never one still waiting to go up.
            if let Some(i) = (0..self.arms.wrecks.len()).filter(|&i| !self.arms.wrecks[i].primed()).max_by(|&a, &b| self.arms.wrecks[a].age.total_cmp(&self.arms.wrecks[b].age)) {
                self.arms.wrecks.remove(i);
            }
        }
        self.arms.wrecks.push(w);
        self.arms.wrecks.len() - 1
    }

    fn step_rockets(&mut self, dt: f64) {
        let mut rockets = std::mem::take(&mut self.arms.rockets);
        let mut blasts = Vec::new();
        rockets.retain_mut(|r| {
            let (p0, p1) = r.advance(dt);
            let seg = p1 - p0;
            let len = seg.length();
            let dir = seg / len.max(1e-6);
            let hit = self.trace(p0, dir, len, true);
            // The smoke trail and the motor's flame.
            let rr = &mut self.rng;
            let back = -dir.as_vec3();
            for k in 0..3 {
                let at = p0 + seg * (k as f64 / 3.0);
                self.arms.fx.push((at, render::Particle { vel: (back * rr.range(1.0, 3.0) + rr.dir() * 0.4).into(), life: rr.range(1.6, 3.2), size0: 0.08, size1: rr.range(0.45, 0.9), temp: 0.0, kind: crash::MIST, drag: 1.2, buoy: 0.25, seed: rr.f(), alpha: rr.range(0.25, 0.4), ..Default::default() }));
            }
            self.arms.fx.push((p1, render::Particle { vel: (back * 8.0).into(), life: 0.06, size0: 0.25, size1: 0.12, temp: 3.0, kind: crash::FLASH, alpha: 1.2, ..Default::default() }));
            if !matches!(hit.what, Target::Nothing) {
                blasts.push((hit.pos - dir * 0.25, hit.what, dir));
                return false;
            }
            if r.spent() {
                blasts.push((p1, Target::Nothing, dir));
                return false;
            }
            true
        });
        // (rockets fired while resolving these join the list)
        rockets.append(&mut self.arms.rockets);
        self.arms.rockets = rockets;
        for (at, what, dir) in blasts {
            self.explode(at, 1.0, what, dir, true);
        }
    }

    /// An explosion: a rocket's warhead or a car's fuel. Fire and smoke, the
    /// blast on people, cars, the player, buildings and trees, a crater in
    /// open ground, the boom, and the crowd's alarm.
    pub(crate) fn explode(&mut self, at: DVec3, power: f32, what: Target, dir: DVec3, by_player: bool) {
        self.arms.stats.blasts += 1;
        let up = at.normalize();
        let radius = arms::BLAST_RADIUS * (power as f64).sqrt();
        let dmg = |d: f64| arms::blast_damage(d, power, radius);
        // The flash, the fireball, sparks and the smoke.
        self.anchor_fx_within(at, 100.0);
        let mut fx = std::mem::take(&mut self.arms.fx);
        blast_cloud(&mut fx, &mut self.rng, at, power);
        // Dust and grit thrown out low, and dirt kicked up from open ground.
        let ground = matches!(what, Target::Ground | Target::Nothing | Target::Tree);
        let wall = matches!(what, Target::Building(..));
        let snowy = self.snowy_at(at);
        if ground || wall {
            let r = &mut self.rng;
            for _ in 0..12 {
                let d = r.dir();
                let flat = (d - up.as_vec3() * d.dot(up.as_vec3()) * 0.8).normalize_or(d);
                fx.push((at, render::Particle { vel: (flat * r.range(6.0, 18.0) + up.as_vec3() * r.range(0.5, 3.0)).into(), life: r.range(2.0, 4.0), size0: r.range(0.25, 0.5), size1: r.range(1.2, 2.4), kind: if snowy { crash::MIST } else if ground { crash::DUST } else { crash::GRIT }, drag: 1.6, buoy: 0.2, seed: r.f(), alpha: r.range(0.3, 0.5), ..Default::default() }));
            }
            if ground {
                for _ in 0..18 {
                    let d = (r.dir() + up.as_vec3() * 1.6).normalize();
                    fx.push((at, render::Particle { vel: (d * r.range(6.0, 16.0)).into(), life: r.range(0.8, 1.8), size0: r.range(0.06, 0.14), size1: 0.06, kind: crash::GRIT, drag: 0.4, seed: r.f(), alpha: 0.9, ..Default::default() }));
                }
            }
        }
        self.arms.fx = fx;
        self.weapon_flash = Some((at, 0.9 * power, self.real));
        if let Some(a) = &self.audio {
            let near = 1.0 / (1.0 + ((self.cam_pos - at).length() as f32 / 220.0).powi(2));
            a.boom(power * (0.25 + 0.75 * near));
        }
        // People.
        self.world.crowd_blast(at, radius, by_player, &dmg);
        // Cars: right beside it they go up at once, further off they are
        // damaged and may catch fire; a wreck waiting to go up goes now.
        let mut bodies = Vec::new();
        let direct = match what {
            Target::Car(b) => Some(b),
            _ => None,
        };
        if let Some(b) = direct {
            if let Some(i) = self.ignite_car(b, true) {
                self.detonate_wreck(i, dir);
            }
        }
        // Taking a car out of its tile can move another's index, so each is
        // looked up afresh. Close in they go up at once…
        let gap = |b: &TrafficBody| ((b.pos + up * 0.7 - at).length() - b.half[0]).max(0.0);
        for _ in 0..8 {
            self.world.traffic_bodies_near(at, radius + 4.0, &mut bodies);
            let Some(b) = bodies.iter().filter(|b| b.kind != TrafficKind::Wreck && gap(b) < radius * 0.35).min_by(|a, b| gap(a).total_cmp(&gap(b))).copied() else { break };
            match self.ignite_car(b, true) {
                Some(i) => self.detonate_wreck(i, b.pos - at),
                None => break,
            }
        }
        // …further off they are damaged, thrown and may catch fire.
        self.world.traffic_bodies_near(at, radius + 4.0, &mut bodies);
        for b in bodies.iter().filter(|b| b.kind != TrafficKind::Wreck) {
            let d = gap(b);
            if d <= radius {
                let push = (b.pos - at).normalize_or_zero() * (dmg(d) as f64 * 0.04).min(6.0);
                let _ = self.world.damage_traffic(b, dmg(d) * 0.7, push);
            }
        }
        for _ in 0..8 {
            self.world.traffic_bodies_near(at, radius + 4.0, &mut bodies);
            let Some(b) = bodies.iter().find(|b| b.kind != TrafficKind::Wreck && gap(b) <= radius && self.world.traffic_health(b).is_some_and(|h| h <= 0.0)).copied() else { break };
            let d = gap(&b);
            match self.ignite_car(b, false) {
                Some(i) => {
                    if let Some(f) = self.arms.wrecks.get_mut(i).and_then(|w| w.fuse.as_mut()) {
                        *f = f.min(1.0 + d * 0.15);
                    }
                }
                None => break,
            }
        }
        // Wrecks: one waiting goes up soon, a burnt-out one is thrown about.
        for (i, w) in self.arms.wrecks.iter_mut().enumerate() {
            if matches!(what, Target::Wreck(k) if k == i) {
                continue;
            }
            let d = (w.centre() - at).length();
            if d > radius {
                continue;
            }
            if let Some(f) = w.fuse.as_mut() {
                *f = f.min(0.12 + d * 0.06);
            } else if d < radius * 0.6 {
                let away = (w.centre() - at).normalize_or_zero();
                w.vel += (away + up * 0.8) * (4.0 * (1.0 - d / radius));
                w.resting = false;
            }
        }
        // The player's own car.
        if self.mode != Mode::Drive {
            if let Some(d) = self.last_car.as_ref().map(|v| ((v.pos + up * 0.7 - at).length() - v.width() * 0.5).max(0.0)) {
                if matches!(what, Target::OwnCar) || d < radius * 0.35 {
                    if let Some(i) = self.ignite_own_car(true) {
                        self.detonate_wreck(i, dir);
                    }
                } else if d < radius {
                    if let Some(v) = self.last_car.as_mut() {
                        v.damage.health = (v.damage.health - dmg(d) * 0.5).max(0.0);
                        v.damage.crumple = (v.damage.crumple + 0.15).min(1.0);
                    }
                    if self.last_car.as_ref().is_some_and(|v| v.damage.health <= 0.0) {
                        self.ignite_own_car(false);
                    }
                }
            }
        } else if let Some(v) = self.vehicle.as_mut() {
            // Driving past a car going up.
            let d = ((v.pos + up * 0.7 - at).length() - v.width() * 0.5).max(0.0);
            if d < radius {
                let side = (v.pos - at).normalize_or_zero().dot(v.right()) as f32;
                v.damage.hurt(dmg(d) * 0.08, side);
                v.vel += (v.pos - at).normalize_or_zero() * (dmg(d) as f64 * 0.02).min(5.0);
            }
        }
        // Officers and police cars.
        let cops: Vec<(u32, f64)> = self.law.force.officers.iter().filter(|o| o.alive()).map(|o| (o.id, (o.body.pos + up * 0.9 - at).length())).filter(|(_, d)| *d < radius).collect();
        for (id, d) in cops {
            if let Some(killed) = self.law.force.hurt_officer(id, dmg(d), at) {
                if by_player {
                    self.officer_hurt(id, killed, at);
                }
            }
        }
        let cars: Vec<(u32, f64, DVec3)> = self.law.force.units.iter().map(|u| (u.id, ((u.car.pos + up * 0.7 - at).length() - u.car.width() * 0.5).max(0.0), u.car.pos)).filter(|(_, d, _)| *d < radius).collect();
        for (id, d, pos) in cars {
            if matches!(what, Target::CopCar(k) if k == id) || d < radius * 0.35 {
                if let Some(i) = self.ignite_police_car(id, true) {
                    self.detonate_wreck(i, pos - at);
                }
            } else {
                let push = (pos - at).normalize_or_zero() * (dmg(d) as f64 * 0.04).min(6.0);
                if let Some(h) = self.law.force.hurt_unit(id, dmg(d) * 0.7, push) {
                    if by_player {
                        self.crime(crate::wanted::Crime::ShootPolice, at);
                    }
                    if h <= 0.0 {
                        if let Some(i) = self.ignite_police_car(id, false) {
                            if let Some(f) = self.arms.wrecks.get_mut(i).and_then(|w| w.fuse.as_mut()) {
                                *f = f.min(1.0 + d * 0.15);
                            }
                        }
                    }
                }
            }
        }
        // The player on foot.
        if matches!(self.mode, Mode::Walk | Mode::Fall) {
            let c = &mut self.character;
            let d = (c.pos + up * 0.9 - at).length();
            let hurt = dmg(d) * 0.55;
            if hurt > 0.5 {
                c.hurt(hurt);
                let away = (c.pos - at).normalize_or_zero();
                c.vel += (away + up * 0.35) * (hurt as f64 * 0.05).min(6.0);
                let msg = t!("arms.caught_in_blast", hurt).to_string();
                self.flash.push((msg.clone(), self.real));
                self.status = msg;
                self.status_until = self.real + 2.5;
            }
        }
        // Buildings: the one it went off against breaks round the blast, and
        // a shed or a garage beside it comes down.
        if let Target::Building(tile, idx) = what {
            self.arms.stats.buildings += 1;
            let mut fx = std::mem::take(&mut self.arms.fx);
            self.break_building(tile, idx, at, dir * 60.0, arms::BLAST_ENERGY * power as f64, None, &mut fx);
            self.arms.fx = fx;
            self.status = t!("arms.building_hit").into();
            self.status_until = self.real + 1.5;
        }
        // (a shed or a garage: small and low; a monument's footprint is small too)
        let low = |w: &crate::world::World, t: TileId, i: usize| w.footprint(t, i).is_some_and(|(base, top, _)| top - base < 6.0);
        let sheds: Vec<_> = self.world.buildings_near(at, radius * 0.8, 80.0).into_iter().filter(|&(t, i)| low(&self.world, t, i)).collect();
        for (t, i) in sheds {
            let mut fx = std::mem::take(&mut self.arms.fx);
            self.bring_down(t, i, at, dir * 20.0, arms::BLAST_ENERGY * power as f64 * 0.3, None, &mut fx);
            self.arms.fx = fx;
        }
        // Trees round it go over; open ground keeps a scorched crater.
        let mut fx = std::mem::take(&mut self.arms.fx);
        self.destr.blast_trees(&mut self.world, &self.r.queue, at, 5.0 * power as f64, 0.0, &mut fx);
        self.arms.fx = fx;
        if matches!(what, Target::Ground) {
            self.world.add_crater(at, arms::BLAST_CRATER * power);
        }
        if by_player && self.world.crowd_level > 0.02 {
            self.crime(crate::wanted::Crime::Explosion, at);
        }
    }

    fn detonate_wreck(&mut self, i: usize, kick: DVec3) {
        let (u, v) = (self.rng.f() as f64, self.rng.f() as f64);
        if let Some(w) = self.arms.wrecks.get_mut(i) {
            w.detonate(kick, u, v);
            self.arms.stats.exploded += 1;
            self.status = t!("arms.car_destroyed").into();
            self.status_until = self.real + 2.0;
        }
    }

    fn step_wrecks(&mut self, dt: f64) {
        if self.arms.wrecks.is_empty() {
            return;
        }
        let focus = self.focus_pos();
        let mut gone_up = Vec::new();
        let mut landed = Vec::new();
        for (i, w) in self.arms.wrecks.iter_mut().enumerate() {
            match w.step(dt, &self.world) {
                Some(WreckEvent::Exploded(c)) => gone_up.push((i, c)),
                Some(WreckEvent::Landed(p, v)) => landed.push((p, v)),
                None => {}
            }
        }
        for (i, c) in gone_up {
            self.detonate_wreck(i, DVec3::ZERO);
            let by = self.arms.wrecks.get(i).is_some_and(|w| w.by_player);
            self.explode(c, arms::CAR_BLAST, Target::Wreck(i), c.normalize(), by);
        }
        for (p, v) in landed {
            if let Some(a) = &self.audio {
                let right = self.audio_right(self.cam_pos);
                let (gain, _) = audio::emitter_gain_pan(self.cam_pos, right, p);
                a.event(audio::Event::Crash((v as f32 / 8.0).clamp(0.3, 1.5) * gain.max(0.2)));
            }
        }
        // Fire and smoke from each, nearer ones more finely.
        let cam = self.cam_pos;
        let wrecks = std::mem::take(&mut self.arms.wrecks);
        for w in &wrecks {
            let fire = w.fire() as f32;
            let d = (w.pos - cam).length();
            if fire <= 0.0 || d > 600.0 {
                continue;
            }
            let (right, upw, fwd, origin) = w.frame();
            let up = w.pos.normalize().as_vec3();
            let r = &mut self.rng;
            let rate = fire * dt as f32 * if d < 150.0 { 45.0 } else { 12.0 };
            let mut n = rate.floor() as u32 + (r.f() < rate.fract()) as u32;
            while n > 0 {
                n -= 1;
                // Out of the cabin and the engine bay, over the roof and the
                // bonnet, and licking up the flanks (inside the body they would
                // not be seen).
                let along = r.range(-0.75, 0.75) as f64 * w.half[1];
                let (across, high) = if r.f() < 0.6 { (r.range(-0.7, 0.7) as f64, r.range(0.75, 1.05) as f64) } else { (if r.f() < 0.5 { -1.02 } else { 1.02 }, r.range(0.2, 0.75) as f64) };
                let at = origin + fwd * along + right * (across * w.half[0]) + upw * (w.height * high);
                fx_flame(&mut self.arms.fx, r, at, up, fire);
            }
            let srate = (0.25 + fire) * dt as f32 * if d < 150.0 { 7.0 } else { 3.0 };
            if r.f() < srate {
                let at = origin + upw * w.height;
                self.arms.fx.push((at, render::Particle { vel: (up * r.range(1.2, 2.4) + r.dir() * 0.5).into(), life: r.range(5.0, 8.0), size0: r.range(0.4, 0.7), size1: r.range(2.2, 3.8), temp: 0.35, kind: crash::GAS, drag: 0.9, buoy: r.range(0.6, 1.2), seed: r.f(), alpha: r.range(0.6, 0.8) * (0.4 + fire), ..Default::default() }));
            }
        }
        self.arms.wrecks = wrecks;
        self.arms.wrecks.retain(|w| w.primed() || (w.age < arms::WRECK_LIFE && (w.pos - focus).length() < 900.0));
    }

    /// Damaged cars nearby smoke from under the bonnet.
    fn smoke_damaged_cars(&mut self) {
        let focus = self.focus_pos();
        let mut bodies = Vec::new();
        self.world.traffic_bodies_near(focus, 160.0, &mut bodies);
        for b in bodies {
            let Some(h) = self.world.traffic_health(&b) else { continue };
            if h >= arms::CAR_SMOKE {
                continue;
            }
            let k = 1.0 - h / arms::CAR_SMOKE;
            let up = b.pos.normalize();
            let (e, n, _) = geo::enu(b.pos);
            let fwd = e * b.yaw.sin() + n * b.yaw.cos();
            let at = b.pos + fwd * (b.half[1] * 0.65) + up * (crate::cars::height(b.model) as f64 * 0.7);
            let r = &mut self.rng;
            self.arms.fx.push((at, render::Particle { vel: (b.velocity.as_vec3() * 0.6 + up.as_vec3() * r.range(0.8, 1.6) + r.dir() * 0.3).into(), life: r.range(2.0, 4.0), size0: 0.15, size1: r.range(0.8, 1.5), temp: 0.0, kind: if k > 0.6 { crash::GAS } else { crash::MIST }, drag: 1.2, buoy: 0.6, seed: r.f(), alpha: 0.2 + 0.25 * k, ..Default::default() }));
        }
    }

    /// The weapon in hand, rockets in flight and wrecks, for the instanced-solid pass.
    pub(crate) fn arms_instances(&mut self, cam: DVec3, rig: Option<&avatar::RigPose>, insts: &mut Vec<(u32, Inst)>) {
        self.arms.frame = None;
        let fixed = |m: Mat4, mesh: u32, insts: &mut Vec<(u32, Inst)>| insts.push((mesh, Inst { m: rows(m), tint: [0.0; 4], ext: [0.0, 1.0, 0.0, 2.0] }));
        if let (Some(aim), Some(rig)) = (self.arms_pose().filter(|a| a.weapon != avatar::Held::Fists), rig) {
            let c = &self.character;
            let frame = if self.ground_first_person {
                // In first person the body is not drawn and the eye sits on
                // the weapon's sight: it is held where it can be seen instead,
                // low on the right of the view and pointing along it, and
                // brought up under the middle of the view to aim.
                let f = self.arms.aim_dir.normalize_or(c.forward());
                let up0 = c.pos.normalize();
                let right = f.cross(up0).normalize_or(c.forward().cross(up0));
                let u = right.cross(f);
                let ads = if self.arms.aiming { aim.raise as f64 } else { 0.0 };
                let low = (1.0 - aim.raise as f64) * 0.06;
                let mix = |a: f64, b: f64| a + (b - a) * ads;
                let o = match aim.weapon {
                    avatar::Held::Rifle => self.arms.aim_from + right * mix(0.17, 0.0) + u * (mix(-0.2, -0.135) - low) + f * mix(0.36, 0.3),
                    avatar::Held::Launcher => self.arms.aim_from + right * mix(0.22, 0.13) + u * (mix(-0.16, -0.11) - low) + f * mix(0.02, 0.06),
                    avatar::Held::Fists => self.arms.aim_from,
                };
                (o, [-right, u, f])
            } else {
                let m = avatar::weapon_mount(rig, &aim);
                let o = body_to_planet(c.pos, c.yaw, m.transform_point3(Vec3::ZERO));
                let axis = |v: Vec3| (body_to_planet(c.pos, c.yaw, m.transform_point3(v)) - o).normalize_or_zero();
                (o, [axis(Vec3::X), axis(Vec3::Y), axis(Vec3::Z)])
            };
            self.arms.frame = Some(frame);
            let (o, [l, u, f]) = frame;
            let basis = Mat4::from_cols(l.as_vec3().extend(0.0), u.as_vec3().extend(0.0), f.as_vec3().extend(0.0), (o - cam).as_vec3().extend(1.0));
            let (mesh, rocket) = match aim.weapon {
                avatar::Held::Rifle => (arms::MESH_RIFLE, None),
                avatar::Held::Launcher => (arms::MESH_LAUNCHER, (self.arms.arsenal.mag[Weapon::Bazooka.index()] > 0).then_some(arms::LAUNCHER_ROCKET)),
                avatar::Held::Fists => unreachable!("the fists have no mesh"),
            };
            fixed(basis, mesh, insts);
            if let Some(nose) = rocket {
                fixed(basis * Mat4::from_translation(nose - Vec3::Z * 0.42), arms::MESH_ROCKET, insts);
            }
        }
        for r in &self.arms.rockets {
            let d = r.dir();
            let up = r.pos.normalize();
            let side = d.cross(up).normalize_or(d.any_orthonormal_vector());
            let upv = side.cross(d);
            // (mesh: +x left, +y up, +z forward)
            let m = Mat4::from_cols((-side).as_vec3().extend(0.0), upv.as_vec3().extend(0.0), d.as_vec3().extend(0.0), (r.pos - cam).as_vec3().extend(1.0));
            fixed(m, arms::MESH_ROCKET, insts);
        }
        for w in &self.arms.wrecks {
            if (w.pos - cam).length() > 1500.0 {
                continue;
            }
            let (right, upw, fwd, origin) = w.frame();
            let o = (origin - cam).as_vec3();
            let (r3, u3, f3) = (right.as_vec3(), upw.as_vec3(), fwd.as_vec3());
            let burnt = if w.primed() { 0.0 } else { (w.age as f32 / 1.5).clamp(0.0, 1.0) };
            let crumple = if w.primed() { 0.15 } else { 0.85 };
            let tint = if burnt >= 1.0 { [0.03, 0.03, 0.03] } else { w.colour };
            insts.push((crate::cars::traffic_mesh(w.model, (w.pos - cam).length_squared().min(80.0 * 80.0)), Inst { m: [[r3.x, u3.x, -f3.x, o.x], [r3.y, u3.y, -f3.y, o.y], [r3.z, u3.z, -f3.z, o.z]], tint: [tint[0], tint[1], tint[2], 0.0], ext: [0.0, 1.0, -burnt, -crumple] }));
        }
    }

    /// The wrecks as solid boxes for the player's car and body.
    pub(crate) fn wreck_bodies(&self, near: DVec3, radius: f64, out: &mut Vec<TrafficBody>) {
        wrecks_as_bodies(&self.arms.wrecks, near, radius, out);
    }

    /// The weapon panel and the crosshair.
    /// The weapon in hand and its rounds, stacked over the health panel (in
    /// the ground HUD's own area, so the two never overlap).
    pub(crate) fn arms_panel(&self, ui: &mut egui::Ui) {
        use egui::{Color32, RichText};
        let a = &self.arms.arsenal;
        // (always on foot: there is always something in hand, if only the fists)
        if self.mode == Mode::Walk {
            let (mag, spare) = a.ammo();
            {
                egui::Frame::new().fill(Color32::from_black_alpha(150)).corner_radius(menu::R_WIDGET).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.set_width(240.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(weapon_name(a.current)).font(menu::semibold(14.0)).color(Color32::WHITE));
                        if a.armed() {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(format!("/ {spare}")).font(menu::caption()).color(menu::DIM));
                                ui.label(RichText::new(format!("{mag}")).font(menu::bold(26.0)).color(if mag == 0 { menu::BAD } else { menu::ACCENT }));
                            });
                        }
                    });
                    if a.reloading() {
                        let s = a.current.spec().map_or(1.0, |s| s.reload);
                        let k = (1.0 - a.reload_left / s).clamp(0.0, 1.0) as f32;
                        ui.label(RichText::new(t!("arms.reloading")).font(menu::caption()).color(menu::DIM));
                        let (r, _) = ui.allocate_exact_size(egui::vec2(216.0, 5.0), egui::Sense::hover());
                        let p = ui.painter();
                        p.rect_filled(r, 2.0, Color32::from_gray(50));
                        let mut bar = r;
                        bar.set_width(r.width() * k);
                        p.rect_filled(bar, 2.0, menu::ACCENT);
                    } else if a.armed() && mag == 0 && spare == 0 {
                        ui.label(RichText::new(t!("arms.empty")).font(menu::caption()).color(menu::BAD));
                    }
                });
            }
            ui.add_space(6.0);
        }
    }

    /// The crosshair: four ticks round a dot, opening with the spread.
    pub(crate) fn arms_hud(&self, ctx: &egui::Context) {
        use egui::Color32;
        let a = &self.arms.arsenal;
        if !self.can_fight() {
            return;
        }
        let screen = ctx.content_rect();
        let c = screen.center();
        if !a.armed() {
            // The fists: a small dot, to show where a punch goes.
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("crosshair")));
            p.circle_filled(c, 2.4, Color32::from_black_alpha(120));
            p.circle_filled(c, 1.4, Color32::from_white_alpha(if self.arms.aiming { 230 } else { 150 }));
            return;
        }
        let fov = self.arms.fov.to_radians();
        let px = screen.height() / (2.0 * (fov * 0.5).tan());
        let gap = (a.spread(self.arms.aiming) as f32 * px).clamp(3.0, 60.0) + 2.0;
        let col = if a.reloading() { Color32::from_white_alpha(90) } else { Color32::from_white_alpha(220) };
        let shade = Color32::from_black_alpha(140);
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("crosshair")));
        let len = 7.0;
        for (dx, dy) in [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let a0 = c + egui::vec2(dx, dy) * gap;
            let a1 = c + egui::vec2(dx, dy) * (gap + len);
            p.line_segment([a0, a1], egui::Stroke::new(3.0, shade));
            p.line_segment([a0, a1], egui::Stroke::new(1.5, col));
        }
        p.circle_filled(c, 2.2, shade);
        p.circle_filled(c, 1.3, col);
    }

    /// `--firefight`: a deterministic shoot-out for the smoke test. A car is
    /// put down ahead, shot with the rifle until it catches fire and goes up,
    /// then a rocket goes into the ground beyond it. Prints each step.
    fn step_firefight_script(&mut self) {
        let Some((step, since)) = self.arms.script else { return };
        if self.mode != Mode::Walk || self.loading.as_ref().is_some_and(|l| l.done.is_none()) {
            return;
        }
        let now = self.real;
        let c = self.character.clone();
        let ahead = |d: f64| c.pos + c.forward() * d;
        // The view turns to the target too, as the mouse would turn it.
        let aim_at = |g: &mut Game, p: DVec3| {
            let eye = g.character.eye();
            let dir = (p - eye).normalize_or(g.character.forward());
            let (e, n, u) = geo::enu(eye);
            g.cam_yaw = dir.dot(e).atan2(dir.dot(n));
            g.cam_pitch = dir.dot(u).clamp(-1.0, 1.0).asin();
            g.arms.aim_from = eye;
            g.arms.aim_dir = dir;
        };
        match step {
            // (on a streamed world, once the ground and the traffic round the
            // player have loaded: at most half a minute)
            0 if now > 0.5 && (self.world.flat.is_some() || now > 30.0 || {
                let mut near = Vec::new();
                self.world.traffic_bodies_near(c.pos, 60.0, &mut near);
                near.len() > 2 && self.world.surface_at(c.pos).is_some()
            }) => {
                // The nearest real car in reach; on an empty (flat) world a
                // standing traffic car is put down broadside, 14 m ahead.
                let mut near = Vec::new();
                self.world.traffic_bodies_near(c.pos, 60.0, &mut near);
                let real = near.iter().filter(|b| (b.pos - c.pos).length() > 6.0).min_by(|a, b| (a.pos - c.pos).length().total_cmp(&(b.pos - c.pos).length())).map(|b| b.pos);
                if let Some(p) = real {
                    println!("firefight [{now:.1}s]: rifle out, a {} car {:.0} m off", if near.iter().any(|b| b.pos == p && b.kind == TrafficKind::Parked) { "parked" } else { "moving" }, (p - c.pos).length());
                    self.arms.script_car = Some(p);
                } else {
                    let yaw = c.yaw + std::f64::consts::FRAC_PI_2;
                    self.world.spawn_test_traffic(ahead(14.0), yaw, 0.0);
                    self.arms.script_car = Some(ahead(14.0));
                    println!("firefight [{now:.1}s]: rifle out, car ahead");
                }
                self.arms.arsenal.select(Weapon::Rifle);
                self.cam_yaw = c.yaw;
                self.arms.script = Some((1, now));
            }
            1 => {
                // At the car where it is now (it may be driving on).
                let up = c.pos.normalize();
                let last = self.arms.script_car.unwrap_or(ahead(14.0));
                let mut near = Vec::new();
                self.world.traffic_bodies_near(last, 15.0, &mut near);
                let car = near.iter().min_by(|a, b| (a.pos - last).length().total_cmp(&(b.pos - last).length())).map_or(last, |b| b.pos);
                self.arms.script_car = Some(car);
                aim_at(self, car + up * 0.8);
                self.arms.script_trigger = true;
                if self.arms.stats.ignited > 0 {
                    self.arms.script_trigger = false;
                    println!("firefight [{now:.1}s]: car set alight after {} rounds ({} hits)", self.arms.stats.rounds, self.arms.stats.car_hits);
                    self.arms.script = Some((2, now));
                } else if now - since > 20.0 {
                    self.arms.script_trigger = false;
                    println!("firefight [{now:.1}s]: the car never caught fire ({} rounds, {} hits)", self.arms.stats.rounds, self.arms.stats.car_hits);
                    self.arms.script = Some((2, now));
                }
            }
            2 => {
                if self.arms.stats.exploded > 0 {
                    println!("firefight [{now:.1}s]: car exploded, {} wreck(s), {} blast(s)", self.arms.wrecks.len(), self.arms.stats.blasts);
                    self.arms.script = Some((3, now));
                } else if now - since > 20.0 {
                    println!("firefight [{now:.1}s]: the burning car never went up");
                    self.arms.script = Some((3, now));
                }
            }
            3 => {
                self.arms.arsenal.select(Weapon::Bazooka);
                self.arms.script = Some((4, now));
            }
            4 if now - since > 0.6 => {
                // At a building in reach (its wall, 3 m up), or the ground beyond.
                let up = c.pos.normalize();
                let wall = self.world.buildings_near(c.pos, 90.0, f32::MAX).into_iter().filter_map(|(t, i)| self.world.building_centre(t, i)).filter(|p| (*p - c.pos).length() > 15.0).min_by(|a, b| (*a - c.pos).length().total_cmp(&(*b - c.pos).length()));
                match wall {
                    Some(p) => aim_at(self, p + up * 3.0),
                    None => aim_at(self, ahead(30.0) - up * 1.65),
                }
                self.arms.script_trigger = true;
                if self.arms.stats.rockets > 0 {
                    self.arms.script_trigger = false;
                    self.arms.script_blasts = self.arms.stats.blasts;
                    println!("firefight [{now:.1}s]: rocket away");
                    self.arms.script = Some((5, now));
                }
            }
            5 => {
                let blasts = self.arms.stats.blasts;
                if self.arms.rockets.is_empty() && blasts > self.arms.script_blasts {
                    let (mag, spare) = self.arms.arsenal.ammo();
                    println!("firefight [{now:.1}s]: rocket exploded ({blasts} blasts, {} building(s) hit), launcher {mag}/{spare}, health {:.0}", self.arms.stats.buildings, self.character.health);
                    self.world.clear_test_traffic();
                    self.arms.script = Some((6, now));
                } else if now - since > 20.0 {
                    println!("firefight [{now:.1}s]: the rocket never went off");
                    self.arms.script = Some((6, now));
                }
            }
            6 => {
                let snap = self.snapshot();
                let ok = snap.arms.as_ref().is_some_and(|a| a.current == "bazooka");
                println!("firefight [{now:.1}s]: done; the save {} the weapons", if ok { "carries" } else { "lacks" });
                self.arms.script = Some((7, now));
            }
            _ => {}
        }
    }

    /// The script has finished (for the headless run's exit).
    pub(crate) fn firefight_done(&self) -> bool {
        self.arms.script.is_some_and(|(s, _)| s >= 7)
    }
}

/// A tongue of flame licking up off a burning car.
fn fx_flame(fx: &mut Vec<(DVec3, render::Particle)>, r: &mut crash::Rng, at: DVec3, up: Vec3, fire: f32) {
    // (particle sizes are radii)
    // (the shared sim stirs hot gas hard, for fireballs: heavy drag and a
    // cooler flame keep these licking round the car, not flung off it)
    fx.push((at, render::Particle { vel: (up * r.range(0.8, 1.6) + r.dir() * 0.25).into(), life: r.range(0.35, 0.6), size0: r.range(0.2, 0.32) * (0.5 + fire), size1: r.range(0.45, 0.75) * (0.5 + fire), temp: r.range(1.2, 1.8), kind: crash::GAS, drag: 6.0, buoy: r.range(2.5, 3.5), seed: r.f(), alpha: r.range(0.85, 1.0), ..Default::default() }));
}

/// A warhead's or a car's explosion: a short white flash, a rolling ball of
/// flame a few metres across, burning fragments, and dark smoke rising off
/// it. (Particle sizes are radii.) The missile's airburst (`blast_fx`) is
/// several times bigger, as an air-to-air warhead's fireball is seen from far
/// off; this is sized for the street.
fn blast_cloud(fx: &mut Vec<(DVec3, render::Particle)>, r: &mut crash::Rng, at: DVec3, power: f32) {
    let up = at.normalize().as_vec3();
    let p = power.clamp(0.3, 2.0);
    let s = p.sqrt();
    fx.push((at, render::Particle { life: 0.12, size0: 2.5 * s, size1: 6.0 * s, kind: crash::FLASH, alpha: 2.0, ..Default::default() }));
    for _ in 0..18 {
        let d = r.dir();
        fx.push((at + (d * 0.6 * s).as_dvec3(), render::Particle { vel: (d * r.range(4.0, 11.0) * s + up * r.range(1.0, 4.0)).into(), life: r.range(0.7, 1.5), size0: r.range(0.5, 0.9) * s, size1: r.range(1.6, 2.8) * s, temp: r.range(2.2, 3.2), kind: crash::GAS, drag: r.range(2.2, 3.0), buoy: r.range(3.0, 5.0), seed: r.f(), alpha: r.range(0.8, 1.0), ..Default::default() }));
    }
    for _ in 0..34 {
        let d = (r.dir() + up * 0.5).normalize_or(up);
        fx.push((at, render::Particle { vel: (d * r.range(12.0, 40.0) * s).into(), life: r.range(0.4, 1.4), size0: r.range(0.05, 0.12), size1: 0.03, kind: crash::SPARK, drag: r.range(0.4, 1.0), seed: r.f(), alpha: r.range(0.7, 1.0), ..Default::default() }));
    }
    for _ in 0..8 {
        let d = r.dir();
        fx.push((at + (up * 1.0 + d * 1.2 * s).as_dvec3(), render::Particle { vel: (d * r.range(1.5, 4.0) + up * r.range(1.5, 3.5)).into(), life: r.range(4.0, 7.0), size0: r.range(0.6, 1.0) * s, size1: r.range(2.0, 3.2) * s, temp: 0.4, kind: crash::GAS, drag: r.range(0.9, 1.4), buoy: r.range(0.8, 1.5), seed: r.f(), alpha: r.range(0.3, 0.45), ..Default::default() }));
    }
}

pub(crate) fn weapon_name(w: Weapon) -> &'static str {
    match w {
        Weapon::Fists => t!("arms.fists"),
        Weapon::Rifle => t!("arms.rifle"),
        Weapon::Bazooka => t!("arms.bazooka"),
    }
}

/// Wrecks within `radius` of `near` as solid boxes, added to `out`.
pub(crate) fn wrecks_as_bodies(wrecks: &[Wreck], near: DVec3, radius: f64, out: &mut Vec<TrafficBody>) {
    for (i, w) in wrecks.iter().enumerate() {
        if (w.pos - near).length() > radius + w.half[1] {
            continue;
        }
        out.push(TrafficBody { kind: TrafficKind::Wreck, tile: TileId::new(0, 0, 0), index: i, model: w.model, colour: w.colour, pos: w.pos, yaw: w.yaw, half: w.half, velocity: DVec3::ZERO });
    }
}

/// The weapons as the save keeps them.
pub(crate) fn saved_arms(a: &arms::Arsenal, wanted: f32) -> crate::save::SavedArms {
    crate::save::SavedArms { current: a.current.code().into(), mag: a.mag, reserve: a.reserve, wanted: wanted.clamp(0.0, 5.0) }
}
