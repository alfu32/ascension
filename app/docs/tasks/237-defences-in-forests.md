# Task 237: Walls, gates, towers and minefields inside forests

Owner, chat 2026-12-09: "we should enable building defensive structures like walls, gates,
minefields and towers inside forested areas."

## Today

- Task 172 (`app/docs/tasks/172-forest-building-and-stuck-units.md`, `rom-rules/src/cover.rs`)
  lets a building stand on ground cover (forest) when every unit its line trains can move
  through it, or when it trains nothing.
- **Fortification lines** (`et_fortification`: palisade, stone wall, the gates, shield emitter,
  shield gate) are excluded by name of their component ("keep their own rules"), and so are
  cities, colonies and gather sites. A wall or gate dragged into a forest is refused.
- Towers, bunkers, forts, star forts, fortresses and the minefield (`et_minefield`) go through
  the general rule; check whether each already qualifies and say so.

## Change

1. **Defensive structures may stand in ground cover:** fortification lines (walls, gates,
   shield emitters), minefields, and buildings whose line has a weapon and trains only units
   that can move through the cover. Derived from components, never keys (hard rule 2), in
   `rom-rules/src/cover.rs`. Cities, colonies and gather sites keep their own rules.
2. **Wall lines through a forest:** dragging a wall or a line of shield pylons across forest
   lays its segments on the forest tiles like on open ground; gates may be placed in a forest
   wall. Units that can enter the forest pass through a gate there.
3. **Trees under a structure:** as task 172 decided for other buildings: the tiles stay forest
   underneath, their timber does not count while built over, the trees are drawn hidden under
   the footprint (a wall through a forest reads as a cut line). Say what you did.
4. **Minefields in a forest:** they arm and trigger as on open ground; their markers stay
   readable among the trees for their owner.
5. **Computer players** may place their defences in forests where their site picking already
   allows it; nothing must break.

## Crates

`rom-rules` (the rule), `rom-sim` (wall-line and gate placement if it checks terrain itself),
`rom-render` (trees hidden under walls and minefields if not already), `rom-ai` only if needed.
Seed: none expected; if a data row is needed, add it in `db/content/generate.py` (never edit
`seed.sql` by hand) and run `generate.py --check`.

## Done when

Gate green (including `python3 db/content/generate.py --check`); playthrough hash unchanged or
explained; a scenario run twice with equal hashes (a wall line with a gate across a forest, a
tower and a minefield in it, a foot unit through the gate, a mine triggered); tests that cities
and gather sites still refuse forest; screenshots (game window only): a wall with a gate
through a forest, a tower and a minefield among the trees.

Owner, chat 2026-12-09; issue #237. After task 233 (both rom-sim and rom-render); before 234.

## What was done

- `rom-rules/src/cover.rs`: a type with an `et_fortification` or `et_minefield` row (walls,
  gates, shield pylons, the minefield) now stands in every cover terrain; they train nothing, so
  the units that pass are whatever the cover admits. Cities, colonies and gather sites still
  keep their own rules (`judged_for_cover` stays false for them). No key is read.
- Towers, bunkers, forts and fortresses already qualified through task 172's rule (a weapon,
  training nothing or foot/air units only); no change was needed, the test checks the tower.
- `rom-sim`: wall lines, gates and mines go through `footprint_ground`, so no change; a line
  dragged through a forest lays its segments on forest tiles, and a gate sits in it like on open
  ground. Gates lift only the movement block, the forest speed applies as to any foot unit.
- Trees: the tiles stay forest underneath; `built_over` already hides the trees on the tiles of
  every building on the ground in `rom-render` (walls and mines too), so a wall through a forest
  reads as a cut line and a mine leaves a clearing for its marker. Timber: a wall or tower
  covering a tile removes it from a camp's count while built over; a mine does not (as before).
- Computer players: their site picking is unchanged; nothing new.
- Tests: `cover_terrain_follows_what_a_building_trains` (rom-rules), and
  `walls_gates_towers_and_minefields_stand_in_the_forest` (rom-sim, run twice, equal hashes).
- Screenshots: `docs/img/237-wall.png`, `docs/img/237-tower.png`; scripts beside this card.
