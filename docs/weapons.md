# Ground weapons

On foot the player always has a weapon: the fists, a rifle and a rocket
launcher. They are always available. They do not depend on the arcade setting, and they are
separate from the aircraft's missiles (`src/weapons.rs`), which stay behind
arcade mode.

The model is in `src/arms.rs`: magazines, rate of fire and reloading
(`Arsenal`), the path a shot takes through the world (`cast`), rocket flight
(`Rocket`) and a destroyed car's tumble (`Wreck`). It has no GPU, network or
streamed world, and its unit tests run on synthetic flat ground.
`src/firefight.rs` connects it to the game: input, hits, explosions, effects,
sound, drawing and the HUD.

## Controls

| Action | Keyboard | Mouse | Gamepad |
| --- | --- | --- | --- |
| Next weapon (fists → rifle → launcher) | `X` | wheel | `X` |
| Fire (punch with the fists) | `F` | left button | `RT` |
| Aim (hold; the guard with the fists) | `Q` | right button | `LT` |
| Reload | `Z` | | `B` |

These are the foot-context actions `fire`, `aim`, `weapon_next` and `reload`
(`bind::FOOT_ACTIONS`, `padmap::FOOT_LAYOUT`), and they can be rebound in
**Settings → Controls → On foot**. The mouse buttons, the wheel and the pad
drive the same actions; there is no separate code path.

On foot (swimming included) the game always takes the mouse for the view, as
it does in the cockpit, and `W`/`A`/`S`/`D` move relative to it. The look keys
turn it too: up raises the view.

- **A firearm in hand:** the body turns with the camera, `A`/`D` step sideways,
  the camera moves over the right shoulder and the crosshair marks the middle
  of the view. Holding aim brings the camera closer, narrows the view from 60°
  to 42°, slows the body to a walk and tightens the spread. In first person
  the weapon is held low on the right of the view and comes up under its
  middle to aim.
- **The fists:** the camera sits further back and nearer the middle, and the
  body turns to run wherever the keys send it, sprinting in any direction.
  Holding aim raises the guard and brings the over-the-shoulder view in. A
  punch, or aiming, turns the body to face where the view looks, so the
  punch lands where the dot is.

Shots go where the crosshair points. A ray from the camera finds the aim
point, and the round or rocket then flies from the weapon's muzzle to it. A
wall right beside the player therefore stops the shot, even if the camera
can see past it.

## The fists

There is no unarmed state: the fists are the weapon in hand when nothing else
is. Fire throws a jab, alternating hands, one every 0.42 s while it is held
(`arms::PUNCH_INTERVAL`). The guard comes up while aiming and for a moment
after each jab (`avatar::Held::Fists`, posed with the arms' two-bone IK; the
chest turns behind the punching arm).

A jab reaches 1.35 m from the chest towards where the view looks
(`PUNCH_REACH`). It is traced along five short lines through the game's own
weapon ray (`Game::trace_with`): straight ahead, a little to each side, lower
down, and down at the ground for someone lying there. The nearest person,
officer, car, wall or tree met is struck. A person takes 22 hit points
(`PUNCH_DAMAGE`) through the crowd's `crowd_shoot` path, with its hit
reaction, witness report and wanted level. An officer takes the same through
`hurt_officer`, which is assault on the police. A car takes 0.5 of wear and
other solid things just knock. The punch has its own sound: a whoosh, then a
meaty thud on a body or a dull knock on anything else (`audio::Event::Punch`).
Punches use no rounds, never reload and do not alarm the crowd as gunfire
does. Swimming, the fists are lowered and cannot punch.

## The weapons

The firearms are generic and fictional, not models of a real product. The
figures are game figures within the range of their real classes.

| | Rifle | Rocket launcher |
| --- | --- | --- |
| Class | 5.56 mm-class carbine | reloadable shoulder-fired rocket |
| Magazine / spare at start / most spare | 30 / 180 / 300 | 1 / 9 / 20 |
| Rate | about 650 rounds/min, automatic | one per trigger pull |
| Reload | 2.3 s | 2.6 s |
| Range | 420 m | 95 m/s for 4.6 s, then it self-destructs |
| Spread, from the hip / aimed | 1.6° / 0.34°, plus up to 1.7° of bloom | 0.7° / 0.17° |

