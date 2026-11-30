# Task 194: Toggle curfew hours on the week strip, with compaction

The owner, 2026-11-30 (chat, verbatim): "it wouldnt hurt to configure curfew intervals by just
toggling rectangles in the roster as well, do an interval compaction after each toggle."

## What exists

The week strip (7 days × 24 hours) is drawn from the parsed roster in two editors:
- the launcher (task 186: `crates/rom-app/src/launcher/curfew.rs`, `ui.rs`, `ui/view.rs`);
- the server admin page (task 187: `crates/rom-net/src/server/admin/page/admin.js`, also served
  by the fleet's manager).

Today it only shows the roster; the rows above it are the editor.

## What changes

1. **The strip becomes an editor too,** in both places.
   - **Clicking a cell** toggles that hour, in UTC.
   - **Dragging** over cells paints them: the drag sets every cell it crosses to the opposite of
     the state of the cell where it began.
   - The grid is in hours. If the roster has a quarter-hour edge, the cells it cuts are drawn
     half-shaded and toggle as whole hours, and the row editor keeps the 15-minute precision.
2. **Compaction after each toggle.** The rows are rebuilt from the week grid in their simplest
   form:
   - adjacent hours on a day join into one interval;
   - an interval reaching midnight continues into the next day's interval that starts at 00:00,
     so the result is one row "Mon 22:00–07:00", not two. This includes Sunday into Monday;
   - intervals with the same From and To on several days share one row, with those days
     ("mon-fri 22:00-07:00"; "daily" when all seven);
   - the rows are ordered by their first day, then From.
   - **A full week** is not allowed: the toggle that would complete it is refused, with the
     reason from `rom_match::curfew`.
3. **One algorithm.** The compaction is a pure function, from a 7×96 quarter-hour grid to
   rows:
   - in Rust, in the launcher's `curfew.rs`, with tests;
   - mirrored in the admin page's JS, kept to the same rules.

   A shared test table of grids and their expected rows is checked by the Rust tests and by a
   small JS check in the rom-net tests, if a JS runner is available on CI; otherwise document
   the table and mirror it.
4. **Editing the rows** still works as before. The strip follows the rows, and the rows follow
   the strip.

## Crates

`rom-app` (the launcher), `rom-net` (the admin page's JS). After tasks 190 and 192, which change
the same files.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests.
- **Hashes:** playthrough and ascension unchanged.
- **Tests:**
  - compaction: two separate hours on one day; a run across midnight; Sunday into Monday; the
    same hours on Monday to Friday; all seven days; quarter-hour edges kept; a toggle that would
    make a full week refused;
  - a strip toggle followed by a row edit, and back, gives the same roster.
- **Screenshots** `docs/img/194-*.png`, each opened with Read: the launcher strip after a drag,
  with its compacted rows; the admin page likewise.
- Report as AGENTS.md says.
