# Task 224: Roof snow shows whatever the light

Found while testing HD-9 (2026-12-07) on 0.189.0: with `--sun midnight` (fixed sun on the far
side), the roof snow patches and the unit dusting of task 222 do not show, in the standard game
and in HD alike, while the ground keeps its snow. With the orbiting sun at night they show. The
owner's rule (2026-12-06, task 222 item 5): snow lies by latitude, height and season, never by
the light. This is a bug against it.

`rom-render` only (shaders in `app/assets/shaders/`, `scene/models.rs`, `scene/climate.rs`).

## Read first

- `AGENTS.md`; `app/docs/climate-model.md` §9–11; `app/docs/hd-seams.md` (climate section).
- `app/assets/shaders/model.fs` (the block "The climate's snow (task 222)", gated on
  `starLight == 0 && snowShare > 0.0`), `object.fs`, `grass.vs`, `terrain.fs`;
  `rom-render/src/scene/models.rs` where `snowShare` is set (around lines 1009 and 1045), and
  `scene/climate.rs` (state pass, when it redraws).

## Change

1. Find why the model snow disappears with the fixed midnight sun (candidates: `snowShare` or
   the climate state uniforms not set on that path, `starLight` set for the far side, the state
   pass not drawn before the first frame with a fixed sun, the `climateSnow` lookup reading a
   light-dependent value). Fix the cause, not the symptom.
2. Same check for `--sun fixed`, `--sun low` and the orbit at noon, dusk and night: the same roof
   at the same season carries the same patches in all.

## Done when

- Gate green; playthrough hash unchanged (presentation only).
- A test where one is possible (e.g. the uniforms set on every sun mode), else the screenshot
  pair below is the proof.
- **Screenshots** (game window only): the same winter town with `--sun midnight` and with
  `--sun fixed`, roof patches in the same places.

Owner's rule from task 222. Issue #227.
