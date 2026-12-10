# Hooks for another edition (tasks 199, 207 and 222)

This page is for someone who builds a program on top of this repository's crates, such as the HD
edition in the private repository (`docs/editions.md`), without reading the renderer. It
describes:

- how such a program starts the game;
- each hook it can fill in: when the hook runs, what it receives and what it must not do.

Every hook has a default that draws and plays exactly what the community edition (the free
download) draws and plays. The free download uses only defaults. Its pictures were compared pixel
by pixel before and after the hooks were added (0 differing pixels), and its sounds decode to the
same samples.

The hooks are presentation only. They see copies of what is drawn and played, never the
simulation. Programs with different hooks play in the same match.

## The program

`rom-app` is a library with a thin program. The community edition's whole `main` is:

```rust
fn main() -> std::process::ExitCode {
    rom_app::run(rom_app::Edition::community())
}
```

Another edition depends on `rom-app` at a release tag of this repository and passes its own
`Edition`:

```rust
use std::sync::Arc;
use rom_app::{Edition, rom_audio::EditionSound};

fn main() -> std::process::ExitCode {
    rom_app::run(Edition {
        name: "Ascension HD".into(),
        app_id: "ascension-hd".into(),
        render: Arc::new(|rl, thread| Box::new(MyLook::load(rl, thread))),
        sound: EditionSound { overrides: my_sounds(), stage: Some(Arc::new(|rate| Box::new(MyReverb::new(rate)))) },
    })
}
```

- **`rom_app::run(edition) -> ExitCode`** is everything the game does from its command line: the
  launcher, a match, `--bench`, `--screenshot`, scripts. Call it first in `main`, before any
  thread starts, because it adjusts the process environment. Return its exit code (0 for
  success, 1 for a failure, 2 for a bad argument).
- **`Edition::name`** replaces "Ascension" in the window titles and the in-match menu. Any name
  other than the community's also comes before the version in the launcher's title and version
  line ("Ascension HD 0.177.0"). The community edition's name is `Edition::COMMUNITY`.
  `--version`, `--help`, the usage line and every error message the program prints begin with
  `Edition::program()`: the edition's name, and "rise-of-man" for the community edition (its
  packages and release checks compare that text). Task 207.
- **`Edition::app_id`** is the X11 window class and the application id of the game's window,
  for desktop entries (`StartupWMClass`) and stores. The launcher, lobby and server windows use
  `<app_id>-launcher`, `<app_id>-lobby` and `<app_id>-server` (`Edition::window_id`). The
  community edition keeps `Edition::COMMUNITY_APP_ID`, "rise-of-man". Task 207.
- **`Edition::render`** makes the render extension (below).
- **`Edition::sound`** holds the recorded sounds and the mixer stage (below).
- `rom_app::rom_render`, `rom_app::rom_audio` and `rom_app::rom_render::raylib` are re-exported.
  Use them rather than separate dependencies, so the versions always match. The cargo feature
  `assist` (the computer-assisted affairs) is on by default; keep it on.
- `rom-render` can also be used on its own: `RenderWorker::start_with(factory)` is
  `RenderWorker::start()` with a render extension.

The rules, the saves, the network protocol and the simulation are shared, and no hook reaches
them.

## Rendering

### The render thread and the factory

The game draws every frame on one render thread that owns every raylib object (`AGENTS.md`, rule
8). `Edition::render` is an `ExtensionFactory`:

```rust
Arc<dyn Fn(&mut RaylibHandle, &RaylibThread) -> Box<dyn RenderExtension> + Send + Sync>
```

- **When:** once, on the render thread, after the GL context is made and before the game loads
  its own shaders and meshes.
- **Receives:** the raylib handle and the thread token.
- **Do here:** load your shaders, textures, meshes and render targets. The extension keeps them
  for as long as the thread runs.
- **Must not:** block on the network or on other threads, or keep the handle beyond the call.

`RenderExtension` is a trait with eight methods, each with a default. The type `Community` uses
every default. The extension is not `Send`: it lives and dies on the render thread, so raylib
objects can be held in it directly.

For every per-frame hook below, these rules apply:

- **Never block.** No locks waited on, no file or network reads, no sleeping. The frame is late
  by as long as the hook runs, and `--bench` shows it.
- **Never allocate without bound per frame.** Keep buffers in the extension and reuse them. A
  vector that grows with the number of shots is fine if it is cleared and refilled, not
  rebuilt.
- **Never touch the simulation.** There is no handle to it. Do not try to reach it through
  globals: what you draw must not change what happens.
- **Keep raylib's state as you found it.** End every mode you begin (texture mode, shader mode,
  blend mode, 3D mode), and restore what you change (depth test, face culling, clip planes).
- **Do not hold on to borrowed values.** `WorldPass`, `Shots`, `&BodyInView` and
  `&FrameContext` borrow from the frame. Clone what you keep (`FrameContext` is `Clone`; its
  `world` is an `Arc`, so a clone is cheap).

### `shader(name, vertex, fragment) -> Option<ShaderSource>`

