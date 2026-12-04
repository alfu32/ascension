# Task 200: Take direct control of a unit (first person), in every edition

The owner, 2026-12-04 (verbatim): "… and utimately the possibility for the player to take any
of the units and play them as if they would play an FPS ( planes and spaceships included )."

Decision (owner, 2026-12-04): **free in every edition.** It follows the 2026-11-30 rule that
gameplay features are free. The rule is in every build, so community and HD players keep
playing together. The HD program (private repository) only makes it look better.

Runs after task 199: both touch `rom-app` and `rom-render`.

## What the player gets

- **Taking control.** Select one own unit and press a key (for example `F`) or a button in the
  selection panel. The camera goes to that unit: behind it for vehicles and aircraft, in first
  person for soldiers.
- **Controls.**
  - Ground units: `W A S D` move. The mouse turns and aims.
  - Aircraft: the mouse steers, and `W`/`S` set the throttle.
  - Space: the mouse steers, and `W`/`S` set the thrust.
  - Left mouse button fires the unit's main weapon. If it has one ability, a key uses it.
  - `Esc` hands the unit back: it keeps its last order and its own automatic behaviour.
- **HUD while in control:**
  - an aiming reticle;
  - the unit's health and its weapon's reload;
  - a small map;
  - a hint line for the keys.
  The rest of the HUD is hidden, and the match goes on around the player.
- **The match does not stop.** The player's other units, cities and research go on as before;
  the computer-assisted affairs (task 193) can run them meanwhile.

## Rules (simulation, every build)

- **New orders** (hard rule 3: one way in), at most one steering order per controlled unit per
  tick:
  - take control of a unit;
  - steer it: a move direction, an aim direction, fire on or off, ability on or off; integers
    only;
  - release it.
- **Steering persists.** The last steering order holds until a new one comes, so a client sends
  one only when the input changes. That keeps network play light. Network matches carry the
  orders through the journal like any other, with the usual delay.
- **While controlled,** the unit does not choose targets or paths itself.
  - It moves at its own speed, with the same collision, terrain, borders and flight layers as
    ever.
  - Firing shoots its weapon in the aim direction. It hits the first enemy inside the weapon's
    range and a narrow cone around the aim, with the weapon's own damage, reload, projectile
    speed and the target-layer rules. If nothing is in the cone, the shot is fired and misses.
  - A curfew (task 184) still forbids attacks during its hours.
- **Aircraft and spaceships.**
  - They use the flight layers and heights the simulation already has.
  - If true climbing and diving would need a new stat or column (turn rate, climb rate), stop
    and report it (hard rule 5); do not invent one locally.
  - Phase B may ship with steering in the plane of the flight layer only.
- **One unit per player at a time.** Losing the unit ends the control, and the camera returns.
- **Determinism (hard rule 1):** integers and fixed point only, iteration in id order. Add a
  scenario test that runs a controlled unit's steering script twice and compares state hashes,
  and one that replays it from the journal.
- **Hashes.** The playthrough, ascension and duel results stay unchanged when nobody takes
  control.
- **Computer players** never use it.

## Phases

- **A. Ground units:** soldiers and vehicles. Released on its own.
- **B. Aircraft, then spaceships:** in the air layer and in space (system view). Released after
  A.

## Where

- `rom-sim`: the orders, the controlled-unit state, steering, and firing along the aim.
- `rom-app`: input, the camera mode and the HUD reticle.
- `rom-render`: the first-person and chase cameras, and the reticle.
- Possibly `rom-rules`, only if a stat is missing; report it first.
- Docs: `app/docs/direct-control.md` (new): the controls, the rules, the network behaviour.

## Read first

- `AGENTS.md`, `CLAUDE.md`, `app/docs/editions.md`.
- `app/docs/hd-seams.md` (task 199).
- `rom-sim`: orders, movement, combat, flight layers, `airlift.rs`, drones.
- `rom-app`: input, camera, selection, the HUD and the order sink.
- `rom-render`: `camera.rs`, `orbit.rs`, `zoom.rs`.

## Done when

- **Phase A:**
  - the gate is green;
  - hashes and the duel table are unchanged;
  - the determinism and replay tests pass;
  - screenshots show a soldier and a tank under control, with the reticle, firing, and a hit.
    Take them with the game's `--script` path and open each with Read; nothing from the desktop
    may appear in them.
- **Phase B:** the same for an aircraft and a spaceship.
