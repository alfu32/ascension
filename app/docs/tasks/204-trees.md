# Task 204: Detailed trees up close, and conifers

The owner, 2026-12-04 (verbatim): "one other way to make the environment much nicer is to make
the trees more detailed in close range. i would also add a type of tree that looks coniferous (
now we have oly a decideous shaped model ). coniferae could be more predominant at higher
latitudes or higher altitudes."

Decision (owner, 2026-12-04): **community edition**, in the free download. HD may refine it
later (HD-4).

Crates: `rom-render`, plus `rom-kit` if the tree models are kit parts.
**Presentation only:** forests stay the same terrain and the same deposits, with the same
rules and hashes.

## Today

Read `rom-render/src/features.rs` (forests and other terrain features), `grass.rs` (the
shader-defined grass) and the terrain and materials code, then describe the current tree: one
deciduous shape, how it is instanced, and its level of detail.

## Change

- **Conifers.** A second tree shape: a narrow cone of layered tiers (fir or spruce), a dark
  blue-green, and a thin trunk. Optionally a pine variant, with a taller bare trunk and a
  flatter crown.
- **Where they grow.** The share of conifers in a forest tile rises with:
  - latitude: near none at the equator, most beyond about 50°, all near the poles;
  - height above sea level: mountain slopes and high plateaus.
  The choice per tree comes from the tile and the planet seed, so every player sees the same
  forest and it is stable from frame to frame. Mixed forests in between blend both shapes. Use
  the planet's own geometry (cube-sphere tiles, latitude from the tile's direction), not screen
  space.
- **Detail up close.** Within a short camera distance, trees switch to a more detailed model:
  - more crown segments, or clusters of leaf masses for deciduous trees;
  - layered branches for conifers;
  - a slightly tapered trunk with a few branches;
  - a gentle wind sway, if it is cheap;
  - colour variation per tree (hue, size, lean).
  Far away they keep today's cheap shape. The switch must not pop: blend over a short range,
  or switch at a distance where the difference is under a pixel or two.
- **Seasons and moons.** If the game has snow or ice cover, or tree colours by biome, the new
  trees follow them. Trees on moons and asteroids (task 77) follow the same rules.
- **Budget.** The public `--bench` default and big-battle runs stay within +5 % of main on this
  machine. Report both before and after.

## Done when

- **Gate:** green, with the hashes and duel table unchanged.
- **Tests:**
  - the conifer share rises with latitude and height;
  - the choice is stable for the same seed and tile.
- **Screenshots** through `--script`, window only:
  - `app/docs/img/204-close.png`: detailed trees at close range;
  - `app/docs/img/204-north.png`: a high-latitude forest of conifers;
  - `app/docs/img/204-slope.png`: a mountain slope with conifers above the deciduous trees;
  - `app/docs/img/204-far.png`: the usual playing distance, with no popping.