- **When:** once for each of the game's shader programs, when the game loads it: at the start
  for most programs, and when a universe is set for `body`.
- **Receives:** the program's name and its own GLSL 330 sources, after the game's `#include`
  expansion. The text is the complete program the game would compile.
- **Returns:** `None` keeps the program. `Some(ShaderSource { vertex, fragment })` compiles your
  sources in its place.
- **Must not:** drop the inputs and uniforms the game sets. The game still looks up and sets the
  uniforms by name on your program, as it does on its own. A uniform you remove is ignored, and
  one you add stays at its default unless you set it in another hook. The vertex layout and the
  instance layout are the game's own, described in the head comment of each source.
  The safest change is an edit of the game's text: insert lines before the last `}` of the
  fragment stage, or replace a function.

| Name | Draws | Source |
| --- | --- | --- |
| `box` | the plain boxes of the flat test maps | `rom-render/src/scene.rs` |
| `ground` | the ground of the flat test maps | `rom-render/src/scene.rs` |
| `terrain` | the planet's land, with its procedural materials | `assets/shaders/terrain.*` |
| `entity` | the placeholder blocks of entities without a model | `rom-render/src/scene.rs` |
| `star` | the star field behind a planet | `rom-render/src/sky.rs` |
| `sea` | the planet's sea | `assets/shaders/water.*` |
| `object` | trees, rocks and other terrain features (instanced, cut-out) | `assets/shaders/object.*` |
| `object_solid` | the same at full detail (no cut-out) | `assets/shaders/object.*` |
| `model` | buildings, units, projectiles with a model, drop pods (instanced, posed) | `assets/shaders/model.*` |
| `stains` | stains on the ground (scorch, tracks, construction) | `assets/shaders/stain.*` |
| `grass` | the grass blades | `assets/shaders/grass.*` |
| `sky` | the sky dome | `rom-render/src/sky.rs` |
| `halo` | the atmosphere's rim around the planet | `rom-render/src/scene/sky.rs` |
| `shadow_depth` | the shadow map: plain meshes | `rom-render/src/scene/shadow.rs` |
| `shadow_depth_instanced` | the shadow map: instanced meshes | `rom-render/src/scene/shadow.rs` |
| `body` | planets, moons and stars in the star-system view | `rom-render/src/scene/space.rs` |
| `climate` | the climate state pass (task 222): one fragment a texel of the climate grid, `stage` 0 to 2 (state, tone, snow field) and 4 (the leaves, task 228), and 3 for the snow line's border noise once a planet (task 225) | `assets/shaders/climate.fs` |
| `clouds` | the cloud layer round a planet, at every zoom (task 222) | `assets/shaders/clouds.*` |
| `winter_lights` | the winter lights: instanced soft points (task 222) | `assets/shaders/lights.*` |
| `lens` | the lens of an open stellarator link: samples a copy of the frame drawn so far (task 235) | `rom-render/src/scene/lens.rs` |

The shared GLSL pieces `materials.glsl` (the procedural material programs) and `noise.glsl` are
already expanded into the sources you receive.

### `samplers(name) -> Vec<SamplerTexture>`

Task 207. Textures of the extension for the programs it replaced, for example a cloud texture
read by `terrain` and `sea` for cheap cloud shadows, or a detail texture for `object`.

- **When:** once for each program replaced through `shader` (never for a program the hook
  kept), right after it is compiled.
- **Receives:** the program's name, as in the table above.
- **Returns:** `SamplerTexture { sampler, texture }` pairs. `sampler` is the name of a
  `uniform sampler2D` your source declares; `texture` is the GL id of a texture the extension
  owns (`Texture2D::id`, or `RenderTexture2D::texture.id`). The default returns none.
- **What the game does:** each texture gets a texture unit of its own, from 12 to 15 (raylib's
  material maps use 0 to 11), and the sampler is set to it. One texture named by several
  programs keeps one unit. At most four textures across all programs: a fifth prints one line on
  standard error and is not bound. Each frame, before anything is drawn, the game binds the
  textures to their units again, so they are there whatever raylib bound meanwhile. Without
  textures this makes no GL call, so the community edition draws as before.
- **Must not:** unload a texture it returned while the render thread runs. To change what is
  drawn, draw into a render texture of its own (in `post_process`, say) and name that texture.

A vertex shader is supplied the same way as a fragment shader: `ShaderSource::vertex` replaces
the game's vertex stage (keeping its attributes and the uniforms the game sets), so the waves of
the sea or the sway of trees can change shape as well as colour.

Forests since task 231: an inner forest tile carries one tree (4 tiles, bare trunk to 2.55) whose
crown forms the canopy, a sparse dark understorey below 0.4 tiles; an edge tile three lower trees
(3 tiles) whose leaves reach down to 0.5 tiles on the open side (local +x of the instance, turned
towards the open ground). In the game's `object.vs` bark (program 8) sways with foliage, and the
sway's bend is capped at 1.6 tiles up, so a tree's trunk and crown move as one; a replaced
vertex stage should do the same or its crowns part from their trunks. A tree whose mesh the eye
is inside (below its top, within 2.5 tiles of its axis, within the close range) is drawn with the
fading object shader and `m15` = 1 + 1.6: a fade above 1.5 keeps the whole screen-door pattern
and discards the leaves (program 7) within `m15 - 1` tiles of `viewPosition`, so a replaced
fading fragment stage must keep that rule or the camera sees a wall of leaves.

