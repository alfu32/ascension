# Task 222: The climate model in the standard game

Owner, 2026-12-06 (chat; CLAUDE.md "Climate in the standard game"): one periodic climate function
per planet is part of the standard game. The standard game draws seasonal snow, the vegetation
tone and the cloud layer with its shadows at every zoom; the HD edition adds falling rain and
snow, storms and lightning, mist and fog, volumetric clouds and sound on top of it.
Presentation only: the climate never affects gameplay (no `rom-sim`, `rom-ai`, `rom-mapgen`).

The model was derived and checked on the CPU in the HD repository (task HD-8, branch
`hd/8-baked-climate`, commit `1eea433` of `alfu32/ascension-hd`): `docs/climate-model.md`
(equations, constants and sources, Earth-like table) and `crates/ascension-hd/src/hd/climate/`
(`mod.rs` bake and evaluation, `solve.rs` the complex elliptic solver, `earth.rs` the Earth-like
test planet, `tests.rs`). Same author; port it into this repository (it is not premium content).
Read it from `/home/alfu64/Development/ascension-hd-worktrees/HD-8-climate` (read only).

## Read first

- `AGENTS.md` (crates and their limits, hard rules 7–9, copyright headers), `CLAUDE.md` (the
  climate decision, the sun's light orbiting the planet orb), `research/02-rendering-ui-stack.md`,
  `app/docs/hd-seams.md` (the render extension; editions build on what this task exposes).
- HD-8's `docs/climate-model.md` in full, and its §9 (the GPU plan).
- `crates/rom-render`: `globe.rs` (`PlanetScene`, `Globe`), `worker.rs` (how a planet scene is
  taken up and meshed), the ground, sea and grass shader programs and how snow is drawn today,
  the star-system view's bodies, `extension.rs` (task 220 adds `planet_surface`).

## Change

1. **A new crate `rom-climate`**: the model as pure maths (no graphics, no threads, no clocks),
   from HD-8's module: the bake from a planet's surface (latitude, elevation, land and sea,
   terrain kinds) to the static fields (annual mean and harmonics of temperature, moisture and
   rain, snow settle and melt days, vegetation), and the evaluation at a tick (a pure function of
   planet and tick). Its tests (closed form on a uniform planet, periodicity, Earth-like belts and
   snow lines, rain shadow, mountains whitening first, the same bake for the same surface) come
   with it. Floats are allowed here (presentation only); add it to the crates table in
   `AGENTS.md` ("depends on nothing but `rom-geo`", "must not depend on sim, graphics").
   `docs/climate-model.md` moves to `app/docs/climate-model.md`.
2. **Bake per planet** in `rom-render`, for the loaded planet and every habitable body as its
   surface becomes known, off the critical path (spread over frames on the render thread, as the
   planet mesh is, or before the planet is first drawn; say which), kept with the planet,
   rebuilt identically after a repaint (task 77). Bodies whose surface the render thread has not
   seen are baked as uniform planets (zonal only) for the system view.
3. **Draw** (`rom-render`), as HD-8 §9 plans: static fields in textures; a per-frame fragment
   pass writing the climate state (temperature, cloud, snow lying, vegetation tone) for the
   planet in view only; the ground, sea and grass programs read it, with the fine elevation
   correction per pixel (`T_pixel = T_grid − Γ·(h_pixel − h_grid)`); seasonal snow replaces
   today's fixed snow; the vegetation tone tints grass and forest by the season; the cloud layer
   and its shadows at every zoom, from the ground to the system view (none on airless bodies).
   raylib only, GL 3.3 fragment shaders, on the render thread.
4. **Expose to editions** through the render extension: the baked fields and the per-frame
   climate state (textures and the CPU evaluation at a point), so an edition draws its effects
   from the same climate instead of baking its own. Document in `app/docs/hd-seams.md`.
5. **Snow on buildings and units, and the season shown** (owner, 2026-12-06, from the HD
   edition's winter: "too much white, the player colours are difficult to see"; "some buildings
   north don't turn white while some south do"): snow lies on the ground and terrain features as
   the climate says; on buildings as a few patches on roofs and ledges (broken up by the noise,
   a different pattern per building, at most about a third of the look), on units at most a light
   dusting, and never on the player-colour parts. Snow lying depends
   only on the climate (latitude, height, season), the surface's orientation and the noise,
   never on its light (the HD shader's dependence on the light level made shaded buildings bare):
   the same latitude and height carry the same snow. The hemispheres keep opposite seasons
   (owner); the HUD shows the season of the place looked at (e.g. by the clock: "Winter (north)").
6. **Winter lights** (owner, 2026-12-06, in the standard game too): in winter a random share of
   buildings (deterministic from the match seed and the building's id, about a quarter; more on
   cities than on military buildings) carry strings of small coloured lights along their roof
   edges and eaves, in warm colours (red, green, gold, blue, white), each point flickering or
   chasing gently at its own phase, brightest at dusk and night, faint by day, coming and going
   with the local winter on any planet with one. Never on units, ruins or buildings under
   construction. Without bloom in the standard game, draw them as small bright points with a
   soft halo sprite; one instanced draw for all strings in view, none beyond a distance. Exposed
   to editions (where the strings are, their colours and phases) so the HD edition can draw its
   own glowing version (its card HD-9) in their place.
7. **Setting:** a graphics setting to turn the clouds off (and the seasons, keeping a fixed
   season), as the other graphics settings are kept; and one for the winter lights.

## Done when

- Gate green (`cargo fmt`, clippy `-D warnings`, `cargo test --workspace`). Playthrough hash and
  duel unchanged (presentation only).
- **Bench** before and after (orbit and ground, two window sizes); the GPU time of the per-frame
  pass; bake time and memory per planet.
- **Screenshots** (game window only; never the desktop): the home planet from orbit in winter and
  in summer of its northern half; a mountain range white while the plain beside it is green; the
  cloud layer and its shadows close to the ground and from orbit; the system view with clouds on
  a habitable planet; a winter city with patches of snow and its player colours visible, at
  dusk with its winter lights.

Issue #225. Crates `rom-climate` (new), `rom-render` (+ docs, `AGENTS.md` crates table). After
task 220 (both change `rom-render`); parallel to tasks in other crates.
