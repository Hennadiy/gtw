# Pedestrians and crowds

Issue: <https://github.com/galatolofederico/gtw/issues/7>

Pedestrians are a streamed living-world layer, built beside traffic. They
belong to the same detail tile (`src/world.rs`, `BTile`) and use the same
`RoadNet`, surface heights and tile lifecycle: a tile that is not ready has no
pedestrians, and when a building tile is evicted its crowd goes with it.

## Where they walk

`src/roads.rs` now keeps pedestrian-only ways (`RC_PATH`) in
`RoadNet::walks`, separate from `RoadNet::paths` so traffic can never route onto
them. `RoadNet::ped_nodes` is the walk graph: road ends and mid-street junctions
on roads with a sidewalk (`Path::walk`), plus footpath ends. Traffic's `Link`
graph is unchanged.

A pedestrian on a street walks in the sidewalk band, centred `SIDEWALK_W / 2`
from the kerb (the same 1.9 m band the road shader draws). Footpaths are walked
down the middle. Crossings are the painted zebras at the ends of stop lines:
`Path::keep_clear` stores the junction projection and a radius, and the zebra
lies 2.5 m out from the junction edge, so its distance along the path is
`radius - 4` on each side. A walker may only change sidewalk sides at one of
those s coordinates, and waits at the kerb if a moving car is within reach of
the zebra. The body position comes from `Path::sample`/`Path::alt`, so feet stay
on the ribbon the roads are drawn on; there is no fall through a loading tile.

A walker's lateral offset and pavement side are measured to the right of the
way they walk. Turning round (a dead end, or fleeing gunfire) flips both with
the direction (`turn_round`), and changing paths at a junction re-measures
them against the new path from where the body stands, putting any remainder
along the path into the shove they walk off (`settle_onto_path`). Nobody
moves more than one step's distance in a frame: before this, a walker
turning left at a corner, or turning round to flee, was mirrored onto the far
pavement in a single frame.

## Streaming, density and the daily rhythm

`World::update_crowds` is called on the ground (walking, driving, or falling).
It spawns a tile's crowd when the tile edge is within `SPAWN_DIST` (950 m),
clears it beyond `DESPAWN_DIST` (1500 m), and only steps tiles within
`SIM_DIST` (420 m). `MAX_PER_TILE` caps one tile at 420.

`pedestrians::district` approximates a district from the street mix (major
roads, minor streets, footpaths and junctions): downtown, shopping,
residential, park, industrial or rural. Its `crowd_scale` sets how much of the
nominal crowd the district fields. `pedestrians::activity(hour, district)`
gives a 0..1 share through the day; as with traffic, each person has a rank and
the share thins the far crowd. Someone within 65 m of the player is always
drawn, so the player can never bump into an invisible body; someone already
drawn stays until 85 m. Whether a person is drawn (`Ped::shown`) is decided in
`update_crowds` and changes only where the camera cannot see it happen:
behind it, beyond the crowd's draw distance, on a tile still fading in, or
just after a jump. People used to be thinned by distance from the camera at
draw time, so anyone near the 65 m line blinked in and out as the mouse swung
the camera round the player. Spawned groups of
two or three make shopping streets and park paths read as social. About a fifth
of groups gather at junction corners (the nearest thing this map data has to a
station forecourt or a shopping corner), standing rather than passing through.

## Animation

Nearby people use the player's 16-piece `avatar` rig with walk/run/idle motion,
a per-person height and one of the four clothing palettes. A light hit makes
the person stagger back. A car hit faster than 4 m/s throws the body
(`pedestrians::Tumble`): it flies on a ballistic arc with arms and legs
flailing, turns end over end while fast, slides to a stop on the road and
settles face up or face down (`avatar::Struck`, sprawl poses lowered until the
lowest vertex touches the ground). A survivor then gets up through a crouch
(`RISE_TIME`) and walks back to the pavement; a body hit on a crossing stays
where it lands instead of snapping to the kerb. This is a posed, rigid-limb
stand-in for a ragdoll, not articulated physics.

Beyond `FAR_LOD` (55 m) one low-poly body mesh is drawn per person (three
clothing colours, three draw calls for the whole distant crowd), and beyond
`DRAW_FAR` (260 m) nothing is drawn. The near rig costs 16 instances per body;
the far model costs one. There is no per-pedestrian skinned mesh and no extra
drawn geometry for the crossing paint.

## Avoidance and reactions

Each step reads the previous positions in one pass: people pass on their right,
slow behind someone ahead, and keep a hard 0.56 m body separation. They also
give way to the player on foot, parked cars, the kerb/wall band and the lamp
posts/signal poles the road mesh places on the kerb (recomputed from the same
spacing constants; this is an approximation of the actual furniture, not a copy
of every pole). Lane traffic on the carriageway is not steered around: a person
only meets it while crossing.

Reactions are driven by `pedestrians::Alarm` records shared across nearby
tiles:

- gunfire/explosion: people within 45 m flee, some scream; a few run toward the
  disturbance and call for help;
- an impact or death: people nearby flee or gather and call; the first helper
  emits a call;