### `model(look) -> Option<ModelOverride>`

- **When:** once for each composed model when the renderer uploads the models of a planet or a
  map: at the start of a match, when an age changes the looks and when the review screens load.
  It is not called every frame.
- **Receives:** the `ModelLook`. Its `id` is:
  - `<entity key>@<age>` for buildings and units, the age without its `age.` prefix
    (`unit.knight@medieval`; `@any` for a model the same in every age). Match on a prefix such
    as `unit.knight@`;
  - `projectile.arrow`, `projectile.stone`, `projectile.shell`, `projectile.rocket`,
    `projectile.missile`, `projectile.torpedo` and `projectile.drone` for the renderer's
    projectiles;
  - `kit.lift_engine` for the lift engine of rising craft;
  - `kit.drop_pod`, its opening stages `kit.drop_pod_<percent>`, `kit.drop_pod_open` and
    `kit.drop_pod_hot` for the drop pods.

  The look also holds the model's parts (`spec`), its size factor and its colours.
- **Returns:** `None` keeps the model. A `ModelOverride` may set:
  - `baked: Some(BakedModel)`: geometry in place of the game's. It uses the part kit's vertex
    layout: near and far versions, and the rig whose joints the vertices move with. Build it with
    `rom_render::bake_model` from your own `ModelSpec`, or fill a `BakedModel` from a mesh of
    your own in the same layout (see the head comment of `assets/shaders/model.vs`). The shadow
    pass draws the same geometry.
  - `material: Some(WeakMaterial)`: a material the model is drawn with in place of the game's
    model material. Its shader receives the game's instance layout. The game sets the uniforms
    `poseTime`, `reveal`, `poseOrigin` and `posePeriods` on it before each draw, and binds the
    pose texture as it does for its own. The extension owns the material and its shader, and
    must keep both alive for as long as the render thread runs. The `WeakMaterial` is a handle,
    not an owner.
- **Must not:** expect a different size to change anything in play: footprints, ranges and
  picking come from the rules, not from the model. Keep a replacement close to the size of the
  game's model, or it overlaps its neighbours and its health bar.

### `shots(world, shots, geometry)`

- **When:** each frame of a planet, inside the world's 3D pass, after the ground, sea, features,
  models and overlays, just before the game draws its projectiles. It is not called in the
  star-system view or on the flat test maps.
- **Receives:**
  - `world: &mut WorldPass`: raylib's 3D mode on the frame's render target, with the frame's
    camera and the world's depth buffer. What you draw is hidden behind the ground and the
    models.
  - `shots: &Shots`:
    - `shots.flights()` gives one `ShotFlight` per projectile kept, as drawn at
      `shots.now()` (the render tick). Each holds its kind, shooter and target ids, the tick it
      was fired, its start and end, its position and direction now, its speed, its age and
      progress, and whether it has landed, been intercepted, is still aloft or is large.
    - `shots.frame()` is the frame context below.
  - `geometry: &mut ProjectileGeometry`: what the game is about to draw, rebuilt each frame:
    - `glow`: triangles of streaks, beams and glows, drawn additive;
    - `smoke`: triangles of the smoke trails, drawn blended;
    - `lines`: thin lines;
    - `instances`: projectile models, which go through the `model` hook as
      `projectile.<kind>`.
- **Do here:**
  - change the geometry to change what the game draws (recolour, thin, lengthen);
  - clear a list so the game draws none of it;
  - draw into `world` what the game does not draw, such as moving tracers or a glowing core.
- **Must not:** keep references to the flights. Copy what you need. Draw only what is presented:
  a shot that missed still misses, as the simulation decided.

### `atmosphere(stage, world, frame)`

- **When:** each frame of a planet, inside the world's 3D pass, twice:
  - `Atmosphere::BeforeWorld`: after the sky and the star field, before the ground. The depth
    buffer holds only the mask under the HUD's panels.
  - `Atmosphere::AfterWorld`: after everything of the world (ground, grass, features, models,
    sea, halo, overlays and projectiles). It comes before the health bars, names and the HUD,
    which are drawn over the finished picture. The depth buffer holds the world.

  It is not called in the star-system view or on the flat test maps.
- **Receives:** the stage, the 3D pass as for `shots`, and the frame context.
- **Do here:** fog, weather, clouds, rain and snow, and light shafts. `BeforeWorld` suits what
  is drawn behind everything, such as a distant cloud layer. `AfterWorld` suits what covers the
  world, such as fog read from the depth buffer or falling particles.
- **Must not:** clear the depth buffer or the colour of the target, or leave a shader or blend
  mode on.

