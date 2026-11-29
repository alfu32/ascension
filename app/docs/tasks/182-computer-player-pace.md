# Task 182: Computer players act at a human pace for their difficulty

The owner, 2026-11-29, in chat (verbatim): "AI balance .... it seems to me that even on easiest
level the AI takes the decisions to build, research expand too fast ( maybe even
instantaneously ) .... can we slow it down at its corresponding level, easiest being slightly
below what a beginner user will be capable of while toughest maybe on par with fastest human
reactions of a human player. set the defaults for presets for computer players to easiest."

The last sentence, the launcher presets' default, belongs to task 183, which edits the
launcher presets. This task does not touch `rom-app`.

## What exists

- `ai_difficulty` (`db/schema.sql`, rows in `db/seed.sql`) sets, per difficulty:
  - `think_interval_ticks`;
  - `orders_per_minute`: a credit budget in `crates/rom-ai/src/brain.rs`;
  - `reaction_ticks`;
  - `mistake_pct`.
- Easiest thinks every 100 ticks (5 s), with 20 orders a minute and a 600-tick reaction.
- `docs/computer-player.md` describes the brain.

## First, measure

The owner sees decisions that look instantaneous. Find out why before changing numbers.
- **Measure:** run headless matches per difficulty (the duel harness or `rom-cli`) and log
  every order a computer player submits, with its tick.
- **Report, per difficulty:** orders per game minute; the longest burst inside one second; and
  the delay between being able to afford something (a building, research, an age advance or a
  new city) and ordering it.
- **Check for paths around the budget:**
  - managers whose orders do not draw from the budget;
  - one order that does the work of many (a queue of five units, every idle worker at once);
  - the opening credit, which is a burst of `orders_per_minute × 300`;
  - things done at setup or on the first think;
  - research and age advances ordered the moment the cost is met.

## Target pace (game time, 20 ticks a second)

| Difficulty | Orders a minute | Reaction to a new event | Decision delay after affordable |
| --- | --- | --- | --- |
| easiest | about 10, never more than 1 in 3 s | 8–10 s | 15–30 s, sometimes longer |
| easy | about 20 | 4–6 s | 8–15 s |
| moderate | about 40 | 2–3 s | 4–8 s |
| tough | about 80 | 1–1.5 s | 2–4 s |
| tougher | about 150 | 0.5 s | 1–2 s |
| toughest | about 300 | 0.25 s (5 ticks) | under 1 s |

Easiest should be slightly slower than a beginner; toughest should match the fastest human
reactions, not exceed them.

## What changes

1. **Every order costs budget.** Every order a computer player submits draws from the budget,
   whatever manager it comes from, with no exception for the first think. An order acting on
   many entities costs one order per entity group it would take a person one click to give
   (a box-select order counts as one; individual worker assignments count as one each).
2. **Decision delay.** Add `decision_ticks` to `ai_difficulty`: the time between a
   construction, research, age advance or expansion becoming affordable and the brain
   ordering it, with a seeded random spread of ±50 %.
   - It is a schema change: lint views empty, seed loads, and a note in `docs/database.md`.
   - Re-tune `think_interval_ticks`, `orders_per_minute`, `reaction_ticks` and the opening
     credit (a burst of at most about 5 s of budget) to the table above.
3. **Keep the strength order.** Easiest must still be beaten by moderate in the duel table,
   and the existing balance tests still pass. If a level's grace or wave settings now make
   no sense, adjust them and say so.
4. **Update `docs/computer-player.md`** with the pace table and the measurement.

## Crates and data

`rom-ai`; `db/schema.sql` (one column); `db/seed.sql` (`ai_difficulty` rows);
`docs/computer-player.md`, `docs/database.md`. Not `rom-app`, not `rom-sim`.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests.
- **The database** loads with empty lint views.
- **Determinism:** each scenario run twice gives the same hash. The playthrough and ascension
  hashes may change only if they involve computer players; state which.
- **The measurement table,** before and after, per difficulty, in the report and in
  `docs/computer-player.md`.
- **Tests:**
  - easiest never submits more than its budget allows over a 10-minute match;
  - nothing is ordered within `decision_ticks × 0.5` of becoming affordable;
  - toughest's reaction is at most 5 ticks.
- **The duel table** (moderate vs easiest) still favours moderate.
- Report as AGENTS.md says.
