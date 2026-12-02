//! Ammunition and first-aid kits lying about the map.
//!
//! The ground is cut into small web-map cells (zoom 17, a couple of hundred
//! metres across); most cells hold one pickup, and which kind and where in
//! the cell are a hash of the cell itself, so the same street has the same
//! crate every time, anywhere on Earth, with nothing stored. A pickup is put
//! on the pavement of the nearest street (`World::kerb_spot`), or where it
//! falls if there is no street, and never inside a building or on water; it
//! appears only once the ground under it has loaded.
//!
//! Walking or driving over one takes it, unless what it gives is already
//! full (it is then left for later). A taken pickup comes back after
//! [`Kind::respawn`] seconds. Officers drop a magazine when they go down.
//!
//! The model needs no GPU: what it asks of the world goes through
//! [`PickupWorld`]. `chase.rs` draws the crates, puts them on the minimap
//! and plays the sound. Taken pickups are not saved: they are all back on a
//! fresh start, as the living world is.

use crate::arms::{self, Arsenal, Weapon};
use crate::geo::{self, TileId};
use glam::DVec3;
use std::collections::HashMap;

/// The cells' web-map zoom.
pub const CELL_ZOOM: u8 = 17;
/// How far round the player pickups are placed and shown (m).
pub const REACH: f64 = 420.0;
/// Taken within this distance of the body or the car's middle (m).
pub const TAKE: f64 = 1.7;
/// A dropped magazine lies this long (s).
pub const DROP_LIFE: f64 = 60.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Rifle magazines.
    Rifle,
    /// Rockets for the launcher.
    Rockets,
    /// A first-aid kit.
    Health,
}

impl Kind {
    /// How much it gives: rounds, rockets, or hit points.
    pub fn amount(self) -> u32 {
        match self {
            Kind::Rifle => 90,
            Kind::Rockets => 4,
            Kind::Health => 50,
        }
    }

    /// Seconds before a taken pickup is back.
    pub fn respawn(self) -> f64 {
        match self {
            Kind::Rifle => 75.0,
            Kind::Rockets => 120.0,
            Kind::Health => 90.0,
        }
    }

    /// Its crate's colour (linear RGB) and the minimap's.
    pub fn colour(self) -> [f32; 3] {
        match self {
            Kind::Rifle => [0.85, 0.55, 0.06],
            Kind::Rockets => [0.75, 0.08, 0.05],
            Kind::Health => [0.08, 0.65, 0.18],
        }
    }

    pub fn srgb(self) -> [u8; 3] {
        match self {
            Kind::Rifle => [255, 190, 50],
            Kind::Rockets => [240, 70, 55],
            Kind::Health => [70, 220, 110],
        }
    }
}

/// Which kind a cell holds, if any, and where in it (0..1, y down).
pub fn cell(id: TileId) -> Option<(Kind, f64, f64)> {
    let h = |salt: u64| {
        let mut x = (id.x as u64) << 32 ^ id.y as u64 ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        x ^= x >> 30;
        x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x ^= x >> 27;
        x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^= x >> 31;
        (x >> 11) as f64 / (1u64 << 53) as f64
    };
    if h(1) > 0.72 {
        return None;
    }
    let k = h(2);
    let kind = if k < 0.5 {
        Kind::Rifle
    } else if k < 0.8 {
        Kind::Health
    } else {
        Kind::Rockets
    };
    Some((kind, 0.2 + 0.6 * h(3), 0.2 + 0.6 * h(4)))
}

/// What placing a pickup asks of the world.
pub trait PickupWorld {
    /// The ground's height under `p` (m above the sphere), or none while it
    /// is loading; `water` on a lake or the sea.
    fn ground(&self, p: DVec3) -> Option<(f64, bool)>;
    /// The pavement nearest `p` within `reach` m, if a street is that close.
    fn kerb(&self, p: DVec3, reach: f32) -> Option<DVec3>;
    /// Inside a building.
    fn solid(&self, p: DVec3) -> bool;
}

/// A pickup where it lies.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Spot {
    pub id: u64,
    pub kind: Kind,
    /// On the ground (planet frame).
    pub pos: DVec3,
    pub amount: u32,
}

