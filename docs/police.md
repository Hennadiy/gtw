# Police, wanted level and pickups

Crimes on the ground earn wanted stars. The police send patrol cars, and
officers get out to arrest the player or shoot. Ammunition and first-aid
crates lie around the streets, so running out of rounds is no longer the end
of a fight.

The code is split the same way as the weapons:

- `src/wanted.rs`: the wanted level, crimes, stars, and how the player
  loses the police. Pure model, unit-tested.
- `src/police.rs`: police cars and officers (the player's own `Vehicle` and
  `Character`, driven by simple brains). Unit-tested on synthetic flat
  ground with a wall.
- `src/pickups.rs`: where crates go, what they hold and when they come back.
  Unit-tested.
- `src/chase.rs`: connects the three to the game: sight checks, dispatch,
  shots, damage, BUSTED and WASTED, drawing, sirens, the minimap and the HUD.

There is no second world. Police cars use the same car physics, collision
boxes, roads (`World::road_guide`, `World::road_spawn`) and surface queries as
the player's car. Officers use the player's body. Police shots go through the
game's own weapon ray (`arms::cast`).

## Wanted level

Crimes add *heat* from 0 to 5. The stars shown are the heat rounded up, so the
first offence that is seen is one star. Hurting the police puts a floor under
the stars straight away.

| Crime | Heat | Fewest stars |
| --- | --- | --- |
| A shot fired where people are | 0.07 | — |
| Someone hurt by the player (seen) | 0.4 | 1 |
| Someone killed by the player (seen) | 0.8 | 1 |
| A witness report | 0.3 | 1 |
| A car set alight (always reported) | 0.5 | 1 |
| A car with its driver in it shot at (the driver runs and reports it) | 0.35 | 1 |
| An explosion | 0.4 | 1 |
| Ramming a police car | 0.3 | 1 |
| Shooting an officer or a police car | 0.45 | 2 |
| Killing an officer | 1.0 | 3 |
| Destroying a police car | 0.8 | 3 |
| Stealing a police car | 0.6 | 2 |

The crowd's existing reports feed it: impacts, deaths and witnesses
(`handle_crowd_events`), gunfire, arson, shooting at an occupied car and
explosions (`firefight.rs`). Punching someone is an assault through the same
crowd path as a shot. The
old 30-second decay of the crowd's wanted value is gone.

**Losing them.** While any police car (120 m) or officer (85 m) can see the
player along a clear line, the last-seen point follows the player and nothing
cools. Anyone within 14 m is seen through walls. Once out of sight, the
police search a circle of 90 + 45 × stars metres around where they last saw
the player. Staying hidden for 12 + 7 × stars seconds clears the stars. Out
of the circle the clock runs three times faster. Until a car has come within
sight range of the search, the clock does not run inside the circle: you
cannot hide from police who have not come looking yet. In the air the clock
always runs, because nobody on the ground can follow an aircraft.

## Police response

| Stars | Cars | Behaviour |
| --- | --- | --- |
| 1 | 1 | chase and arrest; no shooting |
| 2 | 2 | arrest if close, shoot if not |
| 3 | 3 | shoot on sight, ram the player's car, shoot from the car |
| 4 | 4 | faster, more accurate |
| 5 | 6 | everything they have |

**Dispatch.** Cars appear on a road 140–260 m away, out of the camera's view,
and not on top of a traffic car. While the player is hiding, they appear
around the last-seen point instead of around the player. A new car comes
every 6 − 0.8 × stars seconds until the table's count is reached. Cars further
than 650 m away are recalled. While the police are searching, distance is
also measured from the last-seen point, so cars sent to search there are not
recalled at once because the player is far away.

**Driving.** A police car drives straight at its goal when it is close, in
plain sight, or when the road would only lead away from it; otherwise it
follows the road network. The goal is the player, or random points in the
search circle while searching. Top speed is 26 + 4.5 × stars m/s (110 km/h
at one star, 175 km/h at five). A car more than 90 m behind is driven up to
20% harder, never past the sedan's 52 m/s top speed. Near a
player on foot, or a player whose car has stopped, it brakes to pull up
short, and its two officers get out. At three stars it rams a moving
player's car. A car that pushes on but gets nowhere backs out with the
wheel turned.

**Weaving through traffic.** The driver looks ahead about 1.8 s (10 to 45 m)
along its heading. The nearest car in its path that it is gaining on
(traffic, parked cars, wrecks, other police, and the player's car below
three stars) makes it aim at a point beside that car with room to spare.
It passes on the side it was already turning towards, unless the obstacle is
on that side. The closer the obstacle, the more this aim overrides the
chase. If the gap is too short to swerve at that speed, it eases off and
brakes (`police::steer_clear`).

