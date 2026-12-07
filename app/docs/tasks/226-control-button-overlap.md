# Task 226: The Control button no longer covers a unit's route lines

Found in task 223's review (2026-12-07): on the selection card of an own movable unit that has
wealth lines (traders, relic carriers), the "CONTROL (H)" button (task 200) is drawn over the
first wealth line ("Route: Roma – Ostia, +20 per trip"), so neither reads. Present since task
200 for every such unit.

`rom-render` only (`src/hud.rs`, `src/pick.rs`).

## Where

- `hud.rs` `CONTROL_BUTTON` (about line 406) and its drawing when `card.controllable` (about
  1750–1767); the `card.wealth` lines right after it start at the same y (`864.0 + i * 19.0`).
- `pick.rs` (about 650–658) uses `CONTROL_BUTTON` for the click region.

## Change

Lay the card out so the button and the wealth lines never overlap, for one to three wealth
lines, inside the card frame: move the lines below the button when the unit is controllable, or
move the button out of the text area; keep the click region on the button. Units without wealth
lines, buildings and other cards are unchanged.

## Done when

Gate green; a layout test if the card's rectangles can be checked without GL; screenshots (game
window only) of a caravan on a route and a selected rifleman (no wealth lines), both readable.

Issue #230. After task 225 (same crate).