- police: people stop and watch for a few seconds when officers get out of a
  car nearby (`World::crowd_police`);
- a car approaching at more than 8 m/s: someone close and in its path starts to
  flee.

A traffic car that comes under fire stops for good, and its driver gets out
and runs (`World::traffic_driver_flees`, `pedestrians::escapee`): a fleeing
person starts at the door on the side away from the shooter and runs along
the road away from them, angling onto the pavement as a knocked-down walker
returns to it. Parked cars have nobody in them. An abandoned car taken off
the road out of view comes back as an ordinary car with a driver.

The aircraft's ground blasts and the player's ground weapons call
`World::crowd_gunfire`. The ground weapons hit people through
`World::crowd_ray`/`crowd_shoot` and blasts through `World::crowd_blast`, all on
the crowd's own damage path (see [weapons.md](weapons.md)). `World::crowd_police`
is called when officers deploy. Impacts, deaths and witness events are crimes
on the wanted level (`Game::crime`), which brings the police; see
[police.md](police.md).

## Impacts, damage and death

Traffic cars and the player's car/body are tested as oriented boxes against the
pedestrian's body circle. A moving hit knocks the body back, applies damage
(13 hit points per m/s over 2.5 m/s for traffic, 16 per m/s over 2 m/s for the
player), produces a hit pose and then a down-and-up or dead pose. The player's
vehicle takes a small amount of `VehicleDamage` from a pedestrian impact, and
the crowd reports the offence as a witness. Pedestrians are not solid obstacles
to the player's own capsule: the player walks through the space where they are,
but they give way; this avoids a second character-collision solver.

Corpses remain for `CORPSE_TIME` (22 s), then are removed. Crowds are never
written to the resume save.

## Audio

`pedestrians` emits footstep, chatter, scream and call events with positions;
`Game` places them through `audio::emitter_gain_pan` and the existing event
queue. `audio::WorldAudio` also carries a `crowd` murmur level (nearby live
people), synthesised as a low, slowly swelling whisper in the ground mix. All
one-shot voices use the existing synthesiser; no new audio files or
dependencies were added.

## Performance

`--crowd-check` runs a deterministic synthetic street with no GPU or network:
it spawns the crowd, steps it through walking, crossing, a car strike and
gunfire, draws far instances and prints the measured milliseconds per tick and
the pedestrian count. On the development machine (optimised test profile) 125
pedestrians step in about 0.08 ms/tick; the busiest unit test keeps 159 people
and measures 0.09 ms/tick, and drawing 120 of them all at near LOD costs about
0.24 ms/frame for 19,200 instances. The near-avatar path is only used inside
55 m, so a busy street of 100+ people spends well under a 60 Hz frame's budget.

## Controls

There are no new key or gamepad bindings and no new clickable controls: the
crowd is ambient. Crimes the crowd sees raise the wanted stars (see
[police.md](police.md)).

## Verification

- `cargo test pedestrians::tests` covers sidewalk/kerb clamping, crossing at
  the painted zebra, stable group avoidance, gunfire/help reactions, traffic
  impacts and witness events, the weapon/police hooks, turning at nodes, the
  time-of-day curve, and a 100+ pedestrian LOD/frame-budget check;
  `nobody_jumps_at_a_junction_a_dead_end_or_when_fleeing` walks a crowd round
  an L-shaped corner with gunfire for 80 s and fails on any jump over 0.6 m
  in a frame (it fails with an 11.8 m jump without the fix), and
  `a_driver_escapes_from_the_door_onto_the_pavement_and_away` checks an
  escaping driver.
- `world::tests::the_night_thins_the_crowd_only_where_nobody_is_looking` and
  `a_car_under_fire_stops_for_good_and_its_driver_runs` cover thinning out of
  view and the abandoned car.
- `cargo test world::tests::a_crowd` and the `pedestrian` world tests cover
  spawn/despawn at streaming distance, finite near/far instances, and a driven
  car hurting a pedestrian.
- `cargo run -- --crowd-check` is the headless proof; `cargo test --test gtw_smoke`
  runs it and checks the CLI.
- Visual checks that remain manual: walking a busy district at day and night,
  watching LOD transitions, driving into a crowd, and watching a blast scare a
  street. The renderer is only numerically checked headless (finite instance
  matrices, mesh ids), not pixel-checked.

## Known limitations

- OSM land use and transit stations are not available in `BuildingData`; the
  district mix is inferred from the road network, there is no explicit station
  crowd, and junction groups stand in for public-space gatherings.
- The crowd reacts to aircraft ground blasts and the player's ground weapons.
  Police rounds pass through people, and police cars do not hurt them.
- Street furniture avoidance uses the lamp/signal spacing constants rather
  than the exact mesh furniture, and parked-car avoidance covers the kerbside
  cars the tile already keeps.
- Thrown bodies are posed and simulated as one rigid body, not a multi-body
  ragdoll; they do not bounce off walls or other cars.
- Traffic brakes for a person or body in its lane (`pedestrians::in_the_road`)
  and edges past a body slowly, but people still wait for a gap at the zebra
  rather than claiming right of way.
- The wanted level is saved with the weapons; the police and pickups are not.