#[derive(Clone, Debug)]
struct Drop {
    spot: Spot,
    age: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Pickups {
    /// Each cell's pickup once the world could place it (None: nowhere fit).
    placed: HashMap<u64, Option<Spot>>,
    /// When each was taken (s, the game's clock).
    taken: HashMap<u64, f64>,
    drops: Vec<Drop>,
    next_drop: u64,
    /// The pickups out now round the player, for drawing and the map.
    pub near: Vec<Spot>,
}

fn key(id: TileId) -> u64 {
    (id.x as u64) << 32 | id.y as u64
}

impl Pickups {
    /// Place what the cells round `centre` hold, and list what is out.
    pub fn refresh<W: PickupWorld>(&mut self, world: &W, centre: DVec3, now: f64) {
        self.near.clear();
        if !centre.is_finite() {
            return;
        }
        let (lat, lon, _) = geo::pos_to_lla(centre);
        let c = TileId::at(lat, lon, CELL_ZOOM);
        let span = (REACH / c.width_m()).ceil() as i64 + 1;
        let n = 1i64 << CELL_ZOOM;
        for dy in -span..=span {
            for dx in -span..=span {
                let (x, y) = ((c.x as i64 + dx).rem_euclid(n), c.y as i64 + dy);
                if y < 0 || y >= n {
                    continue;
                }
                let id = TileId::new(CELL_ZOOM, x as u32, y as u32);
                let k = key(id);
                let spot = match self.placed.get(&k) {
                    Some(s) => *s,
                    None => {
                        let Some((kind, u, v)) = cell(id) else {
                            self.placed.insert(k, None);
                            continue;
                        };
                        let (la, lo) = id.lat_lon(u, v);
                        let rough = geo::lla_to_pos(la, lo, 0.0);
                        if (rough - centre.normalize() * rough.length()).length() > REACH + 300.0 {
                            continue;
                        }
                        match place(world, rough) {
                            Placed::Loading => continue,
                            Placed::Nowhere => {
                                self.placed.insert(k, None);
                                continue;
                            }
                            Placed::At(pos) => {
                                let s = Spot { id: k, kind, pos, amount: kind.amount() };
                                self.placed.insert(k, Some(s));
                                Some(s)
                            }
                        }
                    }
                };
                let Some(s) = spot else { continue };
                if (s.pos - centre).length() > REACH {
                    continue;
                }
                if self.taken.get(&k).is_some_and(|t| now - t < s.kind.respawn()) {
                    continue;
                }
                self.near.push(s);
            }
        }
        self.drops.retain(|d| d.age < DROP_LIFE);
        self.near.extend(self.drops.iter().map(|d| d.spot).filter(|s| (s.pos - centre).length() < REACH));
        // Forget what is far behind, so the cache stays small; a returned-to
        // cell is placed again the same way.
        if self.placed.len() > 4000 {
            self.placed.retain(|_, s| s.is_none_or(|s| (s.pos - centre).length() < 3000.0));
        }
        self.taken.retain(|_, t| now - *t < 300.0);
    }

    /// Age the dropped magazines.
    pub fn step(&mut self, dt: f64) {
        for d in &mut self.drops {
            d.age += dt;
        }
    }

    /// An officer went down at `pos`: they drop a magazine.
    pub fn drop_at(&mut self, pos: DVec3, kind: Kind, amount: u32) {
        self.next_drop += 1;
        // (drop ids live above the cells' keys, which use x < 2^17 in the high word)
        let id = u64::MAX - self.next_drop;
        self.drops.push(Drop { spot: Spot { id, kind, pos, amount }, age: 0.0 });
    }

    /// The nearest pickup out within [`TAKE`] (plus `extra` m, a car's
    /// size) of `pos`.
    pub fn in_reach(&self, pos: DVec3, extra: f64) -> Option<Spot> {
        self.near.iter().filter(|s| (s.pos - pos).length() < TAKE + extra).min_by(|a, b| (a.pos - pos).length().total_cmp(&(b.pos - pos).length())).copied()
    }

    /// Take `s` at the time `now`: it is gone until it comes back.
    pub fn take(&mut self, s: &Spot, now: f64) {
        if let Some(i) = self.drops.iter().position(|d| d.spot.id == s.id) {
            self.drops.remove(i);
        } else {
            self.taken.insert(s.id, now);
        }
        self.near.retain(|n| n.id != s.id);
    }

