# Task 208: Sea ships drawn at a believable size

The owner, 2026-12-05 (verbatim): "I realise that naval units are ridiculously small compared to
the size of one unit, especially in the more modern ages .... on landing ship that accomodates
20 or 30 units is as big as 2 tanks ... spaceships are much better sized in this respect by
comparison. Naval vessels sizes should be definetly bigger ."

Data first: `app/db/seed.sql` (`et_view_scale` rows), `app/db/models/` only if a hull needs it;
`rom-render` and `rom-app` only where the planet view does not yet apply the row to sea ships.
`rom-sim` only for the collision radius below, with the hash change reported.

## Read first

- `AGENTS.md`, `app/docs/database.md` (how to add content), `app/db/schema.sql`
  (`et_view_scale`, `entity_type.radius`, `et_container`).
- `app/crates/rom-app/src/looks.rs` (`ship_scales`), `app/crates/rom-render/src/worker.rs`
  (`dress_ships`, `floor_ships`), `app/crates/rom-render/src/scene/space.rs`.
- Model files: `app/db/models/unit.*@*.sql` for every unit that moves on water
  (`et_movement` class `ship`).

## Today

- Every unit has collision radius 250 milli-tiles, tanks and dreadnoughts alike.
- Starships have `et_view_scale` rows: drawn at 200–300 % on a planet (survey ship 200 %,
  battleship 300 %).
- Sea ships have no row and are drawn at 100 %. The modern landing ship's hull is 4.2 model units
  long; the modern tank's is 1.84. A landing ship that carries 25 units looks like two tanks.

## Change

- **A size for every sea ship.** Give each unit with movement class `ship` an `et_view_scale`
  row, so that on the planet:
  - small early craft (trireme, war galley, cog) are about 1.5× today;
  - sailing warships and transports (carrack, fluyt, frigate, ship of the line) about 2×;
  - steel ships (ironclad, troopship, destroyer, dreadnought, landing ship) about 3×;
  - late ships (missile cruiser, drone cruiser, hover frigate) about 3–4×;
  - transports, and anything carrying 20 or more, are clearly longer than a row of the vehicles
    they carry: a modern landing ship at least six modern tanks long.
  - These are starting values: pick the final ones from the screenshots and state them in the
    report. Keep the ranking: a dreadnought is larger than a destroyer, a transport larger than
    what it carries.
- **Check the row reaches sea ships.** If the planet view applies `et_view_scale` only to
  starships, extend it to every unit type with a row (presentation only).
- **Room on the water.** A ship drawn three times larger must not visibly overlap its neighbours
  or the shore:
  - raise `entity_type.radius` for the larger ships in proportion, within what the pathfinder and
    avoidance accept;
  - check that ships still leave every dock and pass the straits of the `map.many_worlds` and the
    default planet maps at the test seeds;
  - this changes the simulation: update the playthrough, ascension and duel figures
    deliberately, and report the old and new values. If larger radii stall ships, report it and
    keep the radius at the largest value that works.
- **Docks and harbours** stay as they are unless a larger ship can no longer be built or leave;
  report it if so.
- **The fight matrix** must stay answered (`unanswered=0`).

## Not in this task

- Starship sizes, costs (task 209), new hulls or detail.

## Done when

- **Gate:** green; changed hashes named with the reason.
- **Database:** loads with both lint views empty.
- **Tests:** every unit with movement class `ship` has an `et_view_scale` row; a ship of each
  size class leaves a dock and reaches open water at a test seed.
- **Screenshots** through `--script`, game window only:
  - `app/docs/img/208-landing-ship.png`: a modern landing ship beside a row of modern tanks on
    the shore;
  - `app/docs/img/208-fleet.png`: one ship of each age at sea, side by side;
  - `app/docs/img/208-before.png`: the landing ship scene on main.

Issue #212.
