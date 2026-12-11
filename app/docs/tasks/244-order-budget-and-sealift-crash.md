# Task 244: The computer player's order budget, and the sealift crash

Found by task 241 (issue #241) on the movie's settings. Issue #244.

## Two faults

1. **The order budget goes into debt.** In `rom-ai` `Brain::think`, a marching army gets two
   thirds of the orders left, but at least one: `(all * 2 / 3).max(1)`. With no orders left that
   one order is still spent, every thought; the player's order credit falls without end (−117 600,
   98 orders in debt, in 8 000 ticks on the movie's settings) and every other wish waits —
   research included. On the movie's settings with spread cities, player two sits in the Age of
   Abundance from tick 23 252 with full stocks and an idle library and never ascends.
   Proposed fix (branch `task/241-army-credit`, commit ffb4630e): `.max(1).min(all)`. With it
   player two ascends (good, tick 42 241) and wins (tick 114 473); the duel's mean tick moves
   41 379 → 37 419 (still 20–0); the playthrough is unchanged.
2. **A crash it exposes.** With the fix and no city-spacing option, the movie's settings panic at
   about tick 141 000: division by zero at `rom-sim/src/geometry.rs:391` (`Geometry::offset` ←
   `World::offset` ← `rom_ai::sealift::command` ← `Brain::think`). A computer player can reach it
   in any match; a panic in the simulation ends the game.

## Change

- `rom-ai`: the budget fix; a test that a player whose army marches with no orders left keeps a
  non-negative credit and still researches (twice, equal hashes).
- `rom-sim`: `Geometry::offset` must not divide by zero (find the zero: a zero-length direction,
  a degenerate face, equal points) — return the input unchanged or a typed error the caller
  handles; and `rom-ai` `sealift` must not ask for an offset it cannot use. A test reproducing the
  zero case.
- Reproduce the crash first: `rom ai-match --universe --style map.many_worlds --start-placement
  together --start-age age.starfaring --research-speed 500 --seed 5 --players
  balanced:toughest,balanced:moderate --ticks 200000` with the budget fix.

## Done when

Gate green; the movie settings run 200 000 ticks with and without
`--city-spacing 80000 --city-spacing-strict` without a panic, both players ascending (report
ticks, sides, the winner); the duel's new mean tick and table, the fight matrix, the playthrough
and ascension hashes reported (the duel baseline moves deliberately; say why the new figure is
right).
