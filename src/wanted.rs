//! The wanted level: how hard the police want the player, and how the player
//! shakes them off.
//!
//! Crimes add *heat* (0..5); the stars shown are the heat rounded up, so the
//! first offence anyone sees is one star. Hurting the police puts a floor
//! under the stars at once (two for shooting at them, three for killing one
//! or wrecking a car). While any officer or police car can see the player,
//! the last-seen position follows them and nothing cools. Once out of sight
//! the police search round where the player was last seen: leave that circle
//! and stay unseen, or simply stay hidden long enough, and the stars clear.
//! The longer the wait and the wider the circle, the more stars there are.
//!
//! The model is pure: no world, no GPU. `chase.rs` decides who can see whom.

use glam::DVec3;

/// The most stars.
pub const MAX_STARS: u8 = 5;

/// An offence, with how much heat it adds and the fewest stars it leaves.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Crime {
    /// A shot fired where people are.
    Gunfire,
    /// Someone was hurt by the player and it was seen.
    Assault,
    /// Someone died at the player's hand and it was seen.
    Murder,
    /// A witness reported the player.
    Witness,
    /// A car set alight or blown up.
    Arson,
    /// A car with someone in it shot at: the driver runs and reports it.
    ShootCar,
    /// An explosion where people are.
    Explosion,
    /// A police car run into.
    RamPolice,
    /// An officer or a police car shot.
    ShootPolice,
    /// An officer killed.
    KillPolice,
    /// A police car destroyed.
    WreckPolice,
    /// A police car stolen (its crew pulled out if they were aboard).
    StealPolice,
}

impl Crime {
    /// Heat added and the floor it sets under the stars.
    pub fn weight(self) -> (f32, u8) {
        match self {
            Crime::Gunfire => (0.07, 0),
            Crime::Assault => (0.4, 1),
            Crime::Murder => (0.8, 1),
            Crime::Witness => (0.3, 1),
            Crime::Arson => (0.5, 1),
            Crime::ShootCar => (0.35, 1),
            Crime::Explosion => (0.4, 1),
            Crime::RamPolice => (0.3, 1),
            Crime::ShootPolice => (0.45, 2),
            Crime::KillPolice => (1.0, 3),
            Crime::WreckPolice => (0.8, 3),
            Crime::StealPolice => (0.6, 2),
        }
    }
}

/// What a step of the wanted level did, for the HUD and the sound.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WantedEvent {
    /// The police lost sight of the player and are searching.
    Searching,
    /// The police saw the player again.
    Spotted,
    /// The stars cleared: the police gave up.
    Lost,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    /// 0..=5; the stars are this rounded up.
    pub heat: f32,
    /// Where the police last saw the player (planet frame).
    pub last_seen: Option<DVec3>,
    /// Seconds since the police last saw the player.
    pub unseen: f64,
    /// Whether the police see the player now.
    pub seen: bool,
    /// Seconds since the stars last went up, for the HUD's flash.
    pub since_raised: f64,
}

impl Default for Wanted {
    fn default() -> Self {
        Self { heat: 0.0, last_seen: None, unseen: 0.0, seen: false, since_raised: 99.0 }
    }
}

impl Wanted {
    /// From a save: the heat only (the police start from scratch).
    pub fn restored(heat: f32, at: DVec3) -> Self {
        let heat = if heat.is_finite() { heat.clamp(0.0, MAX_STARS as f32) } else { 0.0 };
        Self { heat, last_seen: (heat > 0.0).then_some(at), ..Default::default() }
    }

    pub fn stars(&self) -> u8 {
        stars(self.heat)
    }

    pub fn active(&self) -> bool {
        self.stars() > 0
    }

    /// The police are hunting for a player they cannot see.
    pub fn searching(&self) -> bool {
        self.active() && !self.seen
    }

    /// Commit `crime` at `at`. Returns the stars it raised to, if it did.
    pub fn commit(&mut self, crime: Crime, at: DVec3) -> Option<u8> {
        let before = self.stars();
        let (heat, floor) = crime.weight();
        self.heat = (self.heat + heat).min(MAX_STARS as f32);
        if floor > 0 && self.stars() < floor {
            self.heat = floor as f32;
        }
        // An offence is a sighting of sorts: it is reported from here.
        self.last_seen = Some(at);
        if self.stars() > before {
            self.unseen = 0.0;
        }
        let now = self.stars();
        (now > before).then(|| {
            self.since_raised = 0.0;
            now
        })
    }

    /// The radius the police search round the last sighting (m).
    pub fn search_radius(&self) -> f64 {
        search_radius(self.stars())
    }

    /// Seconds out of sight before the stars clear (out of the circle it
    /// goes three times faster).
    pub fn lose_time(&self) -> f64 {
        lose_time(self.stars())
    }

    /// How far through losing them the player is, 0..1, for the HUD.
    pub fn lose_progress(&self) -> f32 {
        if !self.searching() {
            return 0.0;
        }
        (self.unseen / self.lose_time()).clamp(0.0, 1.0) as f32
    }

