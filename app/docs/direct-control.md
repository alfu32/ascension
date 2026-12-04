# Direct control (task 200)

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
| **S** | close the throttle: it holds over its spot (a jet circles it) |
| pointer toward a side, **A D**, **Q E** | steer: the view turns and the aircraft follows it |
| left click | attack what the reticle is on (as on the ground) |
| **Space** | land on the ground in the sights (or straight ahead); landed, take off |
| wheel | the flight camera's distance |

Taking control is instant, without a menu. Who may be controlled comes from data: an own unit
that has a movement row, is on a planet (on its ground, or in its air), is not inside a building
or aboard a carrier, is not in orbit and does not move through space. An aircraft (a movement
row that takes off) gets the flight camera, farther behind and above it; a unit with the
`biological` body tag (soldiers, riders) is seen in first person, at eye height and slightly
behind the eyes, the unit itself not drawn; any other (vehicles, boats) gets the chase camera,
behind and above it. Aircraft fly at their one speed: the simulation has no throttle, so W and
S choose between flying on and holding. Spaceships are not controlled directly (see below). Nothing branches on a definition key.

While in control:

- the pointer is hidden; the reticle drawn in the picture stands in for it, red over an enemy;
- the bottom-left panel shows "DIRECT CONTROL", the unit's name, its health, its main weapon's
  reload, what it is doing (or why a press did nothing: "No enemy in the sights"), and the keys;
- the palette, the production queue and the group bar are hidden; the minimap stays;
- the camera glides after the unit with a time constant of 0.09 s and never goes below the
  ground; a jump of more than 20 tiles (a teleport) is followed at once;
- everything else goes on: other units' orders, cities, research, the assistant (task 193).
  Clicks on the world and other hotkeys wait until control ends.

Control ends when the person hands the unit back, or when the unit dies, is taken aboard or
otherwise stops qualifying; the event line says so. The camera returns to exactly where it was:
the posed camera is drawn in place of the orbit camera and never changes it. A unit walking when
control ends is given a stop; any attack it was given it goes on with. Afterwards it behaves as
any idle unit does.

The pointer is not captured: GPUI offers no pointer lock, so turning comes from the pointer's
offset from the centre (and from Q and E) rather than from relative mouse motion.

## Spaceships

Spaceships are not taken under direct control yet. The simulation would need no change: a ship
in a star system's plane already takes `move` orders there, so the flight scheme above would
serve. What is missing is on the render side: a ship in space is drawn by the zoomable space
camera (system and star-map levels, with their own scales and fades), not by the planet camera
that direct control poses, and the steering samples are framed on a planet's face. A chase
camera for the space levels, and samples framed in the system plane, are the remaining work.
A ship in orbit or travelling between systems follows `orbit` and `travel` orders, which have no
direction to steer.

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
| aircraft, ability press | `land` at the ground in the sights (when the simulation finds room there), or `lift` when it is on or near the ground |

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
`cam key <w|a|s|d|q|e|use> <down|up>` holds and lets go of the movement, turn and ability keys,
`cam point x,y` moves the reticle, `point <entity>` puts it on an entity and `cam click x,y`
fires. The screenshots of task 200 are taken this way (`app/docs/tasks/200-*-script.txt`).
