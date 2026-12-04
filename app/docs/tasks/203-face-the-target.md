# Task 203: Units turn to face what they shoot at

The owner, 2026-12-04 (verbatim): "its really odd seeing how some soldiers shoot at the enemy but
are facing in the opposite direction .... units should point (turn) towards their target .."
Their screenshot (0.177.0, industrial age, riflemen and machine gunners beside a city) shows
red riflemen firing with their backs to the blue soldiers they hit.

Crates: `rom-render`, plus `rom-app` only where it hands the target to the renderer.
**Presentation first:** no change to `rom-sim` unless the report below shows it is needed.

## Today

- A unit's facing is simulation state (`entity.facing`). Only movement, avoidance, aircraft,
  leaps and transports set it (`rom-sim/src/movement.rs`, `avoidance.rs`, …). Combat never
  turns a unit, so a unit that stopped walking keeps its last heading while it fires.
- The facing also turns footprints in combat range checks (`combat.rs`, task 147), so changing
  it in the simulation would change the rules and the hashes.
- The render snapshot already carries each unit's `target_entity` and `target_pos`
  (`rom-sim/src/snapshot.rs`). The shots carry muzzle and target positions.

## Change

- **Turn to fire.** A unit that is attacking (it has an entity or point target and is firing or
  about to fire) is drawn facing its target:
  - it turns smoothly at its `turn_rate` (schema, degrees per second; default 360) and does not
    snap;
  - it keeps facing the target while it fires;
  - it is drawn turning back to its simulation facing when it moves off or the fight ends.
- **On the move.** A unit firing while moving faces its direction of travel, as now.
- **Turrets.** For vehicles whose model has a turret part in the kit, turn only the turret if
  that is easy and looks right; otherwise turn the whole vehicle, as for soldiers.
- **Buildings and fixed defences** keep their facing; their weapons are drawn as they are now.
- **Aircraft and ships** keep their current behaviour.
- **Shots leave the muzzle.** The muzzle is drawn on the side the unit now faces: muzzle
  positions in the shot views must agree with the turned model.
- **Rules unchanged.** The playthrough, ascension and duel results stay the same.
  - If the code shows the facing must change in the simulation for the shots to agree (for
    example muzzles computed there), stop and report it with the hash impact before changing
    `rom-sim`.

## Done when

- **Gate:** green, with the hashes and duel table unchanged.
- **Tests:**
  - a unit that fires at a target behind it is drawn facing the target within its turn time;
  - a unit moving and firing keeps its travel heading.
- **Screenshots** through `--script`, window only:
  - `app/docs/img/203-face-target.png`: the owner's situation (industrial riflemen and machine
    gunners beside a city) with every firing soldier facing its target;
  - `app/docs/img/203-before.png`: the same scene on main, for comparison.