### `body_in_space(world, body, frame)`

Task 207. Planets seen from space, so an edition can show its cloud layer from orbit and in the
star-system view.

- **When:**
  - in the star-system view, each frame, once for each body drawn as a sphere (planets, moons,
    rocks; not the star), after every body and its halo are drawn;
  - on a planet, each frame, once for the loaded planet itself (`body.globe`), after the
    `AfterWorld` atmosphere: as the camera rises to orbit, this is where the cloud layer is drawn.
- **Receives:** the 3D pass the body was drawn in (for the star-system view, the system's frame
  and camera), a `BodyInView` and the frame context.

  | Field | Meaning |
  | --- | --- |
  | `id` | the body's universe id; 0 for the planet of a match without a universe |
  | `kind` | `BodyViewKind`: habitable planet, resource body (a moon, a rock) or the celestial planet |
  | `air` | whether it has air (below) |
  | `centre` | its centre in the frame drawn: the system frame, or the origin for the globe |
  | `radius` | its radius as drawn, in the units of that frame (tiles for the globe) |
  | `rotation` | its axes in that frame (x, y north, z): in the star-system view the loaded planet turns with the day; other bodies, and the globe in its own frame, keep the identity |
  | `toward_star` | unit vector from its centre toward its star's light |
  | `opacity` | how far the system's detail has faded in, 0 to 1 (1 for the globe): fade your layer with it |
  | `globe` | this is the loaded planet in its own frame (the planet pass) |

- **Must not:** clear the depth buffer, or leave a shader or blend mode on. The star-system view
  is drawn on top of the planet pass while zooming out: draw only around the bodies given.
- **Bodies and systems made during a match (task 233).** An ascended player of the good creates
  planet bodies and star systems: their ids are new, they appear in the frame they are made, and
  a body created as a resource body may later be drawn as a habitable planet (as a moon brought
  to life). Key anything you keep by the body id and expect new ids. The public render types
  changed with it: `SystemView::reach` (a created system's laid-out reach, 0 otherwise),
  `ResidenceView::side` (`ResidenceSide`, the mark of an ascended player's side),
  `PickEvent::SpaceRightClick::map_point`, `UniverseScene::merge` with `UniverseChange`, and
  `RenderBridge::publish_universe_change` and `ZoomCamera::merge` in place of
  `publish_body_views` and `replace_bodies`.

### `planet_surface(body, scene)` (task 220)

- **When:** on the render thread, each time it takes up a planet scene: once when a planet is
  published (before its first frame) and again after each repaint of it (task 77's painted
  planets), with the new scene.
- **Receives:** `body: u32`, the universe body id of the planet (0 on a map without a universe:
  a flat test map or a headless scene), and `scene: &Arc<PlanetScene>`: `n` (tiles along a face
  edge), `kinds`, `heights`, `sea_level`, feature colours, starts and nodes. `Globe::new(&scene)`
  gives `ground_height`, `tile_of`, `kinds()` and `radius()`; `planet_radius(n)` gives the radius.
  All are public.
- **Default:** does nothing.
- **Do here:** keep the `Arc` and start a bake of the planet's fixed climate parts (elevation,
  land and sea, terrain kinds) on a thread of your own.
- **Must not:** block or do heavy work on the render thread, or touch the simulation.

### `climate_baked(body, baked)` (task 222)

- **When:** on the render thread, each time a climate bake finishes: the loaded planet's from its
  surface (and again after each repaint, the new bake identical for the same surface and seed),
  and, for each habitable body the star-system view shows, a uniform planet's (zonal only) until
  that body's surface is seen.
- **Receives:** the body id and `&Arc<rom_climate::Baked>` (`rom_render::rom_climate` is the
  same crate). `baked.static_texels()` gives the three float images the game uploads;
  `baked.climate(dir, height, year)` the temperature, the chances of rain, cloud and storm, the
  snow lying, the green and the aridity anywhere; `baked.sky(dir, height, tick, year_ticks)` (or
  `sky_in` with a held season) the weather at that moment: cloud, rain, snow, storm;
  `baked.winter(dir, year)` how deep a place is in its winter. `docs/climate-model.md` describes
  every field.
- **Default:** does nothing.
- **Do here:** keep the `Arc` for rain and snow particles, sound and lightning at the camera's
  point, all from the same climate the game draws. Never read the GPU state back.

### `cloud_layer(world, body, frame) -> bool` (task 222)

- **When:** inside the world pass. On a planet, after `body_in_space`, for the loaded planet
  (`body.globe`) while its cloud layer shows (from below in the street view, as a veil from high
  above, fully from orbit); in the star-system view, for each body with a globe and air (a
  habitable planet or Empyrean, `BodyViewKind::has_globe`, task 232), after
  `body_in_space`. Not called when the clouds setting is off.
- **Returns:** `true` when the extension drew its own clouds for that body in place of the game's
  shell; the default returns `false`. The game's clouds' shadows on the ground stay (they are in
  the world programs; replace `terrain` and `sea` to change them).
- **Must not:** leave a shader, blend mode or depth state changed.

### `winter_lights(world, lights, frame) -> bool` (task 222)

- **When:** inside a planet's world pass, after the overlays, while any winter lights are near
  the eye.
- **Receives:** `&[WinterLight]`: each point's `position` (planet frame, tiles), `colour`
  (linear), `phase` (0 to 1: its place in the flicker and the chase along its string),
  `strength` (how deep its building is in winter, 0 to 1) and `building` (entity id). The game
  chooses the buildings (below) and drops lights beyond 75 tiles.
- **Returns:** `true` when the extension drew them (with bloom, say) in place of the game's
  points; the default returns `false`.

### `stellarators(world, rings, frame) -> bool` (task 235)

- **When:** inside the world pass (planet or flat map), before the overlays, while a
  stellarator in view dials, receives or holds a link open.
- **Receives:** `&[StellaratorInView]`: each ring's entity `id`, its model frame (`origin` on the
  ground, `across`, `up`, and `through` toward its front, where travellers come out), `dial`
  (0 to 1, 1 once open), `receiving`, `open_secs` and `left_secs` of the link, and the clear
  opening (`opening_radius`, `opening_height`, tiles). The knot of the model is the (3, 10)
  torus knot of `rom-render/src/overlay/stellarators.rs`.
