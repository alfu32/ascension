# Task 179 — A building turned 45° reserves the ground it covers

Found by task 177 (2026-11-28): a building turned 45° reaches past the square it reserves.
- **The rule today:** `rom_sim::turned_footprint(w, h, facing)` gives a diagonal building a
  square of side max(w, h). A w × h rectangle turned 45° needs a square of side (w + h) / √2.
- **What 177 measured from centre to corner, against the square's half-side:**

  | Building | Footprint | Reach | Half-side |
  | --- | --- | --- | --- |
  | Barracks | 4 × 4 | 2.55 | 2.0 |
  | Temple | 4 × 4 | 2.62 | 2.0 |
  | City | 7 × 7 | 4.53 | 3.5 |
  | Spaceport | 8 × 8 | 5.16 | 4.0 |

- **The effect:** another building, a wall or a unit can stand on ground a turned building
  visibly covers, and paths cross its corners.

GitHub issue #183.

## What changes

1. **The footprint.**
   - **Ordinary buildings:** a diagonal building reserves a square of side ceil((w + h) / √2),
     in integers: 4 × 4 → 6, 3 × 3 → 5, 2 × 2 → 3, 7 × 7 → 10, 8 × 8 → 12. Compute it with an
     integer form (for example the smallest n with 2n² ≥ (w + h)²), never floats.
   - **Line pieces** (`et_fortification`, `et_field_emitter`) keep today's rule: they join corner
     to corner along the line, which task 147 relies on.
2. **Who uses it:** placement, blocking and pathing (the occupancy), the turned-placement ghost
   and landing ghost (task 170) and the forest rule (task 172) all use the new size.
3. **Existing saves:** they need no migration. Saves load with the same rule, since the
   footprint is derived from type and facing, not stored. Say so if that is not true.
4. **Computer players** place with facing 0, so the duel and the playthrough should not change.
   Check it, and explain any change.

## Crates

`rom-sim` (`construction.rs`, occupancy), `rom-app` and `rom-render` only where they compute the
ghost's size themselves.

## Done when

- **Gate green:**
  - fmt, clippy `-D warnings`, workspace tests (≥ main plus this card's tests);
  - fight matrix and duel;
  - playthrough and ascension hashes unchanged, or explained.
- **Tests** (scenarios run twice with equal hashes):
  - a building placed next to a turned barracks cannot overlap its drawn corners;
  - a unit cannot walk through a corner;
  - a turned wall line still joins;
  - the ghost matches the reserved square.
- **Screenshot** `docs/img/179-*.png`: two turned buildings placed as close as allowed, corners
  not overlapping. Open it with Read.
- Report as AGENTS.md says. Logs only in the scratchpad's `t179/`; never write `gate*.sh`.