The last round in the magazine starts a reload automatically. Pulling the
trigger on an empty weapon reloads it, or clicks when there is nothing left
to load. Switching weapons cancels a reload in progress.

For reference, a real carbine fires at 600-900 rounds/min from a 30-round
magazine. A WWII bazooka rocket left the tube at about 80 m/s, and an RPG-7
grenade at about 115 m/s before its sustainer.

The rocket drops at 0.35 g, because its motor holds most of its weight up.
It explodes on the first person, car, wreck, wall, ground or tree trunk it
meets.

## Hits

**People.** A body is a capsule from the feet to the top of the head, 0.28 m
round (`pedestrians::ray`). A rifle round takes 38 hit points, so three kill.
Hits go through the crowd's own `hurt` path: hit pose, down or dead pose,
screams and reactions. Every hit also reports a witness by the player, so
the wanted level rises as it does when running someone over. Shots fired
nearby startle the crowd (`World::crowd_gunfire`).

**Cars.** Shots stop on the same oriented boxes the player's body and car
collide with (`World::traffic_bodies_near`), using each model's roof height.
A car has 100 hit points against weapons, and a rifle round takes 7. Each hit
throws sparks and sometimes glass, slows a moving car, and makes it brake. The
first round into a moving car makes its driver get out and run
(`World::traffic_driver_flees`): the car stops for good, a fleeing person
leaves from the door away from the shooter, and the driver reports it
(`Crime::ShootCar`, one star). A car below 55 smokes from the bonnet. At 0 it
catches fire: its driver gets out first if still aboard, it leaves the
traffic and becomes a burning `Wreck`, and that is always reported
(`Crime::Arson`), whether or not anyone else is about. It goes up 3.5-6 s later, or sooner if
it is shot again or caught in a blast. The player's own car, left standing,
can be shot and destroyed the same way.

**Walls and ground.** A round throws grit off a wall, with sparks on stone,
and soil, or powder snow, off the ground. Bullets do no structural damage.

## Explosions

`Game::explode` handles a rocket's warhead and a car's fuel (`CAR_BLAST`,
slightly weaker). Each explosion produces:

- a short flash, a fireball a few metres across, burning fragments, and
  smoke rising off it, plus dust thrown out low when it hits the ground or
  a wall;
- a light flash and a boom, quieter with distance;
- damage to people inside 9 m: always fatal inside 3 m, then falling off to
  nothing at the edge. They are thrown away from the blast, and witnesses
  report the player;
- damage to cars: inside about 3 m they go up at once and are thrown into the
  air with a tumble; further off they are damaged and pushed, and may catch
  fire with a short fuse. Burning cars nearby go up soon after, so a street
  of parked cars can chain-react. Burnt-out wrecks are thrown about;
- damage to the player on foot, including from their own rocket. Shooting a
  wall at your feet hurts. The player is also knocked back;
- damage to buildings: the building it went off against breaks round the
  blast through the aircraft's destruction system (`Game::break_building`,
  4 MJ against `destruct::resistance`). A shed or garage collapses, a house
  loses a corner, and anything bigger gets a hole. Small, low buildings
  (sheds, garages) beside the blast come down too. Under the photorealistic
  3D tiles, the building is cut out of the mesh as it is for an aircraft;
- trees within 5 m knocked over, and a scorched crater in open ground.

## Wrecks

A destroyed car is a `Wreck` owned by the game, not the tile's traffic. While
it burns before going up, it keeps its paint and rolls to a stop. When it
explodes it is thrown up a few metres with a tumble, bounces, and settles flat
on its wheels or its roof. The shader chars it to a mottled black and rust
(`inst.wgsl`, negative `ext.z`), crumples the body, and turns off its glass
reflections and lamps. Flames lick over the roof and up the flanks for 28 s,
and smoke rises for longer.

