# Task 241: Cities stand further apart

Owner, chat 2026-12-11 (verbatim): "another problem is cities being cramed toghther : 1. is hard
for the viewer to 'read' the city limits 2. with shields on there's efectively a blue mist over
the entire image that makes it difficult to read whats underneath .... its because the shields
are big and they are superimposed accumulating more and more blue mist effect ... cities have to
be spread more". Issue #241. The drawing side (shields as one layer, readable city limits) is
task 242.

## Why they are crammed

- `city.spacing` = 20 000 milli-tiles: a new city may stand 20 tiles from another.
- A city's area (its economic radius) is 16 tiles and grows by `city.radius_per_building` up to
  `city.radius_from_buildings_max` = 8 more: 16 to 24 tiles.
- So two neighbouring cities' areas overlap by 12 tiles at once and by up to 28 when grown; a
  city's Energy Shield covers its area (`SHIELD_COVER`), so their domes overlap as much.
- A city must be founded inside its owner's territory (`in_own_territory`); a city's border
  radius is 40 tiles (`generate.py`, `et_territory`), so the spacing has to stay below it unless the
  border grows too.

## Change (rules data; the computer players adapt)

1. Raise `city.spacing` so that two neighbouring cities' areas, grown to their cap, do not
   overlap and a visible gap of open land stays between them: about 2 × 24 + a few tiles, i.e.
   around 52 tiles. Raise the city's border radius with it so a new city still fits inside the
   founder's borders (e.g. 56 to 60 tiles), and the nation modifiers that scale it keep their
   share. Keep `trade.min_route` equal to the spacing (its note says so). The numbers are yours
   to propose with the proof below; say what each one changes.
2. The constant is in the generated seed: change it in `app/db/content/generate.py` (find where
   `city.spacing` and the other `game_constant` rows come from) and regenerate; never hand-edit
   `seed.sql`. Update its note.
3. Computer players (`rom-ai`): check that they still find city sites at the new spacing (the
   expansion and site search, automated colonies, the assistant's "wants a city"), on Planet,
   Many Worlds and the test maps, and that they do not stall. Fix only what the spacing breaks.
4. Map generation and setup: check that start positions are far enough apart for each player to
   found its second and third city (`rom-mapgen`, the "together" placement). Report, and fix
   only if the spacing makes a setup impossible.
5. Tests and docs: update tests that place cities 20 tiles apart; `app/docs/database.md` and any
   design doc that names the spacing.

## Done when

- Gate green; the database loads with empty lint views; `generate.py --check`.
- The playthrough and ascension hashes change (expected): report them; the playthrough still
  reaches the Federation and ascends.
- The duel table: still decided, mean tick reported against 41 379; the fight matrix unchanged.
- `rom ai-match` on Planet and on Many Worlds with `--start-placement together` (seed 5, the
  movie's settings: `balanced:easiest` vs `builder:easiest`, `--research-speed 500`): cities per
  player and the smallest distance between two cities, before and after.
- Two pictures from the game (its own `--script`/`--screenshot`), the same town region before and
  after, posted on issue #241 for the owner's approval before merging.
