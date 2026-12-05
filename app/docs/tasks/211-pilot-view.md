# Task 211: Pilot's view for aircraft and spaceships under direct control

Owner, 2026-12-05 (chat): "cockpit view is a nice idea". Direct control is gameplay and free in
every edition (CLAUDE.md, owner 2026-12-04); this adds the missing pilot's-eye camera. The HD
edition draws its richer cockpit on top of it later; the community edition gets a plain one.

Crates: `rom-render` and `rom-app`. No rules, simulation or orders change: the same keys send
the same orders; only the camera and the picture change.

## Read first

- `AGENTS.md`; `app/docs/tasks/200-direct-control.md`, `201-direct-control-space.md`,
  `202-visible-terrain-steady-planes.md` (what direct control does and how it was checked).
- `app/docs/hd-seams.md` (the `FrameContext.controlled` section: `ControlledUnit.view`).
- `rom-render/src/direct.rs` (`DriveView`, the chase cameras of Flight and Space),
  `rom-app/src/direct.rs` (view choice, hints), the HUD's direct-control panel.
- The unit models (`rom-kit`, `app/db/models/`): where an aircraft's or ship's nose and cockpit
  sit, from the model's bounds; no per-model numbers by name.

## Change

- **A pilot's view** for units in `DriveView::Flight` and `DriveView::Space`: the camera sits at
  the pilot's seat (forward on the model's long axis, a little above its middle, from the
  model's bounds) and looks along the unit's heading, banked with it as the chase camera is.
- **Switching:** `V` toggles between the chase camera and the pilot's view (check that `V` is
  free in direct control; pick another free key if not and say which). Scrolling the wheel in
  past the nearest chase distance also enters the pilot's view; scrolling out leaves it. The
  choice is kept while the same unit stays under control. The hints list the key.
- **The own model** is not drawn in the pilot's view (or only the parts in front of the eye, if
  that is simpler and looks right).
- **A plain cockpit frame** in the community edition: a few dark flat-shaded struts and a canopy
  bow around the picture's edge, drawn after the world and before the HUD, one shape for
  aircraft and one for spaceships. No textures. The reticle stays in the middle and still fires
  at what it is on.
- **For editions:** `ControlledUnit` (and the HUD's `HudDirect`) says the pilot's view is on —
  a new `DriveView::Pilot` variant or a `pilot: bool`, whichever keeps the hooks clearer.
  Document it in `hd-seams.md`. An edition can replace the plain cockpit frame (a hook with a
  default that draws the community frame, or a flag the edition sets; pick the smaller one).
- Near the ground (landing, take-off) and at high speed the pilot's view must not clip into the
  terrain: keep the eye above the surface as the chase camera does.

## Done when

- **Gate:** green; hashes, duel table and fight matrix unchanged.
- **Tests:** the eye sits ahead of the model's middle and looks along the heading for an
  aircraft and a spaceship; the toggle and wheel switching; the own model is hidden; the eye
  never goes below the surface at take-off.
- **Screenshots** (game window only; scripts in `app/docs/tasks/211-*-script.txt`):
  - a jet in the pilot's view in flight, over land with a city ahead;
  - the same jet in the chase view at the same moment, for comparison;
  - a spaceship in the pilot's view in a star system, a planet ahead;
  - a jet taking off in the pilot's view (no clipping).
- **Bench:** frame time in the pilot's view against the chase view, same scene.

Issue #215.
