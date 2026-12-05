# Task 207: More world data for the render extension, and edition polish

A follow-up to task 199 (`app/docs/hd-seams.md`), like task 206. The HD program's weather and
fog found what the `atmosphere` and `shader` hooks lack. Every default keeps the community
edition pixel-identical (`ROM_STILL_CLOCK` comparison, as in task 199).

Crates: `rom-render` (`FrameContext`, the extension trait), `rom-app` (filling it in, and the
edition polish).

## World data on `FrameContext`

1. **The match seed,** so effects that follow a schedule differ from match to match while
   every player of one match still sees the same thing.
2. **What the ground is.**
   - Resolve `GroundInView::Feature(DefId)` to the terrain's key and tags (desert, snow, ice,
     forest, mountain…), as the rules define them.
   - Add a coarse biome sample around the view: a small grid of tile kinds and heights around the
     point looked at, a few tiles apart, so an effect can tell a valley from a plain and a desert
     from grassland.
3. **Whether the body has air.** A flag from the body's definition: planets yes; moons and
   asteroids as the data says.
4. **Wind and season.**
   - Wind: a direction and strength from the match seed and tick, the same for every player,
     presentation only.
   - Season: the fraction of the planet's year from the tick and the latitude's hemisphere, if
     the world model has a year. Otherwise a deterministic slow cycle; document which.
5. **A texture hook.** The extension may create textures on the render thread and bind them to
   named samplers of the programs it replaced through `shader`, or supply its own vertex shader
   source alongside the fragment shader. The aim is to make cloud shadows cheap: a cloud
   texture instead of per-pixel noise.
6. **Planets seen from space.** The `atmosphere` hook (or a new one) is also called when the
   planets are drawn in the star-system view and from orbit, with the body, its radius and its
   rotation. An edition can then draw the same cloud layer around a planet that its players
   see from the ground (owner, 2026-12-04: clouds visible from space). The default draws
   nothing.
7. **Buildings near the listener.** `Surroundings` (sound) gains how built-up the place under
   the camera is: for example the number of buildings, or their share of the tiles, within a
   few tiles of the listener. The HD sound stage then adds a city echo beside its open-land,
   forest and rock rooms (found by HD-5). The community sound ignores it.
8. **The unit under direct control.** `FrameContext` gains, while the player steers a unit
   (task 200): its entity id and type, the view (first person, chase, flight, space), its
   position, heading and speed, the time since it last fired and since it was last hit, and
   whether the steering camera is active. `None` otherwise. An edition can then draw a weapon or
   cockpit view model, muzzle flash and recoil, and shake the picture on hits (HD-6). The
   community rendering does not use it.

## Edition polish

9. `--version` and error messages use the edition's name, not "rise-of-man".
10. The X11 window class and the application id come from the edition (for desktop entries
   and Steam later). The community edition keeps "rise-of-man".
11. **Bug:** with `--connect`, `--size` is ignored (the window opened at 1881×1011). Honour it as
   in a local match.

## Proof

- **Pictures:** before and after, battle, city and system, with `ROM_STILL_CLOCK`: 0 differing
  pixels.
- **Hashes:** unchanged.
- **Tests:**
  - the seed and the wind are the same for two players of one match;
  - the biome sample around a desert tile says desert;
  - an airless moon says so;
  - a test extension binds a texture to a replaced program;
  - `--size` applies with `--connect`.
- **Docs:** `app/docs/hd-seams.md` documents every new field and hook.

Queued after 206.
