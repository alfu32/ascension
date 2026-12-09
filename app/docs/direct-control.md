# Direct control (tasks 200, 201 and 211)

A person may take direct control of one of their own units: the camera goes to the unit's eyes
(first person) or behind and above it (a chase camera), the keys move it and the pointer aims.
It is free in every edition. It is a thin layer over the orders a click gives: the simulation has
no direct-control order and does not know a person is steering.

## Controls

| Input | Under direct control |
| --- | --- |
| **H** (one own unit selected), or the selection panel's **CONTROL (H)** button | take control |
| **W A S D** (or the arrow keys) | move forward, back and sideways, relative to the view |
| pointer | the reticle; toward the left or right of the picture it turns the view (a dead zone of 14 % of the half-width in the middle, up to 2.4 rad/s at the edge) |
| **Q**, **E** | turn left, right (1.8 rad/s) |
| left click | fire at what the reticle is on |
| **Space** | the unit's ability: a jump toward the reticle, for a unit that jumps |
| wheel | the chase camera's distance (0.6 to 2.5 times its normal reach) |
| **H** or **Escape** | hand the unit back |

An aircraft flies instead of walking:

| Input | An aircraft under direct control |
| --- | --- |
| **W** | open the throttle: it flies on where the view looks until the throttle closes |
| **S** | close the throttle: it holds over its spot, level and facing the way it last flew |
| pointer toward a side, **A D**, **Q E** | steer: the view turns and the aircraft follows it |
| left click | attack what the reticle is on (as on the ground) |
| **L** | land (task 230): a `land` order on the ground in the sights, or straight ahead without ground in them, where the simulation finds room (beside an own airfield, it parks there as for a click); refused on the ground |
| **T** | take off (task 230): a `lift` order; refused in the air |
| **Space** | the old toggle: land as L, or, on the ground, take off as T |
| wheel | the flight camera's distance; in past the nearest, the pilot's view (task 211) |
| **V** | the pilot's view, or back to the flight camera (task 211) |

A spaceship in a star system's space (task 201) flies in the system's plane, seen in the system
view from behind and above:

| Input | A spaceship under direct control |
| --- | --- |
| **W** | thrust on: it flies on where the view looks until the thrust is off |
| **S** | thrust off: it holds where it is |
| pointer toward a side, **A D**, **Q E** | steer: the view turns and the ship follows it |
| left click | attack the ship under the reticle, else the nearest enemy in a narrow cone around the aim |
| **Space** | hold station at the planet, moon or rock under the reticle (or the nearest one in the cone): an `orbit` order. A rock or moon keeps it in the system's space, beside the body, where it claims it as any ship there does; a planet takes it into its orbit, which ends control |
| wheel | the chase camera's distance; in past the nearest, the pilot's view (task 211) |
| **V** | the pilot's view, or back to the chase camera (task 211) |

Taking control is instant, without a menu. Who may be controlled comes from data: an own unit
that has a movement row, is not inside a building or aboard a carrier and is not in orbit, and is
either on a planet (on its ground, or in its air) or, for a unit that moves through space (its
movement class crosses a space terrain), in a star system's plane (the flat surface of the
system's star body), and not bound to its orbit. A spacecraft gets the space camera; an aircraft
(a movement row that takes off) gets the flight camera, farther behind and above it; a unit with
the `biological` body tag (soldiers, riders) is seen in first person, at eye height and slightly
behind the eyes, the unit itself not drawn; any other (vehicles, boats) gets the chase camera,
behind and above it. Aircraft and spaceships fly at their one speed: the simulation has no
throttle, so W and S choose between flying on and holding. Nothing branches on a definition key.

An idle jet or biplane is drawn flying a circle round its spot (tasks 119 and 123), but never the
one under control (task 202): throttle closed, between moves, or after landing and taking off, it
is drawn where the simulation holds it, facing the way it last flew, and the camera behind it
stays put; it turns only when the person steers. Other idle aircraft go on circling, and the one
handed back circles again. With the throttle open the moves are renewed while half of the way to
their point is still ahead, so the aircraft never reaches the point and falls idle in flight. A
spaceship held in its system's plane keeps its heading too.

While in control:

- the pointer is hidden; the reticle drawn in the picture stands in for it, red over an enemy;
- the bottom-left panel shows "DIRECT CONTROL" and the unit's name in its title strip, then its
  health and its main weapon's reload side by side, what it is doing (or why a press did nothing:
  "No enemy in the sights"), and every key, one line each;
- the palette with its tabs, the production queue and the group bar are hidden, and their empty
  frames too (task 201): one frame holds the panel; the minimap stays (the system's, for a
  spaceship);