**Flanking.** Each car takes a side as it is sent: the first comes straight
from behind, the next on the player's left, the next on the right, then
round again (`police::flank`). Chasing a car, the side cars aim beside it,
at a gap of both half-widths plus 1.4 m. Below three stars they ride
alongside. From three stars the gap closes over the last 25 m, so they hit
the side while the car behind rams the rear. Coming at a player on foot,
the side cars approach from 9 m to either side, so the crew arrives from
several directions.

**Shooting from the car.** From three stars, a pursuing car with both
officers aboard has the passenger fire three-round bursts from the window
facing the player. The player must be seen, 4 to 45 m away, with a clear
line from the window. The spread is the officers' spread for the range and
the closing speed, half as wide again. Rounds go through the same trace and
damage as officers' rounds, so in a car about one in three comes through
the glass. After three failed attempts it is taken away once out of
sight (after six, at any distance over 60 m) and dispatch sends another.
Collisions with the player's car go through the same traffic-hit path as
any other car.

**Catching up.** Cars and officers keep track of whether they are getting any
closer to the player, or to where the player was last seen (`Unit::stall`,
`Officer::stall`). Once a second, `Game::police_catch_up` deals with the ones
that are not, but only where the camera cannot see it happen: further than
260 m off, or out of view and more than 30-40 m away.

- A pursuing car that has backed out twice without getting free, has got no
  closer for 8 s while still outside reach (60 m of a player in sight, or
  the search circle plus 40 m), or is over 320 m away, is moved. It goes to a
  road 70-150 m from the player (or the last-seen point) that is out of view,
  clear of traffic and at least 30 m closer than it was, facing the player
  along the road. It keeps its crew, hit points and damage. At most one car
  moves each second, the worst first.
- An officer who has got no closer to the player for 6 s (pinned against a
  wall, more than 12 m off), or no closer to the car for 4 s while going back
  to it, gets back in the car at once. A car whose crew is back takes up the
  chase, so a single stuck officer can no longer hold a car at the kerb.

New cars also come in facing the player along their road, rather than
whichever way the road ran.

**Officers.** Officers run at the player. At one or two stars, a player who
stands still within 1.7 m for 1.6 s is handcuffed (the arrest bar fills on the
HUD; moving resets it). From two stars, officers in range and in sight stop
and fire three-round bursts. Spread narrows with the stars, widens with
distance and with the player's speed, and each round does 4 + 1.2 × stars
damage. In a car, the body stops most rounds; about one in three comes
through the glass. Police rounds do not hit bystanders. When the player
drives off, gets out of their sight more than 55 m away, or the stars clear,
officers run back and get in, and the car carries on the chase or leaves.

**Fighting back.** An officer has 100 hit points, so three rifle rounds put one
down. An officer who goes down drops a full rifle magazine (30 rounds) as a
pickup. A police car has 140 hit points against weapons; when they run out it
catches fire and becomes a wreck like any other car, and it can be blown up by
a rocket. Running officers down with a car works like running down
pedestrians. Each of these is a crime (see the table).

**Stealing a police car.** A police car that is stopped or crawling (under
4 m/s), with a side within 1.6 m of the player, can be taken with the
normal interact control. The prompt reads "Steal the police car". It
comes before traffic and parked cars, after the player's own car. The car
leaves the force with its damage. Anyone still aboard is pulled out on the
player's side, staggered, and goes after the player on foot. Stealing is a
crime (two stars at least). The car keeps its white paint and light bar,
and in it the horn (B, or L3 on a gamepad) switches the siren and the
flashing lights on and off. The player's siren is mixed as the nearest
siren. Officers whose car was stolen or destroyed keep chasing on foot.
They have no car to go back to, so when the stars clear, or when they are
left more than 150 m behind, they are removed once out of the camera's view.

**BUSTED.** The player is taken out of the car, all spare rounds are confiscated
(the loaded magazines stay), the weapon is holstered, the stars clear and the
police go.

**WASTED.** Dying on foot, in a fall or at the wheel shows WASTED. The
player comes back as before, with the stars cleared and the police gone.

## Pickups

Crates sit on the pavement next to roads, about one in each zoom-17 map tile
(roughly 300 m across) within 420 m of the player. Where they go is a hash of
the tile, so the same street always has the same crate.

| Crate | Colour | Holds | Comes back after |
| --- | --- | --- | --- |
| Rifle rounds | amber | 90 | 75 s |
| Rockets | red | 4 | 120 s |
| First aid | green | 50 health | 90 s |

A crate spins and glows, and shows on the minimap as a small square in its
colour. Walk or drive over it (within 1.7 m) to take it. Rounds go into the
weapon's spare first, then into an empty magazine. A crate you have no room
for stays where it is. Officers' drops disappear after 60 s. Crates wait
until the ground under them has loaded, and never go in water or inside a
building.

