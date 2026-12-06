# Task 221: The capital passes on, and a player may move it

Owner, issue #223 (2026-12-06): "When the capital city is conquered, then the next city that is
still owned by the player becomes the capital. The player can also change capital mid-game."
Owner's answers in chat the same day:

- **Elimination:** a new default; the strict modes stay. The default setup becomes the
  **conquest** rule (`Elimination::Conquest`: a player loses only when the last city and unit
  are gone), now with a capital that passes on. "Capital hold" (`Elimination::Capital`, today's
  default) and "Sudden death" stay as setup options for short matches, unchanged: under them
  losing the capital still ends the player.
- **Successor:** the largest own city (most population; ties: the oldest), on any planet.
- **Moving the capital:** an order on an own city, with a price and a time: wealth and knowledge
  scaled by age (the task 209 factors), a few game minutes during which the old capital stays,
  then a long cooldown before the next move.

## Read first

- `AGENTS.md` (hard rules 1–5), `app/docs/database.md`, `app/docs/content.md`,
  `app/docs/hud.md` (capital markers and the selection panel's help line, task 131),
  `app/docs/tasks/26-victory-capture.md`, `131-capital-markers.md`, `184-*.md` (curfew and the
  capital hold), `research/05-computer-opponents.md`, `app/docs/computer-player.md`.
- `crates/rom-sim/src/capture.rs` (capitals, `note_capital`), `victory.rs` (`Elimination`, the
  hold, defeat), their tests; the setup screen's elimination option in `rom-app` and the setup
  in `rom-match`.

## Change

1. **Succession** (`rom-sim`): when a player's capital is captured or destroyed and the player
   still owns a complete city, the largest one becomes the capital at once (deterministic, by
   population then age then id). Under the conquest rule this happens every time; under capital
   hold and sudden death the old rules decide defeat first. A captured capital stays the
   capturer's ordinary city (it does not become the capturer's capital).
2. **The cost of losing a capital:** a temporary penalty on the player, as modifier rows with a
   duration (for example income and research −20 % for a few game minutes; say the numbers), so
   that taking a capital still matters under the conquest rule. Shown in the HUD as the other
   timed effects are.
3. **Move capital** (an order, `rom-sim`): on an own complete city that is not the capital; price
   in wealth and knowledge scaled by the player's age; takes some game minutes (the old capital
   stays until then; cancelled if either city is lost); then a cooldown. Numbers in rows (game
   constants or the city's component), not code. Saved and loaded with the match.
4. **Setup:** the default elimination becomes conquest; the setup screen and its help text say
   what each rule means (the capital passes on under conquest). Scripts and test setups that rely
   on the old default name the rule they need.
5. **HUD** (`rom-app`): the selection panel of an own city offers "Make capital" with its price
   and time; the capital's help line says what losing it does under the rule in force (task 131);
   a message when the capital passes on or moves ("Rome is your new capital").
6. **Computer players** (`rom-ai`): they keep working when their capital passes on (their home
   and defence follow the new capital); they move the capital when theirs is under siege and a
   safer, large city exists, at most once per cooldown (say the rule).
7. `content.md`, `hud.md`, `computer-player.md` updated.

## Done when

- Gate green; database lint empty; `generate.py --check` fresh. Hashes change if the default
  changes the playthrough or duel (old → new); duel table and fight matrix re-run. Say how the
  duel's victories changed with the new default (the duel names its rule; keep the duel's rule
  as it is unless the card's default must apply, and say which).
- **Tests** (scenarios twice, equal hashes): capturing the capital under conquest passes it to
  the largest city and applies the penalty; the player is not defeated while a city remains;
  capital hold and sudden death behave as before; the move order charges, waits, moves, and
  refuses during the cooldown; save and load keep a pending move.
- **Screenshots** (game window only): the "Make capital" button with its price; the message and
  the capital emblem on the new capital after the old one fell.

Issue #223. Starts after task 215 (both change rom-sim, rom-ai, rom-app and the seed); before 216.