- the help line names what the reticle is on, and "Left click: fire at it" over an enemy;
- the camera glides after the unit with a time constant of 0.09 s and never goes below the
  ground; a jump of more than 20 tiles (a teleport) is followed at once;
- everything else goes on: other units' orders, cities, research, the assistant (task 193).
  Clicks on the world and other hotkeys wait until control ends.

Control ends when the person hands the unit back, or when the unit dies, is taken aboard, goes
into orbit or otherwise stops qualifying; the event line says which. The camera returns to exactly where it was:
the posed camera is drawn in place of the orbit camera and never changes it. A unit walking when
control ends is given a stop; any attack it was given it goes on with. Afterwards it behaves as
any idle unit does.

The pointer is not captured: GPUI offers no pointer lock, so turning comes from the pointer's
offset from the centre (and from Q and E) rather than from relative mouse motion.

## Spaceships (task 201)

A ship in a star system's plane takes `move` orders there, so the flight scheme serves: the
simulation needs nothing new. The render side differs from the planet's:

- **The camera.** A ship in space is drawn by the zoomable space camera, not the planet camera.
  While a ship is under control the render thread draws through a copy of that camera
  (`ZoomCamera::chased`), anchored to the ship's system at the system level, with no planet in
  hand, whose system camera is the chase camera: 300 system units behind the ship (times the
  wheel's 0.6 to 2.5) and a third of that above the plane, looking a little down past it. The
  copy is made anew each frame; the zoom camera itself never changes, so handing the ship back
  shows exactly what was shown before, whatever level and system that was. The system's plane is
  drawn far larger than the ships in it, so the distance follows the plane, not the ship: a
  frigate crosses about half of it a second. The ship itself is drawn never shorter than 16 % of
  the picture's height (at its true size it would be a few pixels long), and between its two
  newest places, as the planet's units are, so it does not step with the ticks. The camera
  glides after it as on the planet; a jump of more than four of its distances (a ship leaving a
  body's neighbourhood is drawn elsewhere at once) is followed at once.
- **The samples** are framed in the system's plane (face 0 of the star body, x east, y south).
  Near a body a ship is drawn at its body's scale, so the frame's directions are the plane's; in
  open space the plane is drawn stretched along the radius from the star, and the view's forward
  and the aim are turned back into the plane's directions (`space::frame_dir_to_plane`), so the
  ship goes where the view looks. The reticle picks the enemy ship under it as a click would
  (`space::nearest_ship`) and the body under it (a planet, a moon, a rock).
- **Orders.** As an aircraft: `move` ahead where the view looks, 1.6 s of travel between 4 and 16
  tiles, renewed like a walk and kept a tile inside the plane's rim (at the rim the ship stops);
  `stop` when the thrust goes off; `attack` on the ship under the reticle, else on the nearest
  visible enemy in the 12° cone within weapon range plus the look-ahead; never `attack_ground`.
  The ability key gives `orbit` on the body's marker.

A ship in orbit, landed on a planet, or travelling between systems is not taken under control:
it follows `orbit`, `land` and `travel` orders, which have no direction to steer. Neither is a
satellite, which is bound to its orbit.

## The pilot's view (task 211)

An aircraft or a spaceship under control may be flown from the pilot's seat. **V** switches
between the chase camera and the pilot's view; the wheel in past the chase camera's nearest
distance enters it, and the wheel out leaves it (the chase camera then at its nearest). The
choice holds while the same unit stays under control; the next unit starts with the chase
camera. A soldier or a vehicle has no pilot's view: for them V does nothing.

- **The eye.** On a planet it sits at the pilot's seat, found from the model's bounds, never
  from the unit's name: 0.4 of the model's half-depth ahead of its middle on its long axis (a
  unit's model faces its heading with its +z) and 0.65 of its height above its underside (a
  model without bounds uses the box it is drawn as). It looks along the view's heading, the way
  the chase camera does, pitched down past the horizon's dip so the horizon stands about 4°
  above the middle of the picture: on a planet this small the horizon lies well below level at
  flying height. It follows the seat with a time constant of 0.02 s and never goes below the
  ground: at least 1 tile above it, about a standing soldier's eye (the cockpit stands so low
  that the grass drawn near the eye would fill the picture), on the runway, at take-off and over high ground. In space the eye is at the ship, 1.5 system units above the plane (a ship is far
  smaller than a system unit), looking along its heading about 3° down, with a near clip of
  half a unit so ships close by stay in the picture; the system is drawn at the same level as
  with the chase camera.
- **The unit itself** is not drawn (nor its health bar); its shots still fly from it. Other
  units, the reticle, the minimap and the panel are as with the chase camera.
- **The cockpit.** The community edition draws a plain frame around the picture of the world,
  after the world and before the HUD: for an aircraft a canopy bow across the top, two
  windscreen posts and the glare shield along the bottom; for a spaceship a braced viewport with
  two thin mullions and a console. Dark, flat-shaded, no textures; the middle stays clear for the
  reticle. An edition replaces it through the render extension's `cockpit` hook
  (`app/docs/hd-seams.md`).
- **Orders.** None change: the keys give the same orders as with the chase camera. The render
  thread says in its samples whether the pilot's view is on (`Steer::pilot`) only so the panel
  can show it (`HudDirect::pilot`) and name the key back; the simulation thread gives no order
  for it.

## How input becomes orders

Two threads share the work.

**Render thread** (`rom-render/src/direct.rs`, `DriveCamera`). It owns the keys and the pointer
while in control, turns the view, poses the camera and picks what the reticle is on (the unit
itself excluded). It sends `PickEvent::Steer` samples to the simulation thread, each with: the
view's forward and right vectors in the unit's face (per mille), the held movement keys, the
aim, the enemy or ground under the reticle, and running counts of fire and ability presses. A
sample goes at once when a key or press changes; otherwise at most every 100 ms, and only when
the view turned more than about 2° or the aim moved more than half a tile.

**Simulation thread** (`rom-app/src/direct.rs`, `DirectControl`). Before each tick it turns the
newest sample into at most one ordinary order, through the person's own order sink. Every order
waits 4 ticks after the one before: **at most 5 orders a game second**, whatever the input.

| Input | Order |
| --- | --- |
| movement keys held | `move` to a point ahead in the key direction: 1.6 s of the unit's travel, between 2.5 and 9 tiles. Renewed when the direction turns more than about 10° or the unit is within half that distance of the point |
| keys let go after a move | `stop` |
| fire press | `attack` on the enemy under the reticle; else on the nearest visible enemy inside a 12° cone around the aim within weapon range plus 2.5 tiles (plus its look-ahead for an aircraft); else, for a weapon that fires at the ground, `attack_ground` at the point aimed at within range |
| ability press | `jump` toward the point aimed at (or straight ahead at 90 % of the jump range), when the unit jumps and the jump is ready |
| aircraft, throttle open | `move` ahead where the view looks, 1.6 s of flight between 4 and 16 tiles, renewed like a walk |
| aircraft, S | `stop` |
| aircraft, L press | `land`, as the ability press below does for a flyer in the air |
| aircraft, T press | `lift` while it is on or near the ground |
| aircraft, ability press | `land` at the ground in the sights (when the simulation finds room there), or `lift` when it is on or near the ground |
| spaceship, thrust on, S, fire | as an aircraft, in the system's plane (no `attack_ground`) |
| spaceship, ability press | `orbit` on the marker of the body under the reticle, else of the nearest one in the cone |

After an attack or a jump the held keys do not walk the unit again until they change, so a shot
is not cancelled by a key that was already down. A press that finds nothing to do gives no order
and says why on the panel.

The orders are the ones a click gives, so the simulation validates them as usual and the
determinism of the match is untouched: a session's orders are in the journal and a follower
replays them to the same state (`rom-app/src/direct/tests.rs`).

## Network play

The orders go through the same order sink as clicks: in a network match the seat's orders go to
the server, which accepts or refuses them like any other. The camera, the reticle and the samples
stay on the person's machine. The 5-orders-a-second ceiling keeps the traffic of a steering
person below that of a person clicking quickly. Computer players never use direct control.

## Scripts

`key h` takes control of the one unit selected (and hands it back). Under control,
`cam key <w|a|s|d|q|e|use|land|lift> <down|up>` holds and lets go of the movement, turn and ability keys
(`cam key v down` switches to the pilot's view and back, task 211),
`cam point x,y` moves the reticle, `point <entity>` puts it on an entity (through the chase
camera, for a spaceship) and `cam click x,y` fires. The screenshots of tasks 200 and 201 are
taken this way (`app/docs/tasks/200-*-script.txt`, `app/docs/tasks/201-*-script.txt`).

## The pilot's readout (task 230)

Under direct control of an aircraft the panel shows one line under the state: the phase
(FLYING, LANDED, TAKING OFF, LANDING), the SPEED in tiles a game second (the drawn motion,
smoothed over a few ticks; no real-world scale is documented, so no km/h) and the HEIGHT above
the ground below it in tiles (0 while landed). There is no altitude control: the aircraft flies at
its usual height (owner, 2026-12-07). Editions read the same values from `ControlledUnit`
(`flight`, `height`, `speed`) and `HudDirect::flight`.