    /// Forget every taken pickup and dropped magazine (a new game).
    pub fn reset(&mut self) {
        self.taken.clear();
        self.drops.clear();
        self.near.clear();
    }
}

enum Placed {
    Loading,
    Nowhere,
    At(DVec3),
}

/// Where a pickup meant for about `rough` goes: the nearest pavement within
/// 70 m, or the spot itself, on dry ground outside any building.
fn place<W: PickupWorld>(world: &W, rough: DVec3) -> Placed {
    // On the ground first: the road search measures from where it is asked.
    let Some((h0, _)) = world.ground(rough) else { return Placed::Loading };
    let rough = rough.normalize() * (geo::R + h0);
    let spot = world.kerb(rough, 70.0).unwrap_or(rough);
    let Some((h, water)) = world.ground(spot) else { return Placed::Loading };
    let pos = spot.normalize() * (geo::R + h);
    if water || world.solid(pos + pos.normalize() * 0.5) {
        return Placed::Nowhere;
    }
    Placed::At(pos)
}

/// Give what `kind` holds to the player: rounds into the weapon's spare,
/// hit points into `health`. Returns how much went in (none when already full).
pub fn give(kind: Kind, amount: u32, arsenal: &mut Arsenal, health: &mut f32) -> Option<u32> {
    match kind {
        Kind::Rifle | Kind::Rockets => {
            let w = if kind == Kind::Rifle { Weapon::Rifle } else { Weapon::Bazooka };
            let spec = w.spec()?;
            let i = w.index();
            // Spare rounds first, then the magazine if it is empty and nothing
            // was spare (so an empty weapon can fire again at once).
            let room = spec.reserve_max - arsenal.reserve[i].min(spec.reserve_max) + (spec.mag - arsenal.mag[i].min(spec.mag));
            let n = amount.min(room);
            if n == 0 {
                return None;
            }
            let into_reserve = n.min(spec.reserve_max - arsenal.reserve[i].min(spec.reserve_max));
            arsenal.reserve[i] += into_reserve;
            arsenal.mag[i] = (arsenal.mag[i] + (n - into_reserve)).min(spec.mag);
            Some(n)
        }
        Kind::Health => {
            let max = crate::character::MAX_HEALTH;
            if *health >= max - 0.5 {
                return None;
            }
            let n = (max - *health).min(amount as f32);
            *health += n;
            Some(n.round() as u32)
        }
    }
}

/// Officers carry this much rifle ammunition to drop.
pub const OFFICER_DROP: u32 = arms::RIFLE.mag;

#[cfg(test)]
mod tests {
    use super::*;

    /// Flat dry ground, a street running north-south along east = 0 with its
    /// pavement 6 m off, and a building on the east side from 20 to 60 m.
    struct Town {
        loading: bool,
    }

    fn origin() -> DVec3 {
        geo::lla_to_pos((-34.6f64).to_radians(), (-58.4f64).to_radians(), 0.0)
    }

    fn east_of(p: DVec3) -> f64 {
        let (e, _, _) = geo::enu(origin());
        (p - origin()).dot(e)
    }

    impl PickupWorld for Town {
        fn ground(&self, _p: DVec3) -> Option<(f64, bool)> {
            (!self.loading).then_some((0.0, false))
        }
        fn kerb(&self, p: DVec3, reach: f32) -> Option<DVec3> {
            let x = east_of(p);
            if x.abs() > reach as f64 {
                return None;
            }
            let (e, _, _) = geo::enu(origin());
            Some(p + e * (6.0f64.copysign(x) - x))
        }
        fn solid(&self, p: DVec3) -> bool {
            (20.0..60.0).contains(&east_of(p))
        }
    }

    #[test]
    fn cells_are_the_same_every_time_and_most_hold_something() {
        let mut held = 0;
        let mut kinds = HashMap::new();
        for x in 0..400u32 {
            let id = TileId::new(CELL_ZOOM, 44_000 + x, 77_000);
            assert_eq!(cell(id), cell(id));
            if let Some((k, u, v)) = cell(id) {
                held += 1;
                *kinds.entry(k).or_insert(0) += 1;
                assert!((0.2..=0.8).contains(&u) && (0.2..=0.8).contains(&v));
            }
        }
        assert!((240..330).contains(&held), "about 72% of cells: {held}");
        assert!(kinds[&Kind::Rifle] > kinds[&Kind::Health] && kinds[&Kind::Health] > kinds[&Kind::Rockets], "{kinds:?}");
    }

