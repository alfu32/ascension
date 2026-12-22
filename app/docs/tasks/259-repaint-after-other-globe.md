# Task 259: a repaint after another globe was loaded keeps the planet's globe on screen

Found by task 258 (2026-12-22); written down in `app/docs/bringing-life.md`, "Known renderer
fault". Issue #256.

## The fault

1. The camera loads another planet's globe, for example the journey to the avatar reaching
   Empyrean (`planet-mesh n=128` in the log).
2. The player then repaints the planet shown, with a brush stroke or "Generate at random".
3. The view shows that planet's far-away sphere, the system-view body, instead of its globe.

The zoom camera still reports the Globe level at that planet, at the same orbit distance. Task 258
reproduced it about 25 times: every failing run had loaded the other globe, and no passing run
had. Plain painting shows it too, without any generation.

## Expected

After any repaint the planet's globe stays on screen with the new surface, whatever globes were
loaded before.

## Read first

- `AGENTS.md`: hard rules, in particular rule 8 (all raylib objects live on the render thread).
- `app/docs/bringing-life.md`, "Views": `RenderBridge::publish_repaint`, the re-bake of chunks,
  and `RenderBridge::publish_body_views`.
- rom-render:
  - `worker.rs`: the render thread, the planet mesh cache and the `planet-mesh` log line;
  - the zoom and globe code under `src/zoom/` and `src/scene/`.
- rom-app: where `publish_repaint` and `publish_body_views` are called (`sim_thread.rs` and the
  bridge).
- The scripts `app/docs/tasks/258-*-script.txt` and `253-*` (the journey) reproduce it. Remove
  the "visit" workaround from the 258 scripts once it is fixed, if it was only there for this.

## Change

- Find why a repaint, after a second globe was loaded, makes the render thread draw the body
  sphere for the shown planet. Likely suspects: which planet the re-bake is keyed to, the "current
  globe" state, or a cache keyed by face size `n`. Fix it in rom-render, or in the bridge call in
  rom-app if that is where the wrong planet is named.
- Keep one globe in memory if that is today's design. The point is only that the right one is
  shown after a repaint.

## Tests

- A unit test in rom-render (or rom-app) over the logic that chooses what to draw after a
  repaint: load globe A, load globe B, repaint A, view A, expect A's globe.
- Pictures through the game's own window (`--screenshot`), saved as
  `app/docs/img/259-before.png` (fault reproduced on the old code, if practical) and
  `app/docs/img/259-after.png`: the journey reaches Empyrean, the camera returns to the planet
  brought to life, one stroke is painted, and the globe stays. Check each by eye.

## Gate

- Run the full release gate from `app/` with `CARGO_INCREMENTAL=0` and `CARGO_BUILD_JOBS=4`.
- No other gate may run on the shared build folder at the same time.

## Scope

- rom-render with its tests, and rom-app only if the bridge call is the cause.
- Update the fault note in `bringing-life.md`: say it is fixed in task 259.
- Commit on the task branch; do not push or merge.
