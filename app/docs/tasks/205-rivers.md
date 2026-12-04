# Task 205: Shallow rivers on the planets

The owner, 2026-12-04 (verbatim): "i would also adapt the map algorhithm to draw rivers (
shallow )".

Decision (owner, 2026-12-04): **fordable and slower.** Land units wade across rivers at reduced
speed from the first age, and boats can sail along wider rivers. Rivers are natural defensive
lines, never walls.

Crates and data: `rom-mapgen` (the rivers), the seed (a new terrain and its movement rows),
`rom-render` (drawing river tiles as shallow running water), and `rom-ai` only if the computer
players need to know about rivers. No schema change is expected (see below); if one is
needed, stop and report it.

## Data (seed)

- A terrain `ter.river` on the ground layer:
  - not buildable;
  - does not block sight;
  - `defense_pct` above 100 (units standing in a river take more damage, for example 125);
  - a water material.
- `movement_class_terrain` rows:
  - foot about 50 %, wheeled about 40 %, tracked about 50 % (choose and justify the values);
  - ship and the like at a reduced speed on rivers, if the map marks a river wide enough
    (see below). Otherwise ships do not enter river tiles.
  - Every other class keeps its current rows: aircraft fly over, hover crafts cross.
- Gathering: if a fishing or water building exists, decide whether rivers count as water for
  it, and keep it simple.
- **Lint and seed check.** Both lint views stay empty, the seed loads, and `app/docs/database.md`
  notes the new terrain.

## Generation (`rom-mapgen`)

- Rivers start in highlands or mountains and run downhill to the sea or to a lake, along the
  height field the generator already has.
- Most rivers are one tile wide; the larger ones widen to two tiles near the coast. The wide
  stretches are what ships may sail.
- About as many rivers per planet as looks natural for its size (choose by land area, a
  handful on a home planet). None through a player's start area: keep the start radius clear,
  so no player starts walled by water.
- Deterministic from the seed (AGENTS.md hard rule 1): integers only, in id order, from the
  generator's own random source.
- Every map style and planet kind that has land and sea. Moons and asteroids: none.
- Rivers and forests and deposits do not overlap. A river tile replaces whatever the tile was
  before generation chose it; deposits keep a clear tile.

## Drawing (`rom-render`)

- River tiles are drawn as shallow, clear water with a visible current: the existing shallow
  sea look, plus a slow flow along the river's direction if cheap.
- The banks blend into the land. The minimap shows rivers.

## Rules and balance

- **The hashes change,** because the maps change. Update the expected playthrough, ascension
  and duel values deliberately, in the tests and in the report.
- **Balance check.** The duel table should stay close to today's (moderate beats easiest about
  19–0; report the new table). The fight matrix still has 0 unanswered.
- **Computer players** still expand and attack across rivers, and the playthrough still
  reaches the last age and the ascension. If pathing makes them stall at a river, fix it in
  `rom-ai` and say so.
- Determinism: a test generates a planet twice and compares the river tiles, and a scenario
  plays twice to the same hash.

## Done when

- **Gate:** green.
- **Database:** it loads and the lint views are empty.
- **Screenshots** through `--script`, window only:
  - `app/docs/img/205-river.png`: a river from hills to the sea;
  - `app/docs/img/205-crossing.png`: soldiers wading across, visibly slower;
  - `app/docs/img/205-minimap.png`: the minimap with rivers.
