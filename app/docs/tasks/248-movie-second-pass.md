# Task 248: The ages movie, second pass: one continuous match, a living city, a steady camera

The owner watched task 247's montage (`~/Videos/ascension-movie/montage-247/ascension-ages-montage.mp4`,
cut by the orchestrator from the clips in `~/Videos/ascension-movie/store-scenes/`). Their verdict,
in chat on 2026-12-13 (verbatim): "the dynamic and scenario is on a good path but:
- the camera staggers at some point (instead of the continuous rotation it goes back a slight bit).
- at the time 0:48, fusion age, the city becomes quasi-empty of buildings ... the computer changes
  the city ... as a viewer I was expecting continuity...
- also the computer needs to spread out cities even more and not build military buildings inside
  city limits (i'd group them outside near/around a fort).
- the agent should also build defensive walls with gates and towers.
- we should see flying units starting with modern age when they appear
- there is a sea in the distance, we should have some ships patroling there so that we can see
  their silhouettes in the distance." Issue #247.

Background:
- **The pace stays.** The pace of 247 is right and is the slowest the owner accepts. Per age: about
  2 s with the age panel, then 3 s of the scene. Game speed is as fast as in 247 (400).
- **At most 3 zoom cycles** in the whole movie, and soft moves.
- **Read first:** `app/docs/tasks/247-richer-store-pictures.md` and `245-movie-city-spacing-and-pacing.md`,
  and `app/crates/rom-app/src/autopilot.rs` (brain options, not saved, default off, as with the
  city spacing of tasks 241 and 245).
- **Why 0:48 broke.** 247 shot ages 9–11 in a second match, started in the Automation age, because
  the first match crashed at the zoom (fixed in 0.208.0). That broke continuity.

## Change

1. **One continuous match** from the Ancient age to the Federation (and ascended play if the brain
   gets there), recorded age by age. Use 247's staging (seed, map style, autopilot, grants, speed)
   where it served. The same city must be seen growing through every age, and ages 12–14 must be
   as full as the rest.
2. **Military buildings outside the cities, around a fort.** Add a brain option (rom-ai `Brain`,
   not saved, default off, so the computer players and every baseline stay unchanged), set by
   `Autopilot` and a launcher or CLI flag like `--autopilot-city-spacing`. The brain then:
   - places its military production buildings (barracks, stables, ranges, factories of war,
     airfields, …, chosen by component or tag, never by key: hard rule 2) outside its
     cities' built-up area, grouped near or around a fort or the age's fortification;
   - stays within the rules: territory, spacing, limits.

   Find in the rules what a military building is and where building is allowed outside the
   city. If a building can only stand inside a city's territory, put it at the territory's edge,
   away from the centre. Rule out nothing by name.
3. **Cities spread out more:** a wider spacing than 245's 80 000 in the movie run (try 120 000,
   strict). Check that the brain still founds its cities.
4. **Walls with gates and towers.** A brain option (same pattern) makes the brain build a ring of
   the age's walls, with gates on its roads and towers, around its main city once walls are
   available, by the existing fortify logic if there is one (`rom-ai/src/fortify.rs`). Check that
   units and citizens still get in and out through the gates.
5. **Aircraft from the Modern age.** In the movie run, once aircraft are available the brain trains
   a few and keeps them flying (patrol over its cities, or the air orders it already has), so that
   they show in the background of the city shots.
6. **Ships at sea.** Pick a seed or map where the framed city has sea within sight. The brain keeps
   a few warships patrolling that sea, so their silhouettes show in the distance.
7. **The camera stagger.** In 247's clips, the continuous turn steps back a little at one point.
   - Find out whether the stagger is in a raw clip (look at the frames around each age change, and
     at what the camera director, the settle of a focus, or a `cam` script line does there) or
     comes from the cut. The edit joins 0.5–2.5 s of each clip with 5.6–8.6 s.
   - If it is in the game, fix it in the camera code (rom-render `zoom.rs` or rom-app) with a test,
     so that a `cam turn` keeps one direction and a steady rate through an age change, a panel,
     or a focus change.
   - If it comes from the cut, say so: the orchestrator recuts.
8. **Record the clips again** with the owner's camera rules into
   `~/Videos/ascension-movie/store-scenes-v2/` (same names as 247, with the `.wav`). The orchestrator
   cuts the montage. Add a 5 s clip of the walls and gates with traffic, a 5 s clip of aircraft over
   the city, and a 5 s clip of ships at sea, if they are good.

## Scope

- **Crates:** rom-ai (brain options, default off, with tests), rom-app (flags, autopilot and staging),
  rom-render only if the stagger is in the zoom code.
- **No change to the computer players' default play:** the playthrough, ascension, duel and
  fight-matrix baselines must stay identical (playthrough 7c7079042bfc68f4, ascension
  e7f7de3744724ddf, duel 20–0 mean_tick 37419, fight matrix 301/0).
- **Determinism test:** each new brain option gets a test that runs a scenario twice with it on
  and compares the hashes (hard rule 1).

## Done when

- The release gate passes and the baselines are unchanged.
- The clips are recorded, and every one has been looked at. Check above all for:
  - continuity of the city;
  - military buildings outside the city;
  - walls, gates and towers;
  - aircraft from the Modern age on;
  - ships at sea;
  - no stagger.
- Stills of the walls, the aircraft and the ships go on issue #247 for the owner.
