# Task 201: Direct control of spaceships, and tidier direct-control HUD

Follows task 200 (0.175.0), which delivered direct control for ground units and aircraft. The
owner, 2026-12-04, asked for "planes and spaceships included". Free in every edition, as task
200, and the same thin layer on the existing orders: no simulation change.

## What is missing

- **Spaceships.** Ships in a system's plane already take move orders, so the simulation needs
  nothing new. What is missing is on the render side:
  - a pose path for the zoomable space camera (`rom-render/src/zoom.rs`, `worker.rs`), which
    has its own scales and fades for the system and star-map levels;
  - steering samples framed in the system's plane instead of on a planet's face;
  - a chase camera behind the ship.
  Read the notes task 200 left in `app/docs/direct-control.md`.
- **HUD leftovers.** The empty palette and queue frames of the HUD chrome stay visible to the
  right of the direct-control panel. While a unit is in control, hide them or let the panel use
  their space.

## Done when

- **The gate is green,** and the playthrough, ascension and duel results are unchanged.
- **Tests:** a scripted control session of a ship gives the same orders on two runs and
  replays from the journal to the same hash, and the order ceiling holds.
- **Screenshots** taken with the game's `--script` path:
  - a spaceship under control in its system, reticle on an enemy ship, firing;
  - the tidied HUD panel.