    /// Advance by `dt`: `seen` whether any police see the player at `player`.
    pub fn step(&mut self, dt: f64, seen: bool, player: DVec3, events: &mut Vec<WantedEvent>) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.5) } else { 0.0 };
        self.since_raised += dt;
        if !self.active() {
            self.heat = 0.0;
            self.seen = false;
            self.unseen = 0.0;
            self.last_seen = None;
            return;
        }
        if seen {
            if !self.seen && self.unseen > 1.5 {
                events.push(WantedEvent::Spotted);
            }
            self.seen = true;
            self.unseen = 0.0;
            self.last_seen = Some(player);
            return;
        }
        if self.seen {
            events.push(WantedEvent::Searching);
        }
        self.seen = false;
        let outside = self.last_seen.is_none_or(|p| (p - player).length() > self.search_radius());
        self.unseen += dt * if outside { 3.0 } else { 1.0 };
        if self.unseen >= self.lose_time() {
            self.heat = 0.0;
            self.unseen = 0.0;
            self.last_seen = None;
            events.push(WantedEvent::Lost);
        }
    }

    /// Wiped clean: busted, wasted, or a fresh start.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

pub fn stars(heat: f32) -> u8 {
    if !(heat > 0.02) {
        return 0;
    }
    (heat.ceil() as u8).min(MAX_STARS)
}

pub fn search_radius(stars: u8) -> f64 {
    90.0 + 45.0 * stars as f64
}

pub fn lose_time(stars: u8) -> f64 {
    12.0 + 7.0 * stars as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64) -> DVec3 {
        DVec3::new(x, 0.0, 6_371_000.0)
    }

    #[test]
    fn the_first_offence_is_a_star_and_crimes_add_up() {
        let mut w = Wanted::default();
        assert_eq!(w.stars(), 0);
        assert_eq!(w.commit(Crime::Assault, at(0.0)), Some(1));
        assert_eq!(w.commit(Crime::Assault, at(0.0)), None, "0.8 is still one star");
        assert_eq!(w.commit(Crime::Murder, at(0.0)), Some(2));
        for _ in 0..20 {
            w.commit(Crime::Murder, at(0.0));
        }
        assert_eq!(w.stars(), MAX_STARS, "capped at five");
    }

    #[test]
    fn a_few_shots_in_a_crowd_are_not_a_star_but_many_are() {
        let mut w = Wanted::default();
        for _ in 0..5 {
            w.commit(Crime::Gunfire, at(0.0));
        }
        assert_eq!(w.stars(), 1, "a shot among people is noticed");
        let mut w = Wanted::default();
        w.commit(Crime::Gunfire, at(0.0));
        assert!(w.heat < 0.1);
    }

    #[test]
    fn hurting_the_police_puts_a_floor_under_the_stars() {
        let mut w = Wanted::default();
        assert_eq!(w.commit(Crime::ShootPolice, at(0.0)), Some(2));
        assert_eq!(w.commit(Crime::KillPolice, at(0.0)), Some(3));
        let mut w = Wanted::default();
        w.commit(Crime::WreckPolice, at(0.0));
        assert_eq!(w.stars(), 3);
    }

    #[test]
    fn hiding_long_enough_clears_the_stars_and_being_seen_holds_them() {
        let mut w = Wanted::default();
        w.commit(Crime::Murder, at(0.0));
        assert_eq!(w.stars(), 1);
        let mut ev = Vec::new();
        // Seen for a minute: nothing cools.
        for _ in 0..600 {
            w.step(0.1, true, at(0.0), &mut ev);
        }
        assert_eq!(w.stars(), 1);
        // Out of sight inside the circle: the time it takes for one star.
        ev.clear();
        let mut t = 0.0;
        while w.active() && t < 100.0 {
            w.step(0.1, false, at(10.0), &mut ev);
            t += 0.1;
        }
        assert!(!w.active(), "lost them");
        assert!((t - lose_time(1)).abs() < 0.3, "took {t:.1} s");
        assert_eq!(ev, vec![WantedEvent::Searching, WantedEvent::Lost]);
    }

    #[test]
    fn leaving_the_search_circle_loses_them_three_times_faster() {
        let mut w = Wanted::default();
        w.commit(Crime::KillPolice, at(0.0));
        let mut ev = Vec::new();
        w.step(0.1, true, at(0.0), &mut ev);
        let far = at(search_radius(3) + 50.0);
        let mut t = 0.0;
        while w.active() && t < 200.0 {
            w.step(0.1, false, far, &mut ev);
            t += 0.1;
        }
        assert!((t - lose_time(3) / 3.0).abs() < 0.3, "took {t:.1} s");
    }

    #[test]
    fn spotted_again_restarts_the_search_and_follows_the_player() {
        let mut w = Wanted::default();
        w.commit(Crime::Assault, at(0.0));
        let mut ev = Vec::new();
        for _ in 0..50 {
            w.step(0.1, false, at(5.0), &mut ev);
        }
        assert!(w.unseen > 4.0 && w.searching());
        w.step(0.1, true, at(40.0), &mut ev);
        assert_eq!(w.unseen, 0.0);
        assert_eq!(w.last_seen, Some(at(40.0)));
        assert!(ev.contains(&WantedEvent::Spotted));
    }

    #[test]
    fn a_restored_level_is_clamped_and_a_cleared_one_is_empty() {
        assert_eq!(Wanted::restored(9.0, at(0.0)).stars(), 5);
        assert_eq!(Wanted::restored(f32::NAN, at(0.0)).stars(), 0);
        let mut w = Wanted::restored(2.5, at(0.0));
        assert_eq!(w.stars(), 3);
        w.clear();
        assert_eq!(w, Wanted::default());
    }
}
