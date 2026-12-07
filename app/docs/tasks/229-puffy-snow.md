# Task 229: Snow that looks like snow

Owner, issue #229 (2026-12-07): "In winter the roofs and horizontal surfaces should not only
render a colour white. Let's make it a shader material that's puffy, that looks like snow. Looks
like it has volume."

`rom-render` (shaders, the climate GLSL block); presentation only.

## Read first

`AGENTS.md`; `app/docs/climate-model.md` (snow, task 225's border); `model.fs`, `object.fs`,
`terrain.fs` (where `SNOW_WHITE` is mixed in); `app/docs/img/222-town-snow.png`,
`224-town-*.png`.

## Change

A snow material used wherever snow lies (roofs, ledges, ground, trees), instead of a flat white:
- **Volume:** a soft, rounded relief (a bump from noise on the snow's own scale, rounded edges
  where a patch ends, slightly raised rims on roofs), lit by the sun so it shades like a soft
  surface; thicker on flat tops, thinner on slopes.
- **Look of snow:** a blue-white with cool blue in shade, a faint sparkle (tiny glints that move
  with the view, rare and subtle), a little subsurface softness (light wraps past the terminator);
  never pure #fff.
- Patches keep the rules of tasks 222 and 225 (never on player colours, at most about a third of
  a roof, never by the light).
- Cheap: no extra geometry; a few instructions per snow pixel only.

## Done when

Gate green; playthrough hash unchanged; before/after screenshots (game window only) of a winter
town close up by day and at dusk, and snowy ground at street level; bench before/after.

Issue #229 (part). After task 228 (same crate).