- **Returns:** `true` when the extension drew the lit coil and the lensed opening itself; the
  game then draws neither. The default returns `false`.
- **Must not:** leave a shader, blend mode, bound texture or depth state changed. To bend the
  frame behind the opening as the game does, copy the target first (the game blits it).

### `post_process(rl, thread, image, frame)`

- **When:** each frame, once the world (a planet, the star-system view or a flat test map) is
  drawn into the frame's render target. It comes before the review labels and the HUD are drawn
  over it, so the HUD stays sharp.
- **Receives:**
  - the raylib handle and thread;
  - `image: &mut RenderTexture2D`: the frame's target, at the canvas size;
  - the frame context. `frame.planet` is false when no planet was drawn; the camera fields then
    hold defaults.
- **Do here:** colour grading, bloom, sharpening and vignettes. For a full-screen shader, draw
  `image` through your shader into a render target of your own, then draw that back into `image`
  (`begin_texture_mode(thread, image)`). Keep your target and resize it when the size changes.
- **Must not:** read the picture back to the CPU. The game already reads it once per frame for
  the window, and a second read stalls the GPU. Leave the target at its size.

### `cockpit(rl, thread, image, cockpit, frame)`

- **When:** each frame in the pilot's view of an aircraft or a spaceship under direct control
  (task 211: `frame.controlled` is `Some` with `pilot` true), right after `post_process` and
  before the HUD.
- **Receives:**
  - the raylib handle and thread, and `image`, the frame's target, as in `post_process`;
  - `cockpit: &Cockpit`: its `kind` (`CockpitKind::Aircraft` or `CockpitKind::Spaceship`) and
    its `area`, the picture of the world in target pixels (`[x, y, width, height]`: between the
    HUD's top bar and its bottom panels while the HUD is shown, else the whole target);
  - the frame context, whose `controlled` says which unit, its heading and speed.
- **Default:** draws the community edition's plain frame, `rom_render::draw_cockpit`: a few
  dark, flat-shaded struts and a canopy bow (aircraft) or a braced viewport (spaceships) around
  the edge of `area`, no textures. `rom_render::cockpit_pieces(kind, area)` gives the same
  shapes as polygons.
- **Do here:** draw the edition's own cockpit (canopy, instruments, glass reflections) in place
  of the plain one, or call `draw_cockpit` first and draw over it. An empty body draws no
  cockpit at all.
- **Must not:** cover the middle of `area`: the reticle is drawn there by the HUD, and the unit
  fires at what it is on.

### The frame context

`FrameContext` is a plain value (`Clone`; it was `Copy` before task 207, when it gained the
shared `world`):

| Field | Meaning |
| --- | --- |
| `planet` | a planet's world pass drew this frame |
| `eye`, `target`, `up` | the camera in the planet's frame: tiles, the planet's centre at the origin |
| `fovy` | vertical field of view, degrees |
| `size` | render target size, pixels |
| `planet_radius` | sea-level radius, tiles |
| `toward_sun` | unit vector toward the directional light that represents the sun (it orbits the planet orb; the star does not orbit the planet) |
| `time` | seconds of the render clock that moves wind, waves and the models' motion; wraps at one hour |
| `render_tick` | the simulation time drawn, in ticks (20 a game second), between two snapshots |
| `tick` | the newest simulation tick received |
| `ground` | `Some(GroundInView)` on a planet when the camera looks at its surface |
| `seed` | the match's seed: the same for every player of the match (in network play, the server's) |
| `world` | `Arc<WorldInfo>`: the match's seed and every terrain of the rules (below) |
| `biome` | `Some(BiomeSample)` on a planet when the camera looks at its surface: the ground around that point |
| `air` | the planet drawn has air; false when no planet is drawn |
| `wind` | `Wind` at `render_tick` |
| `season` | `Season` at `render_tick`, for the hemisphere of the point looked at |
| `controlled` | `Some(ControlledUnit)` while a unit is under direct control (task 200) |
| `climate` | `Some(ClimateFrame)` on a planet once its climate is baked (task 222) |

