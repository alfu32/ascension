# Task 243: Construction sites look like building work, by age

Owner, chat 2026-12-11 (verbatim): "instead of the red volume buildings in construction have to
have scaffolding around them starting with the classical age, starting with the industrial age
there should be a crane too while starting with automation age buildings will be built by a 3d
printing rig." Issue #243.

## Today

A site is drawn as its model cut off above its progress on a grey foundation plate
(`rom-render/src/scene/models.rs`, `entities.rs` `push_model_base`), and a building without a
model as owner-coloured boxes (`entities.rs`, the box path around line 1447) — the "red volume"
the owner sees is the player's colour on a site. Find exactly which path draws what the owner
calls the red volume (take a picture of a site in the Ancient, Classical, Industrial and
Automation ages first) and replace it.

## Change

1. **The look by age, as data.** A new column on `age`: `construction TEXT NOT NULL DEFAULT
   'frame' CHECK (construction IN ('frame','scaffold','crane','printer'))` (schema change, owner
   request; `app/docs/database.md` notes it; set in `generate.py`, never hand-edit `seed.sql`):
   - Ancient (age 0): `frame` — the building rises on its foundation inside a few bare timber
     poles (owner, issue #243, 2026-12-11: "ok but also something should move / be added to
     suggest construction progress"): a pair of timber shear legs (an A-frame) at the site's edge
     lifting a block or a beam on a rope, up and down, and a small pile of stone and timber
     beside the site that shrinks as the progress grows;
   - Classical (1) up to the age before Industrial: `scaffold`;
   - Industrial up to the age before Automation: `crane` — scaffolding and a tower crane;
   - Automation and later: `printer` — a 3D printing rig: a gantry spanning the footprint on four
     posts, its print head moving over the top of what is built so far, the walls rising in
     layers.
   The owner's age at the site (the builder's owner's current age) picks the look; the render
   snapshot carries it per site (`EntityView`), `rom-render` never reads the rules.
2. **Drawing (`rom-render`, the kit if parts are added there).**
   - **Scaffolding:** poles, ledgers and boards around the footprint, up to a little above the
     part built so far, sized to the footprint and the model's height; timber-coloured in early
     ages, steel tubes from Industrial. No owner colour on it beyond a small banner or none.
   - **Crane:** a tower crane beside the site (footprint corner, outside the building), its jib
     turning slowly, a hook going up and down; its height from the model's full height.
   - **Printer:** the gantry, its head tracing the outline at the current height, a faint glow
     at the nozzle; the building below shows printed layers (a banded material or rings).
   - **Every look moves and shows progress:** something visibly works (the lifted load, the
     crane's jib and hook, the printer's head) and the material piles shrink or the scaffolding
     climbs as the site advances, so a viewer reads both "being built" and "how far".
   - The building itself shows the model cut off at the progress as today, without the owner's
     colour flooding it (the owner's colour stays on its usual parts once finished).
   - Instanced and cheap: many sites at once in a big city must not cost much (bench before and
     after); far away, a simpler version or none.
3. **HD hook:** if the HD program replaces site drawing, keep the hook; note it.

## Done when

- Gate green; playthrough and ascension hashes unchanged (drawing and an unused-by-sim column; if
  the column moves the seed ids, explain and report the new hashes).
- Pictures from the game (own `--script`/`--screenshot`): a site in each of the four looks at
  about a third and two thirds built, close and at a movie distance; a busy city with several
  sites. Posted on issue #243 for the owner's approval before merging (validate in the ticket).
- Bench of a city with ten sites: frame time before and after.

Crates: `rom-render` (and `rom-kit` if the parts are kit parts), `rom-app` only to carry the age
look into the snapshot, the schema and generator. After task 242 (both are `rom-render`).
