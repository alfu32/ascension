# Task 230: Take off, land and see your speed when piloting an aircraft

Owner, issue #229 (2026-12-07): "When piloting a flying unit, I want to have the control for
take-off and landing. And maybe altitude control, but I'm not sure about that. And also an
indicator of the speed." Owner's answer in chat: no altitude control for now.

`rom-app` (direct control, task 200) and `rom-render` (the direct-control HUD, `direct.rs`/
`hud.rs`); `rom-sim` only if an order is missing (the `land` and `lift` orders exist in
`rom-sim/src/aircraft.rs`).

## Read first

`AGENTS.md`; `app/docs/tasks/200-direct-control.md`, `211-pilot-view.md` and their scripts;
`rom-sim/src/aircraft.rs` (landing spots, `land`, `lift`, take-off steps); the direct-control
code in `rom-app` and `rom-render/src/direct.rs`; `hd-seams.md` (`ControlledUnit`, `HudDirect`).

## Change

1. **Keys:** while piloting an aircraft (and a landed orbital craft or spaceship that can land
   and lift), one key lands (on the nearest valid spot ahead, beside an own airfield when near
   one) and one key takes off; both go through the existing orders. Pick keys that clash with
   nothing in direct control; show them in the direct-control help.
2. **Indicator:** a small readout while piloting a flying unit: speed (in the game's units, e.g.
   tiles per second, or km/h if a scale is documented; say which), height above ground, and the
   state (landed, taking off, flying, landing).
3. Editions get the state through `HudDirect`/`ControlledUnit` (hd-seams.md).

## Done when

Gate green; tests for the key-to-order mapping; screenshots (game window only): a jet taking off
under piloting with the readout, and landing beside an airfield.

Issue #229 (part; this card closes it if it is the last). After task 226 (rom-render).
