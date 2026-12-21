# Task 253: the journey to the galactic centre, and finding your avatar

Owner, issue #251 (2026-12-21): "When a player ascends, they have to be taken to the planet, the
center of the galaxy, in a visible and coherent way, so that they know where they're going. And
then there is a big issue finding your player on that planet. And so we need some kind of a
marker that allows the player to see where its ascended player is."

Owner, 2026-12-21: go ahead without waiting for approvals. The choices below are the
orchestrator's.

Task 252 (arrival grace, 5 game minutes, and avatars with 3× hit points, in rom-sim) runs beside
this one. When it merges, the orchestrator sends you the name of its "grace ticks left" read;
then show the grace (item 4).

## Read first

- `AGENTS.md`: hard rules, especially graphics threading, and no window tools; captures only
  through the game's own window.
- `app/docs/ascended-play.md` and `app/docs/ascension.md`, "The celestial home": Empyrean, the
  planet circling the black hole at the galactic centre.
- The camera: how it zooms from a surface to the system and the star map (`app/docs/world-model.md`
  and the camera code in rom-app and rom-render), and what happens today when the local player
  ascends (`ascend_view.rs`, `ascension_view.rs`, `sim_thread.rs`).
- The movie director's camera moves (tasks 240–248) are a working example of scripted camera
  flights across zooms; reuse them where they fit.
- The minimap and the HUD (`rom-render/src/hud.rs`, `app/docs/hud.md`).

## Change (rom-app and rom-render; no simulation change)

1. **The journey.** When the local player's avatar appears on Empyrean, the camera flies there
   in one continuous, readable move of about 8 real seconds:
   - it leaves the home planet;
   - it rises to the star map and crosses to the galactic centre;
   - the black hole and Empyrean come into view;
   - it descends to the avatar and ends framed on it, at the usual play distance.
   - A short caption names where the player is going ("Ascending to Empyrean, at the galactic
     centre").
   - Any key or click skips to the end.
   - Presentation only: the match keeps running, and the flight issues no order.
   - A player who descends gets the same journey back to its home planet.
2. **The marker.** The local player's avatar always shows where it is:
   - a beacon above it, a column of light with a ring on the ground in the player's colour, seen
     from every zoom on Empyrean, including from the system view, and not hidden by terrain;
   - when the avatar is off screen, an arrow at the screen edge points to it;
   - a dot on the minimap;
   - a HUD button "Find my avatar", plus a key (pick a free one and document it), which flies the
     camera to the avatar and selects it.
   - Other avatars are shown as today. The beacon is only for your own.
3. **Selection.** After the journey the avatar is selected, so the player can give orders at
   once.
4. **The grace (after 252 merges).** While the avatar is in its grace:
   - a soft shield shimmer shows on it;
   - the HUD shows "Protected: m:ss" counting down;
   - other players' avatars in their grace show the shimmer too, so attackers know.
5. **Docs.** Update `app/docs/ascended-play.md` (a "Presentation" note in section 1) and
   `app/docs/hud.md`.

## Tests and pictures

- Unit tests for what is pure: the flight's path (it starts at the home planet, ends at the
  avatar, is continuous, and the skip goes to the end) and the edge-arrow placement.
- Pictures through the game's own window, saved in `app/docs/img/253-*.png`:
  - the journey: home planet, star map, galactic centre, arrival;
  - the beacon from close and from the system view;
  - the edge arrow;
  - the "Find my avatar" button;
  - the grace shimmer and countdown, after 252.
  Use the existing scripted or bench paths (`--bench`, the script hooks in `script.rs`) to
  reach an ascended state. Do not use desktop capture or window tools.
- The full release gate from `app/`: `cargo fmt --all --check`, `cargo clippy --workspace
  --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`.

## Scope

rom-app and rom-render, with their tests and the docs named. No rom-sim, rom-ai or schema
change.