## HUD, minimap and sound

- **Stars:** top right; new ones flash. While searching, an "evade" bar shows
  how close the player is to losing them.
- **Arrest bar:** shown while being handcuffed.
- **Banner:** a large BUSTED or WASTED.
- **Messages:** "Spotted!", "The police lost sight of you", "You lost the
  police", "Officer down", and the amount from each pickup, in English and
  French.
- **Minimap:** police cars are flashing red and blue dots, officers small
  dots, and pickups coloured squares. While searching, a red circle shows
  the search area.
- **Sound:** police cars carry a synthesised wail in the ground mix (the
  nearest two, panned), their engines are traffic emitters, police shots are
  the rifle's shot, and pickups play a short chime.

## Save

The heat is saved with the weapons, as before (`SavedArms::wanted`, schema
version 2). A resumed game keeps its stars and starts the search from where
the player is. The police and the pickups are streamed with the world and
not saved. A police car the player took is saved as their car with
`SavedCar::police` (schema version 3), so it comes back with its light bar.
Version 1 and 2 saves still load, with every car an ordinary car. The siren
starts off.

## Controls

There are no new bindings. The usual walking, driving and weapon controls are
all that is needed: run, hide, shoot back, or walk or drive over a crate.
Interact steals a stopped police car. In a police car the horn action
switches the siren instead of honking.

## Verification

- `cargo test` runs the unit tests:
  - `wanted`: stars and floors, losing them inside and outside the circle,
    being spotted again, save clamping.
  - `police`: cars and behaviour per star level; a car drives to a player on
    foot and deploys; arrest at one star; a running player is not
    arrested; shots at three stars aimed at the player; a wall blocks sight;
    officers go down to rifle rounds and bodies are cleared; the crew
    reboards and the car leaves when the stars clear; ramming at three
    stars; a stuck car backs out; the player's car knocks officers down; the
    driver steers toward its aim; a boxed-in car is flagged as stalled and,
    once moved, reaches the player and lets its crew out; an officer pinned
    against a wall stalls and gets back in; officers head back to the car
    once the player is out of sight; a stolen car leaves the force, its
    crew is pulled out and chases on foot, and stands down when the stars
    clear; the passenger fires from a pursuing car from three stars, not
    at two; a car steers round a car stopped in its lane without touching
    it and still reaches the player; the cars take the three sides; the
    driver swerves round what is ahead, not what is behind or to the side,
    and not round a player's car it means to ram; a car searching the
    last-seen point is not recalled because the player is far away.
  - `save`: a stolen police car round-trips, and a version 2 car without
    the field loads as an ordinary car.
  - `pickups`: deterministic cells, placement on the pavement and waiting for
    the ground, refilling ammunition and health, respawn, and drops taken
    once and expiring.
  - `audio`: the pickup chime is among the one-shots checked, and a siren
    stays silent when the ground mix is off.
- `cargo test --test gtw_smoke` runs `--police` headless on flat ground,
  offline, with `--graphics low`. The script commits an assault and stands
  still until arrested. Then it takes the rifle and shoots at the police,
  puts an officer down and picks up the dropped magazine. It steals a
  stopped police car, switches its siren on with the horn and gets out.
  Finally it moves 900 m away out of sight until the police give up. It checks for each step.
  Ten runs in a row passed, each in under 80 s of game time.

Not yet checked by hand: the look of the police cars, light bars, officers
and crates from the normal cameras, by day and at night; the siren level
against traffic; and a chase through a real, streamed city online. The
headless runs check behaviour, not pixels.

## Limitations

- No cover or group tactics on foot. Officers run straight at the player;
  one who gets stuck is put back in the car out of sight rather than walked
  round the obstacle. Flanking is for the cars only.
- Police cars steer round other cars, but not round buildings, kerbs or
  street furniture; for those they rely on the road graph and on backing
  out.
- The catch-up moves cars and officers only out of the camera's view; a car
  stuck in plain sight still has to back out by itself.
- No helicopters, road blocks or SWAT. Five stars is just more cars, faster
  and more accurate.
- Police cars follow the road graph greedily and drive straight when close.
  In a dense street grid they can take odd routes. A boxed-in car is
  replaced rather than steered out cleverly.
- Police rounds pass through the crowd, and police cars do not hurt
  pedestrians.
- Traffic does not pull over for sirens, the police's or the player's;
  police cars weave round it instead.
- The police treat a stolen police car like any other car.
- The player cannot shoot from a car, so a car chase is about escaping.
- Busted and wasted have no money or hospital penalty, because the game
  has no money yet.
