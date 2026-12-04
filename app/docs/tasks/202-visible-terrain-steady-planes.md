# Task 202: Mountains and resources visible from the start; no circling under direct control

Two bugs reported by the owner, 2026-12-04 (verbatim):
- "mounains and other resources should be visible from the start, this is a bug, fix it"
- "planes should stop rotating while in direct control of the user, this is a bug, please fix
  them"

Crates: `rom-render` and `rom-app`. Presentation only: no simulation change, so the
playthrough, ascension and duel results stay as they are.

## 1. Mountains and resources visible from the start

**Today.**
- Task 137 (owner, 2026-11-23: "theres no point in hiding mountains in the first ages") made
  terrain always known: ground never seen draws at the out-of-sight shade.
- Two things still hide parts of the map:
  - **Terrain hidden until an age.** `rom-app/src/terrain.rs` (`hidden_terrain`) asks
    `World::knows_terrain` (`rom-sim/src/placement.rs`). That hides a terrain kind until the
    player reaches the first age of a resource gathered on it (`terrain_discovery_age`). A
    terrain that only a later resource uses, such as mountains if only a later mine needs them,
    is then hidden in the first ages.
  - **Deposits never seen.** Resource deposits and gather sites on tiles never seen stay hidden
    (task 137 kept this).
- First reproduce what the owner sees: a new match on a Planet map, in the first age, at the
  start. Check which terrain kinds and which deposits are missing, and why. Take a screenshot
  of the start before the fix.

**Change.**
- Every terrain kind (mountains included) and every resource deposit (trees, stone, metal,
  gold and the like) is drawn from the start of the match, on tiles seen and never seen alike,
  at the shade the fog gives the tile (task 137).
- On the minimap too.
- **Resources of later ages** (for example oil before the age that uses it):
  - Show them the same way.
  - The rule that a player cannot gather or build on them before that age stays as it is in the
    simulation.
  - If the code shows they are hidden deliberately and the owner should decide, keep them
    hidden, list them in the report, and show everything else.
- Units and buildings still follow the fog as now.
- **Rules unchanged.** Rules that use `knows_terrain` for placement or for the computer
  players (`rom-sim`, `rom-ai`) stay as they are: this is what the player sees, not what they
  may do. If the fix needs the renderer to stop using `hidden_terrain`, change only the render
  side, and keep the function if rules use it.

## 2. No circling under direct control

**Today.**
- An airborne aircraft that is idle is *drawn* flying a circle round its spot:
  - `rom-render/src/entities.rs`: "Idle, it flies a circle round its spot (a jet or a
    biplane)", radius constant near line 1270;
  - `worker.rs` near line 1179 (tasks 119, 123).
- Under direct control (tasks 200 and 201, `app/docs/direct-control.md`), throttle closed
  (**S**), between move orders, or after landing and taking off, the controlled jet circles,
  and the flight camera behind it turns with it.

**Change.**
- The aircraft under direct control never circles. Throttle closed, it holds its heading where
  it is (drawn level, facing the way it last flew), and the camera stays put.
- It turns only when the player steers.
- Other idle aircraft keep circling as now.
- Check that renewing move orders while the throttle is open never lets the jet reach its goal
  and fall back to the idle circle for a few frames. Fix it in the direct-control layer if it
  does.
- Spaceships under control: check that they do not spin either.

## Done when

- **Gate:** green, with the playthrough `18de088ac92ec4b0`, the ascension `d75f72f81ad7b944`
  and the duel table (moderate–easiest 19–0, 1 draw, mean tick 48775) unchanged.
- **Tests:**
  - in the first age, the render input for a fresh match includes every terrain kind and the
    deposits on tiles never seen;
  - the controlled aircraft's drawn position does not circle while idle, and other idle
    aircraft still do.
- **Screenshots** through the game's `--script` path, window only:
  - `app/docs/img/202-start.png`: the start of a match in the first age, with mountains and
    resources visible beyond the explored area;
  - `app/docs/img/202-jet-hold.png`: a jet under control with the throttle closed, flying
    straight, not banking round a circle.
