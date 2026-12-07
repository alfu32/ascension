# Task 225: A soft, flowing snow line

Owner, 2026-12-07 (chat), on 0.189.0's snow: the border between snow and bare land is sharp and
stair-stepped. "Why not make the border between snow and no snow look like a lava lamp fluid
border, implemented through Perlin noise, so a blurry Perlin border."

`rom-render` only (the climate GLSL block in `src/scene/climate.rs`, `assets/shaders/`), plus
`app/docs/climate-model.md`. Presentation only: the climate never affects the game.

## Read first

- `AGENTS.md`; `app/docs/climate-model.md` §9–11; `app/docs/hd-seams.md` (climate section; the
  HD edition replaces programs and reads the same functions, so keep names and meaning).
- `rom-render/src/scene/climate.rs`: `climateSnow(world)` (margin from the state texture,
  `CLIMATE_LAPSE * h` per pixel, `smoothstep(±CLIMATE_SNOW_SOFT)`), `climateUv`, the field and
  state textures (bilinear); the users in `terrain.fs`, `object.fs`, `grass.vs`, `model.fs`.
- The pictures `app/docs/img/222-*.png` (globe and town), where the edge shows.

## Why it is stepped (check, then fix the causes)

- The height term uses the pixel's own height, and the terrain is built of tiles at stepped
  heights: right at the snow line, one tile is white and its slightly lower neighbour bare, so
  the line follows the tile grid.
- `CLIMATE_SNOW_SOFT` is narrow, so the line is hard even where the margin is smooth.
- The state texture (bake grid) may show its texels at close zoom.

## Change

1. **Smooth height for the snow line:** take the height term from a smoothed elevation (the
   bake's elevation field, bilinear, or a few taps) instead of the stepped tile height, so the
   line no longer follows tile edges. Peaks still whiten before valleys.
2. **Lava-lamp border:** perturb the snow margin with domain-warped gradient (Perlin-style)
   noise on the planet's surface (3D position on the sphere, so no seams at the poles or the
   date line): fBm of 3–4 octaves, its input warped by a second fBm, giving rounded, flowing
   lobes and islands of snow, not a straight or stepped line. Then a wider, blurred transition
   (a soft smoothstep), so snow thins out into patches over a band rather than stopping at a
   line.
   - Fixed in place: the shape does not crawl; the border moves only as the season and the
     margin move it (as the season turns, the lobes advance and retreat smoothly).
   - One function used by ground, grass, trees and buildings alike, so a tree and the ground
     under it agree. Two scales: large lobes (tens of tiles) seen from orbit, finer
     scalloping at street level; neither should look like a texture repeat.
   - Cheap: compute it once per fragment where `climateSnow` is called today; measure.
3. Keep `climateSnow(world)` as the one entry point (HD reads it); add the noise inside it.
   Constants (scales, warp strength, blur width) in `rom-climate` or the GLSL block, named.
4. `climate-model.md`: describe the border.

## Done when

- Gate green; playthrough hash unchanged.
- **Screenshots** (game window only), before and after at the same place and season: the globe
  with a snow line across land (from orbit), a mountain snow line at medium zoom
  (`--look-at ter.mountain+ter.plain`), and the street view at the edge. The after pictures show
  rounded, flowing lobes with a blurred margin and no tile steps.
- **Bench:** frame time before and after at 1920×1080, home view and street view.

Owner in chat, issue #228. After task 224 (same crate).