Wrecks are solid to the player's car and body (`TrafficKind::Wreck`). They
are cleared after 150 s or once 900 m away, and at most 24 are kept. A wreck
waits while the ground under it is still loading, so it never falls through
the world.

## HUD and save

The weapon panel sits above the health panel whenever the player is on foot.
It shows the weapon (the fists too), the rounds in the magazine and in
reserve, a reload bar, and "Out of ammo". The crosshair opens with the
spread; with the fists it is a small dot.

The weapon in hand, each weapon's loaded and spare rounds, and the wanted
level are player state. They are saved in the resume snapshot (schema version
2, `save::SavedArms`). The fists are saved under the name the bare hands always
had, `unarmed`, so saves stay readable by older and newer builds alike.
Version 1 saves still load, with a fresh arsenal. A
weapon this build does not know, or a wanted level that is not a number, makes
the save corrupt, so it is ignored. Rockets in flight and wrecks are not
saved.

## Verification

- `cargo test` covers the model and its integration with unit tests:
  - `arms::the_fists_are_always_in_hand_and_jab_at_their_own_pace`: the fists
    at the start, three jabs in a held second, no rounds or reloads, and the
    save name;
  - `avatar::the_fists_guard_and_jab_with_alternate_hands`: the guard comes up,
    each jab drives its own fist out, the other stays;
  - `world::a_car_under_fire_stops_for_good_and_its_driver_runs`;
  - `arms`: the ray against the ground, walls and car boxes, shots from
    inside a footprint or under a canopy, rate of fire and reloading,
    single-shot and empty behaviour, weapon switching, save clamping, spread,
    rocket drop, a wreck's throw and settle, a wreck waiting for the ground,
    blast fall-off, mesh sizes;
  - `pedestrians`: the first person on the line is hit, three rounds kill,
    witnesses are reported, the dead are passed over, and a blast kills
    nearby while sparing people further off;
  - `avatar`: both hands on the weapon, which points exactly where it is
    aimed, at several pitches and speeds;
  - `save`: weapons round-trip, version 1 saves still load, bad records are
    rejected;
  - `audio`: a rifle shot, footsteps, voices, a reload, a bullet hit and a
    scrape are heard with the aircraft not live (`p.live = 0`), are not faded
    by the parked aircraft's distance, and fall silent with the ground mix.
- `cargo test --test gtw_smoke` runs `--firefight` headless on flat ground.
  The script takes the rifle to the nearest car (or puts a standing one down
  if there is none), fires until it catches fire and goes up, then fires a
  rocket and checks that the save carries the weapons. Traffic is solid only
  when it is drawn, so this run uses `--graphics low`: very low turns cars
  off.
- `--firefight` was also run online in central Buenos Aires. It found a moving
  car, set it alight and blew it up, then fired its rocket into a building
  and broke the building. Screenshots were checked for the held poses from
  the side and three-quarter, the over-the-shoulder and first-person views,
  flames and smoke on a burning car, the explosion, the charred wreck, and the
  crater.

## Limitations

- No bullet penetration, ricochets or bullet drop. Bullets do not damage
  trees.
- No persistent bullet holes or scorch marks on walls. Only open ground keeps
  a crater, and craters share the world's eight-crater list.
- Car damage is a single hit-point pool: no individual doors, tyres or glass.
- Under the photorealistic 3D tiles, walls are found by marching against the
  mesh's top surface, a height field: overhangs, arcades and tree crowns
  count as solid down to the ground. A building a rocket has broken becomes
  the destruction system's loose pieces, and shots then pass through them.
- People who are hit play the crowd's rigid hit, down and dead poses, not a
  ragdoll.
- Weapons cannot be used from a car, in flight or while swimming.
- Punches are a reach test along a few lines, not a contact between the
  animated fist and the body; there is no blocking, grappling or kicking, and
  people do not fight back with their fists. Spare rounds come from
  the crates on the pavements and from officers' drops (see
  [police.md](police.md)).
- The police respond to the wanted level; see [police.md](police.md).
