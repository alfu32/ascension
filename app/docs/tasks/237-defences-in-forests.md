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