    #[test]
    fn pickups_go_on_the_pavement_and_wait_for_the_ground() {
        let mut p = Pickups::default();
        p.refresh(&Town { loading: true }, origin(), 0.0);
        assert!(p.near.is_empty(), "nothing while the ground loads");
        p.refresh(&Town { loading: false }, origin(), 0.0);
        assert!(p.near.len() >= 3, "a few round the player: {}", p.near.len());
        for s in &p.near {
            let x = east_of(s.pos);
            let on_kerb = (x.abs() - 6.0).abs() < 0.5;
            assert!(on_kerb || x.abs() > 70.0, "on the pavement or away from the street: {x:.1}");
            assert!(!(20.0..60.0).contains(&x), "never inside the building");
            assert!((s.pos - origin()).length() <= REACH);
        }
    }

    #[test]
    fn a_taken_pickup_comes_back_later() {
        let w = Town { loading: false };
        let mut p = Pickups::default();
        p.refresh(&w, origin(), 0.0);
        let s = p.near[0];
        assert_eq!(p.in_reach(s.pos, 0.0).map(|x| x.id), Some(s.id));
        p.take(&s, 10.0);
        assert!(p.in_reach(s.pos, 0.0).is_none_or(|x| x.id != s.id));
        p.refresh(&w, origin(), 10.0 + s.kind.respawn() - 1.0);
        assert!(!p.near.iter().any(|x| x.id == s.id), "still gone");
        p.refresh(&w, origin(), 10.0 + s.kind.respawn() + 1.0);
        assert!(p.near.iter().any(|x| x.id == s.id), "back");
    }

    #[test]
    fn officers_drops_are_taken_once_and_expire() {
        let w = Town { loading: false };
        let mut p = Pickups::default();
        let at = origin() + geo::enu(origin()).1 * 3.0;
        p.drop_at(at, Kind::Rifle, OFFICER_DROP);
        p.refresh(&w, origin(), 0.0);
        let d = p.in_reach(at, 0.0).expect("the drop is out");
        assert_eq!(d.amount, OFFICER_DROP);
        p.take(&d, 1.0);
        p.refresh(&w, origin(), 1.0);
        assert!(!p.near.iter().any(|x| x.id == d.id));
        p.drop_at(at, Kind::Rifle, 30);
        p.step(DROP_LIFE + 1.0);
        p.refresh(&w, origin(), 2.0);
        assert!(!p.near.iter().any(|x| x.id > u64::MAX / 2), "the second drop expired");
    }

    #[test]
    fn ammunition_fills_the_spare_rounds_and_health_mends_up_to_full() {
        let mut a = Arsenal::new();
        a.reserve = [0, 0, 0];
        a.mag = [0, 0, 0];
        let mut hp = 40.0;
        assert_eq!(give(Kind::Rifle, 90, &mut a, &mut hp), Some(90));
        assert_eq!(a.reserve[1], 90);
        assert_eq!(give(Kind::Rockets, 4, &mut a, &mut hp), Some(4));
        assert_eq!(a.reserve[2], 4);
        assert_eq!(give(Kind::Health, 50, &mut a, &mut hp), Some(50));
        assert_eq!(hp, 90.0);
        assert_eq!(give(Kind::Health, 50, &mut a, &mut hp), Some(10));
        assert_eq!(give(Kind::Health, 50, &mut a, &mut hp), None, "full: left for later");
        // Full of rifle rounds: it is left; one empty magazine's worth still fits.
        a.reserve[1] = arms::RIFLE.reserve_max;
        a.mag[1] = 0;
        assert_eq!(give(Kind::Rifle, 90, &mut a, &mut hp), Some(arms::RIFLE.mag));
        assert_eq!(a.mag[1], arms::RIFLE.mag);
        assert_eq!(give(Kind::Rifle, 90, &mut a, &mut hp), None);
    }
}
