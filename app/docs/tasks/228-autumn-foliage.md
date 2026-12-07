# Task 228: Autumn: leaves turn, fall and lie on the ground

Owner, issue #229 (2026-12-07): "The transition between summer and winter should be made
gradually by rendering the ground and the foliage accordingly in green, yellow, red, brown
foliage except for the coniferous type. With foliage on the ground."

`rom-render` (shaders, the climate GLSL block) and `rom-climate` if a field is missing;
presentation only.

## Read first

`AGENTS.md`; `app/docs/climate-model.md` (vegetation tone, `climateGreen`, winter depth, the
season's phase per place); `rom-render/src/scene/climate.rs`; the tree and grass shaders
(`object.fs`, `grass.vs`, `terrain.fs`) and how trees tell conifers from broadleaf (task 222
already keeps pines green and turns broadleaf brown); `app/docs/img/222-street-clouds.png`.

## Change

1. **Broadleaf colour follows the local season smoothly:** summer green → late-summer
   yellow-green → autumn yellow, orange and red (a different mix per tree from its position,
   so a wood is mottled, not uniform) → brown → bare or sparse in winter → fresh green in
   spring. Conifers stay green (snow on them as now). Grass and ground plants yellow and brown
   in autumn, green again in spring; dry seasons brown them as `climateGreen` does today.
2. **Leaves on the ground:** in autumn and early winter, ground under and around broadleaf
   trees carries fallen leaves (warm patches in the same colours, by noise, densest under the
   crowns, fading over winter, under the snow when it lies), gone by late spring.
3. Driven by the same climate state (local season and temperature), so the two hemispheres are
   opposite and the change is gradual across the year; no new per-frame cost beyond a few
   texture reads; one function shared by trees, grass and ground.
4. `climate-model.md`: describe it; editions read the same functions.

## Done when

Gate green; playthrough hash unchanged; screenshots (game window only) of the same wood and
meadow in summer, early autumn, late autumn (leaves on the ground) and winter (`--seasons`);
bench before/after.

Issue #229 (part). After task 226 (same crate).
