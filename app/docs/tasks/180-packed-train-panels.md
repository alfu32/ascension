# Task 180 — Train panels packed like the research panels

Owner, GitHub issue #184 ("Fix the train panels", 2026-11-28), verbatim: "Train panels should
follow the same logic of eliminating the empty slots and basically bring the training order
buttons for units on the front panel. As things stand right now, each unit training order
button has its place forever in the training pages and the user has to scroll more and more as
the ages advance. Especially annoying for military buildings where there is a great variety of
units to be trained. We use the same principle in the research order panels."

## Cause

In `Controller::palette` (`crates/rom-app/src/selection.rs`, the `rows` closure):
- **Research (not the grid):** buttons are sorted and packed in chunks of 15 per page ("Research",
  "Research 2", …), with no gaps.
- **Train:** each unit keeps its data slot (`ui_page`, `ui_row`, `ui_col`). Units hidden as
  obsolete or not yet unlocked leave their slots empty, and the units spread over the pages
  named in the data.

## What changes

1. **The order.** Train buttons are packed like research buttons. Take the units the building
   can train now (the same filters as today), in one list ordered by their data position:
   - the page's order as the data lists it;
   - then `ui_row`, then `ui_col`, then the definition id.

   Fill pages of 15 from the first slot: "Train", "Train 2", and so on. The first page shows
   the first 15 trainable units, so a barracks in the Modern age shows its current units at
   once.
2. **Keys and markers.** Hotkeys follow the slot, as on the research pages. Queue counts, costs
   and disabled reasons stay with their button.
3. **The build and grid research pages are unchanged.** If build pages show the same problem,
   say so in the report; do not change them in this task.
4. **Computer players and scripts:** neither depends on slot positions. If a script or test
   names a train slot by position, update it to the packed order.

## Crates

`rom-app` only (`selection.rs`, its tests, and scripts or tests that name train slots).

## Done when

- **Gate green** from `app/`: fmt, clippy `-D warnings`, workspace tests (≥ main plus this
  card's tests).
- **Hashes:** playthrough and ascension unchanged.
- **Tests:**
  - a barracks in a late age shows only current units, packed from slot 0 with no empty slot
    before the last one;
  - more than 15 trainable units spill to "Train 2";
  - the order follows the data order;
  - hotkeys match the slots.
- **Screenshots** `docs/img/180-*.png`, each opened with Read:
  - the Train tab of a barracks in an early age;
  - the same in a late age, packed.
- Report as AGENTS.md says. Every new source file starts with the copyright notice
  (`scripts/release/check_headers.py --fix`). Logs only in the scratchpad's `t180/`; never
  write `gate*.sh`.
