# Task 200: Take direct control of a unit (first person), in every edition

The owner, 2026-12-04 (verbatim): "… and utimately the possibility for the player to take any
of the units and play them as if they would play an FPS ( planes and spaceships included )."

Decision (owner, 2026-12-04): **free in every edition.** It follows the 2026-11-30 rule that
gameplay features are free. The rule is in every build, so community and HD players keep
playing together. The HD program (private repository) only makes it look better.

**Priority (owner, 2026-12-04, verbatim):** "i dissagree that FPS changes matters
fundamentally, instead of controlling one unit through mouse clicks orders, you just handle it as
you do your minecraft character .... it builds on top of the existing .... existingng orders
giiven in the game still continue to execute ... this is a minor adaptation on top of the
gam,eplay .... the player takes on this unit, and then the user can get out ... it can be in and
out frequently ... i dont see the problem .... i'd do this adaptation first, deliver it with
priority while the rest of HD features will take time to finalise."

So this task runs **first**, before task 199 (both touch `rom-app` and `rom-render`). It is a
thin layer on top of the existing orders.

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

## How: the existing orders, given continuously

- **No new rules in the simulation.** The controls turn into the ordinary orders a click gives
  today, sent from the player's machine through the usual order sink (hard rule 3):
  - **moving:** while a movement key is held, a move order to a point a short way ahead in the
    direction of travel, renewed as the direction changes or the unit nears the point (a few
    times a second at most, never every frame);
  - **releasing the keys:** a stop order;
  - **firing:** an attack order on the enemy under the reticle, or the nearest one inside a
    narrow cone around the aim within the weapon's range; clicking again keeps it;
  - **an ability:** its ordinary order.
- **Everything else goes on.** The player's other units keep executing the orders they have,
  and cities, research and the computer-assisted affairs (task 193) carry on.
- **In and out often.**
  - Entering and leaving take one key, with no delay and no menu.
  - On leaving, the unit stays where it is with its normal automatic behaviour (it defends
    itself, as an idle unit does). It keeps no hidden state.
  - The camera returns to where it was before.
- **Network play** works as for clicks: the orders go through the journal with the usual delay.
  Limit the order rate so that a match is not flooded; a few orders a second per controlled
  unit is the ceiling.
- **Hashes.** The simulation does not change, so the playthrough, ascension and duel results
  are untouched.
- **Determinism tests:**
  - a scripted control session (keys over time → orders) replays from the journal to the same
    hash;
  - the order rate stays under the ceiling.
- **Computer players** never use it.
- **If it is too sluggish.** If renewing move orders leaves movement visibly jerky, or turning
  in place sluggish, measure and report it. Do not add a new simulation order without the
  owner: that is a later step, and it would change the rules.
- **Aircraft and spaceships** fly with the same orders, in their flight layer, steered by the
  mouse. Climbing and diving between layers stay as the simulation has them.

## Phases

- **A. Ground units:** soldiers and vehicles. Released on its own.
- **B. Aircraft, then spaceships:** in the air layer and in space (system view). Released after
  A.

## Where

- `rom-app`: input, the translation of keys and mouse into orders, the camera mode and the HUD
  reticle.
- `rom-render`: the first-person and chase cameras, and the reticle.
- No simulation change (`rom-sim` untouched).
- Docs: `app/docs/direct-control.md` (new): the controls, the rules, the network behaviour.

## Read first

- `AGENTS.md`, `CLAUDE.md`, `app/docs/editions.md`.
- `rom-sim`: the orders a click gives today (move, stop, attack, abilities) and the flight layers, read only.
- `rom-app`: input, camera, selection, the HUD and the order sink.
- `rom-render`: `camera.rs`, `orbit.rs`, `zoom.rs`.

## Done when

- **Phase A:**
  - the gate is green;
  - hashes and the duel table are unchanged;
  - the replay test passes, and the order rate is under the ceiling;
  - screenshots show a soldier and a tank under control, with the reticle, firing, and a hit.
    Take them with the game's `--script` path and open each with Read; nothing from the desktop
    may appear in them.
- **Phase B:** the same for an aircraft and a spaceship.