All but `ground` are task 207. Every value is presentation only, and every player of a match
sees the same seed, terrains, wind and season.

`GroundInView` describes the ground at the point looked at:

- `kind` is the tile kind: land, sea, or a feature terrain. A feature carries the terrain's
  definition id in the rules (`rom_rules::DefId`): look the terrain up by id and use its tags
  (desert, snow, forest), never its key (`AGENTS.md`, rule 2).
- `height` is the ground's height (or the sea's surface) above sea level, in tiles.
- `altitude` is the eye's height above that ground, in tiles.

`frame.ground_terrain()` resolves `ground` to its terrain.

**Terrains.** `WorldInfo` holds `seed`, `terrains` (one `TerrainInfo` per terrain of the rules,
ascending by id) and `base` (the terrains behind the plain tile kinds land, shallow and deep sea,
and space). A `TerrainInfo` has the definition `id`, its `key` (`ter.desert`), its movement
`layer` (`ground`, `fluid`, `space`) and its tag keys, ascending (`has_tag`). `world.terrain(id)`
and `world.terrain_of(kind)` look a terrain up; `world.dominant(&biome)` gives the terrain most
cells of a sample are. Branch on tags; read keys only to name what you load (`AGENTS.md`,
rule 2).

**Biome sample.** `BiomeSample` is 5 by 5 cells (`BIOME_SIDE`), 4 tiles apart (`BIOME_SPACING`),
with the point looked at in `cells[2][2]`. Rows run from north to south and columns from west to
east along the surface, across the cube's face edges. Each `BiomeCell` has the tile `kind` and
the ground's `height` above sea level, in tiles. `centre()`, `share(test)` (the share of cells
whose kind passes), `relief()` (highest minus lowest, tiles) and `hollow()` (how far the centre
lies below its neighbours: positive in a valley) help pick fog in valleys, dust over deserts or
snow on high ground.

**Air.** The rules have no column for it, so it follows the body kind: a habitable planet has
air (a body brought to life becomes one), and so has the celestial planet Empyrean since task 232
(it has a surface and a climate); a resource body (moon, asteroid), the star and the black hole
have none. A match without a universe is on a planet with air.

**Wind.** `Wind::at(seed, tick)` is a function of the match's seed and the simulation time only:
spells of `WIND_SPELL_TICKS` (2,400 ticks, two game minutes), each with its own direction and
strength from the seed, turning smoothly from one to the next, with gusts every
`WIND_GUST_TICKS` (160). `bearing_deg` is the direction it blows toward, degrees clockwise from
north; `strength` runs from 0 (calm) to 1 (a gale). `wind.along(up)` gives the direction as a
unit vector along the ground at the point whose outward direction is `up`. It is one wind for
the whole planet; it does not move units or shots.

