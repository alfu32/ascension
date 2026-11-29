# Task 186: A curfew editor in the launcher, and game speed in the simple forms

The owner, 2026-11-30 (chat, verbatim): "i want a proper UI for definition of the curfew
structure, a list that allows more intervals for the same weekday. the launcher has to expose
the game speed in the simplified settings view too."

The admin page of `rom serve` (task 187) gets the same editor in HTML. Agree the row model below
so both read alike.

## What exists

- The curfew roster is text (task 184), for example `mon-fri 22:00-07:00; sat,sun 00:00-10:00`.
- `rom_match::curfew` parses and spells it out, and merges overlapping intervals.
- The launcher shows a single text field, "Curfew, UTC", in the Play, Host and Server forms
  (`crates/rom-app/src/launcher/simple.rs`, `form.rs`, `ui/view.rs`).
- Game speed is a field of the simple forms (`speed`, default 100), but it is not shown in the
  simplified view. Find where the fields are drawn and why `speed` is left out.

## What changes

1. **The curfew editor.** It replaces the text field wherever the field is today. It is a list of
   intervals, one row each:
   - **Days:** seven toggles (Mon … Sun) with quick picks: every day, weekdays, weekend.
   - **From and To:** `HH:MM` in UTC, in steps of 15 minutes, typed or chosen. To may be earlier
     than From: the interval runs past midnight, and the row says so ("… until Tue 07:00").
   - **A delete button** for the row.

   Around the rows:
   - **"Add interval"** adds a row. Any number of rows may share a day, for example Monday
     08:00–10:00 and Monday 20:00–23:00.
   - **A week strip** under the list: 7 days × 24 hours, with the curfew hours shaded, drawn
     from the parsed roster so merges and crossings show as they will be played.
   - **Errors:** a row that cannot be valid (no day, From equal to To) is marked with the
     reason. A roster that covers the whole week is refused, as `rom_match::curfew` does.
   - **The stored value** stays the roster text, written from the rows. Presets and saved
     forms keep working, and an old roster loads into rows.
   - **The advanced form** keeps a plain text field, for people who type the roster.
2. **Game speed** shows in the simple view of the Play, Host and Server forms, as a row of
   choices like the pace rows: 25, 50, 100, 150, 200, 300 % of normal (the values the game and
   `rom serve` already accept). Use the existing speed bounds; if the list differs, say so.
3. **The parser.** Check that `rom_match::curfew` accepts several intervals on the same day. If
   it does not, fix it there, with a test.

## Crates

`rom-app` (the launcher), and `rom-match` only for the parser check in step 3.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests.
- **Hashes:** playthrough and ascension unchanged.
- **Tests:**
  - rows to roster and back, round-tripped, including two intervals on one day, one crossing
    midnight and Sunday into Monday;
  - an invalid row is refused with its reason;
  - the speed choice reaches the launch arguments in all three modes.
- **Screenshots** `docs/img/186-*.png`, each opened with Read:
  - the curfew editor with three rows, two of them on the same day, and the week strip;
  - the simple Play form showing game speed.
- Report as AGENTS.md says.
