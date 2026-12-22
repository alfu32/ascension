# Task 258: terraforming can generate a planet's geography and resources at random

Owner, 2026-12-22 (in chat; issue #255): "when terraforming a planet i want the option to generate
geography and resource randomly (using the internal algorithm), we can use it as many times as we
want on the same planet or any other."

Owner, 2026-12-21: go ahead without waiting for approvals. Details the owner did not name are the
orchestrator's choices, listed under "Choices".

## What the player gets

- On a planet the player may paint, the ascended palette (Build tab, beside the brushes; see
  `app/docs/hud.md`, "The ascended palette") gains a button **"Generate at random"**. Its tooltip
  says: "Replace this planet's geography and resources with a new random world. Use it as often as
  you like."
- Each click replaces the whole surface: terrain, heights and deposits (the map nodes the brushes
  place: forest, mountain, oil and relic sites). The planet's generator makes it, the one that
  makes the habitable planets before play (`rom-mapgen`, `expand_planet`). Each click gives a
  different world.
- Painting with brushes goes on as before afterwards, on the new surface.
- It works on every planet the player may paint today (`World::paint_check`), as often as wanted.

## Choices (orchestrator, 2026-12-22)

1. **Where.**
   - The same planets as painting: a body the good brought to life, with no city on it.
   - Not home worlds, not inhabited planets, not the planet around the black hole.
   - A planet the good created (task 233) counts once it is brought to life, as for painting.
2. **The look.** The match's map style shapes the generated world, as for the match's habitable
   planets: the share of land, the terrain mix and the deposit density. The face size stays
   `life_n`.
3. **Units and buildings on the planet** keep their ground, as under a brush: the tiles under
   them stay as they are (bringing-life.md, "Tiles under a building or a unit keep their ground").
4. **Counting.** It changes nothing in the good's counts.
   - A body is terraformed when brought to life (task 233).
   - Generating counts as painting: one entry in `strokes`, if the stroke count is kept.
5. **Determinism and network.**
   - The click submits one order: `regenerate`, with the planet's marker as its target. It is a
     new `order_kind` row with no executor, like `paint`; this card allows that seed change.
   - The simulation applies it at the next tick.
   - The world's seed comes from the simulation's own random generator, drawn when the order is
     applied. Every peer and every replay makes the same world.
6. **No confirmation dialog.** The owner wants it used freely. The event line says: "Tarf II moon
   regenerated (world 7)", where 7 counts the generations of that planet.

## How (the architecture problem)

`rom-mapgen` depends on `rom-sim`, so the simulation cannot call the generator directly. Do not
add a cyclic dependency, and do not copy the generator into rom-sim.

- Give rom-sim a **surface generator hook**: a small trait or `fn` type in rom-sim, for example
  `SurfaceGenerator`, taking the rules, the face size, the map style and a seed, and returning
  terrain, heights and deposits per tile.
- `World` holds it as an `Option`, installed when a match is set up.
- rom-mapgen implements it on top of `expand_planet`, or of the smallest part of it that yields
  one planet's tiles, heights and deposits.
- rom-match installs it for every match: app, server, CLI and tests. Any other place that builds
  a world for play installs it too; check `rom-cli` and the save loader.
- Without a hook, the order fails with a clear reason. A world that is never given one behaves as
  today and keeps its hash.
- The hook must be deterministic: integers only, as rom-mapgen already is. The same seed and
  inputs give the same surface on every machine.
- Applying the result works like a stroke covering every tile:
  - the tiles keep their ground under units and buildings;
  - nodes are set on free land with the existing spacing;
  - then `Pathing::refresh_terrain`, the land count, and the repaint handed to the render thread
    (`RenderBridge::publish_repaint`, which re-bakes every chunk).
- Rule 9 of `AGENTS.md`: edits made by orders during a match are allowed, saved and
  deterministic. This one re-bakes the whole planet, which is what it touches.

## Read first

- `AGENTS.md`.
- `app/docs/bringing-life.md` (dormant surfaces, bringing life, painting, views, state and save).
- `app/docs/ascended-play.md`, section 2 (the good path).
- rom-sim:
  - the life and painting code: `World::apply_paint`, `paint_check`, `LifeState`, the `paint`
    order;
  - `life_tests.rs`.
- rom-mapgen: `sphere.rs` (`expand_planet`, `SphereRequest`, `SpherePlanet`) and `lib.rs`.
- rom-match: where a world is set up for a match.
- rom-app: the ascended palette and how a stroke's repaint reaches the render thread.
- rom-save: format and PART B tables `body_life` and `body_dormant`. Bump the format if the saved
  state changes, for example the generation count.

## Tests

- rom-sim with a test generator: the order replaces the planet's tiles, keeps those under units and
  buildings, refreshes pathing, and fails without a hook or on a planet that may not be painted.
- With the real generator (in rom-match or rom-mapgen tests):
  - two generations on one planet give different worlds;
  - the same seed gives the same world;
  - a scenario of bringing to life, generating twice, then painting, run twice, gives equal hashes;
  - a save in the middle restores and goes on alike.
- Baselines unchanged: playthrough, duel and fight matrix (nobody generates in them).

## Pictures

Take them through the game's own window (`--screenshot`) and save them in
`app/docs/img/258-*.png`. Check each by eye.

- the palette with the button;
- one planet after three successive generations (three pictures);
- one generated world after a few brush strokes.

The task 77 scripts (`app/docs/tasks/77-*-script.txt`) reach a planet brought to life. Add a script
command for the button if none exists.

## Docs

- `app/docs/bringing-life.md`: a section "Generating at random (task 258)".
- `app/docs/hud.md`: the palette button.
- `app/docs/database.md`: the `regenerate` order kind.

## Gate

- Run the full release gate from `app/` with `CARGO_INCREMENTAL=0` and `CARGO_BUILD_JOBS=4`.
- No other gate may run on the shared build folder at the same time.
- Run the database check from `AGENTS.md`. The seed is generated: edit `generate.py`, never
  `seed.sql`.

## Scope

- rom-sim (the hook and the order), rom-mapgen (its implementation), rom-match (installing it),
  rom-app (the button and the repaint), and rom-save if the format moves.
- `generate.py`/`seed.sql` for the order kind.
- Commit on the task branch; do not push or merge.

Starts after task 257 merges: both touch rom-sim, rom-app and the seed.