**Season.** The simulation has no year (the planet's axis has no tilt), so the season is a
deterministic slow cycle of `YEAR_DAYS` (12) days of the light, starting at the northern spring
at tick 0. `year` is the share of the year gone (0 spring, 0.25 summer, 0.5 autumn, 0.75 winter,
in the north); `local` is the same for the hemisphere of the point looked at, half a year later
in the south; `southern` says which. The game's climate (task 222) runs on the same year: snow,
the vegetation's tone and the clouds follow it; nothing in play does.

**Climate.** `ClimateFrame` (task 222) has the planet's `body`, its `baked` climate
(`Arc<rom_climate::Baked>`; `from_surface` says whether it was baked from the planet's surface or
as a uniform planet), the moment shown (`year`, the share of the year, held still when the
seasons setting is off; `tick`, the simulation time drawn, which moves the weather; `year_ticks`),
the GL ids of the fixed fields (`fields`, three RGBA32F images, `static_texels` order) and of this
frame's state (`state`: `climateState` = cloud margin, precipitation margin, sea-level
temperature °C, snow margin at sea level; `climateTone` = green, storm margin, aridity, rain
chance; RGBA16F on the climate's latitude-longitude grid, rows from the north pole, columns from
−180°, wrapped east to west), `cloud_radius` (tiles) and the `settings`. `frame.climate()` and
`frame.sky()` evaluate it at a direction on the CPU. A replaced world program may read the state
as the game's do: declare `uniform sampler2D climateState, climateTone, climateSnowField,
climateSnowNoise;` (bound to texture units 8 to 11 while the planet's world is drawn; the snow
field is the climate pass's third stage on the same grid: the snow margin at the smoothed ground
height blurred over the neighbouring texels, its slopes from the climate and from the ground in
K a tile, and the smoothed ground height in tiles; the noise is the snow line's border noise,
drawn once a planet on a grid twice as fine) and the uniforms `climateOn`,
`climateFade`, `climateRadius`, `climateCloud` and `climateShadow`
(`rom-render/src/scene/climate.rs`, `glsl_climate`, is inserted into the sources you receive
with the lighting). Snow lies at a point where `margin + LAPSE·h > 0`, `h` the smoothed ground
height there in tiles; call `climateSnow(point)` for the game's snow, its border broken into
fixed, flowing lobes and blurred (`docs/climate-model.md` §6.4), the same for every program: give
it the fragment's own point for ground and rock, and the point on the ground under a tree, crop
or building (the instance's origin, `fragBase` in the game's object and model programs) so it
agrees with the ground at its foot. The cloud
margin is cloud where it passes 0 (`smoothstep(−0.25, 0.25, margin)`). Texture units 5 to 7 are
the climate pass's while it draws, before the world.

The leaves (task 228): declare `uniform sampler2D climateLeaf;` (bound to texture unit 4 while
the world is drawn; `ClimateFrame::leaf` is its GL id; the pass's stage 4 on the climate grid):
how much of a broadleaf crown is in leaf (1 full, 0 bare), the leaves' turn (below 0 the fresh
green of spring, 0 summer green, about 0.5 yellow, orange and red, 1 brown), the leaves lying on
the ground (0 to 1) and the vegetation's green (as `climateGreen`). The game's programs read it
through `climateLeafState(point)` and colour with `climateFoliage(albedo, point, key, crown)`
(trees with `crown` 1 and their tree's key, grass and ground plants with 0) or
`climateFoliageTone(albedo, leaf, key, crown)` from a state already read, `climateAutumn(key)`,
`climateLitter(key, turn)` and `climateBroadleaf(point)` (the share of broadleaf trees in a wood
there); an edition's falling leaves can follow the same state. In the `object` program the vertex
alpha of a tree's leaves carries more than the program id: `tag & 31` is the program, `(tag >> 5)
& 3` the tree's key and `tag >> 7` set marks evergreen leaves (conifers), which keep their colour
all year. Units 12 to 15 stay the extension's.

The snow material (task 229, `docs/climate-model.md` §6.6): the game draws snow wherever it lies
with two shared functions, and a replaced program may do the same so its snow matches the
game's. `snowLying(p, cover, depth, grain, lumps, px)` (the material library, inserted with the noise
helpers) returns the snow's tone (multiply `SNOW_WHITE` by it) and its relief height in tiles
(tilt the normal with `patternBump`); `snowGlint(p, eye, sun, n, px)` its sparkle (add
`CLIMATE_SNOW_GLINT` times it to the colour); `climateSnowLight(world, light, sunCos)` (the
climate block) turns the program's `terrainLight` for the snow's normal into the light snow
takes (soft, wrapping past the terminator, blue in shade, warm from a low light, never quite
white): mix it into the program's light by the snow's cover. None of them changes where snow lies
(`climateSnow`). Rain, falling snow and wet or melting snow are the edition's.

**Winter lights.** In its local winter a building may wear strings of small lights (red, green,
gold, blue and white) along its eaves and ridge: chosen from the match's seed and the building's
id (about a third of the buildings in a city, a seventh elsewhere, a few wall and field pieces),
never on units, ruins or buildings under construction; brightest at dusk and at night.

**Settings.** `RenderBridge::publish_climate(ClimateSettings)`: `clouds` (the cloud layer and its
shadows), `seasons` (off holds the year at `fixed_season`), `winter_lights`. The environment
variables `ROM_CLOUDS=0`, `ROM_WINTER_LIGHTS=0` and `ROM_SEASON=<share of the year>` override
them (for pictures and benches).

**The unit under direct control.** `ControlledUnit` has the unit's `entity` id, its entity
`type_id` (definition id in the rules), the camera `view` (`DriveView`: `FirstPerson`, `Chase`,
`Flight`, `Space`: what the unit is), `pilot` (task 211: the camera is the pilot's view of an
aircraft or a spaceship, the eye at the pilot's seat and the unit itself not drawn; the HUD's
`HudDirect` carries the same flag), its `position` and unit `heading` in the planet's frame (tiles) or, for a
ship in space, the system frame, its `speed` (units of that frame a game second, smoothed over
a few ticks), `since_fired` and `since_hit` (ticks since it last fired, or since its hit points
fell; `None` until seen), `camera` (the steering camera draws this frame) and, for an aircraft
(task 230), `flight` (`Some(FlightPhase)`: `Flying`, `Landed`, `TakingOff`, `Landing`; `None` for
any other unit) and `height` (tiles above the ground below it, 0 landed). `HudDirect::flight`
carries the phase; `HudOverlay::flight` the readout the HUD draws (phase, speed, height). Use it for engine
sound, recoil, helmet overlays and screen shake; the cockpit has its own hook (`cockpit` above).

Weather follows the biome and the season, the wind, and the time of day from `toward_sun`
against the point looked at. Pausing the game stops `render_tick` (and with it the wind and the
season) but not `time`.

**Without the launcher.** A program that drives `RenderWorker` itself hands the match to the
render thread with `RenderBridge::publish_world(Arc<WorldInfo>)`; until then `world` is empty
and the seed 0. `rom-app` publishes it when a match is shown.

For pictures that must match exactly, the environment variable `ROM_STILL_CLOCK=<seconds>` holds
`time` (and every animation clock of the renderer) still. Pause the match in the script
(`hud top 3`) as well.

## Sound

### Recorded sounds in place of generated ones

`EditionSound::overrides` is a `SoundOverrides`. Fill it with `insert(name, ogg_bytes)`:

- **Names** are the game's sound names: `unit.knight.fight.1`, `act.explosion_large.2`,
  `ui.error`. `rom_audio::SoundId::all()` lists them, and `SoundId::name()` gives each name.
  `insert` returns `false` and replaces nothing for a name the game does not play. A family with
  several variants (`.1`, `.2`, `.3`) keeps its number of variants: replace each, or several
  with one file.
- **Files** are Ogg Vorbis, mono or stereo, at any rate (the mixer resamples). A looping sound
  (ambience, engines) repeats the frames named by the comment tags `LOOPSTART` and `LOOPLENGTH`.
  Without them, the whole file loops.
- **When:** each sound is decoded the first time the game needs it, on the audio engine's
  thread. A replacement is decoded then, in place of the generated file.
- **On failure:** a file that does not decode prints one line on standard error, and the
  generated sound plays.
- **Must not:** be so long that decoding delays the first play. The engine decodes a sound when
  it is first asked for and plays it once it is decoded, so a long file starts late the first
  time.

### The mixer stage

`EditionSound::stage` is an optional `StageFactory`: `Arc<dyn Fn(u32) -> Box<dyn MixStage> +
Send + Sync>`.

- **The factory** is called once on the audio thread, when the output device is opened, with
  its rate in frames a second. Allocate the stage's buffers here, such as the delay lines of a
  reverb.
- **`MixStage::process(category, foreground, block, rate)`** is called on the audio device's
  callback for every block the mixer renders: eight calls a block, one for each of the four
  categories of the Sound settings, each in two parts. `foreground` is the category's voices
  and alerts. The other part is the rest of the category, which is ducked under them. `block`
  is interleaved stereo `f32`, up to 256 frames. Change it in place. It is summed with the
  music, the master volume is applied, and the limiter runs after the stage.
- **`MixStage::surroundings(&Surroundings)`** is called with the listener's latest surroundings
  after each picture of the world the sound director looks at (up to 20 a second, often
  unchanged). Smooth changes over time instead of jumping. The default ignores it.

  | Field | Meaning |
  | --- | --- |
  | `terrain` | the terrain under the point looked at, as a rules definition id (`None` in space) |
  | `surface` | 1 near the ground, 0 far above it |
  | `in_space` | the camera is in space |
  | `daylight` | 1 by day, 0 by night |
  | `buildings` | buildings standing within `BUILT_UP_REACH` (6) tiles of the point looked at; 0 in space (task 207) |
  | `built_up` | the share of the ground within that reach that buildings cover: 0 open land, 1 a packed city (task 207) |

- **Must not:** block, lock, allocate, print or read files. Any of these in an audio callback
  makes the sound crackle. Keep the work per block small, because the callback has a few
  milliseconds. Do not change the length of `block`. Do not add gain that clips: the limiter
  catches peaks but colours the sound.

Without a stage, the mixer does not call any stage and sends no surroundings. The sound is then
exactly the community edition's.

## Proof that the defaults change nothing

Task 199 compared the community build before and after the hooks:

- pictures of a battle, a city and the star-system view, taken twice with the same seed, script
  and still clock (0 differing pixels);
- every sound decoded to the same samples;
- `--bench` timings within run-to-run noise;
- the playthrough, ascension and duel hashes unchanged.

Task 207 repeated the comparison for its fields and hooks: the battle, the city and the
star-system view, and a city in a universe match, before and after, with `ROM_STILL_CLOCK`: 0
differing pixels; the simulation figures unchanged.

The example `rom-app/examples/hooks_probe.rs` is a test-only edition that uses every hook. It
tints the sea and patterns it with a texture of its own (`samplers`), replaces two models,
colours the shots, draws a fog quad, rings the bodies with air seen from space (`body_in_space`),
frames the picture, marks the cockpit's top edge over the community cockpit (`cockpit`), says
when each planet's climate is baked (`climate_baked`), draws the loaded planet's cloud layer as a
cyan wire shell in place of the game's (`cloud_layer`) and the winter lights as green balls
(`winter_lights`), draws a yellow line through each stellarator at work (`stellarators`), and
runs a pass-through mixer stage. It prints the new frame data once (seed, air, wind, season, ground terrain, biome, the unit under control, the climate's body, year and
settings) and the built-up surroundings. Run it like the game (`cargo run --release -p rom-app --example
hooks_probe -- <arguments>`) to see where each hook acts. It is never packaged.
