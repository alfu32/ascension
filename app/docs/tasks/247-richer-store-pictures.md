# Task 247: Ten richer pictures for the store listings

Owner, chat 2026-12-13 (verbatim): "we need to update the store listing, please use richer images
( more buildings, bigger battles, more ciies, more spaceships, buildings under cosntruction, units
in formation, ages the whole nine yards ). youve got 10 picures to illustrate all this". Issue #246.

## What the ten pictures must show

Together, the ten pictures must show the whole game. Each one must be full: a busy, rich scene,
never an empty field with one building. Plan one subject per picture, spread across the ages:

1. A large Ancient or Classical city with many buildings and some under construction, showing
   the building work of their age: shear legs, scaffolding.
2. A Medieval or Gunpowder army in formation (ranks of infantry, cavalry, siege) marching out
   of a walled town, with walls, gates and towers.
3. A big land battle: hundreds of units, two armies clashing, Gunpowder to Modern.
4. An Industrial city at full size: factories, a rail or road web, cranes over buildings under
   construction, and the season visible (snow or autumn).
5. Several cities of one player on the round planet, seen from high up: borders, roads, trade.
   Show many cities, not one.
6. Naval and air war: a fleet at sea with aircraft overhead, Modern or Information age.
7. An Automation or Fusion city: printing rigs on sites, drones, the tall buildings of the age.
8. A space fleet: many starships in formation or in battle in orbit or in a star system, with
   the planet or the star in frame and large enough to read.
9. The star map or a star system with colonies, trade lanes and fleets: the empire at scale.
10. Ascended play: the ascended planet with an avatar, or a world being terraformed or
    destroyed.

You may swap a subject if another picture covers it better. The ten together must cover the
owner's list: more buildings, bigger battles, more cities, more spaceships, buildings under
construction, units in formation, and the ages.

## How

- **Staging.** Use the game's own scripts (`app/assets/scripts/*.txt`: `rich-start-NN-*.txt`,
  `big-battle.txt`, `fleet-clash.txt`, the `place`, `grant-age` and other script commands) and
  the game's own `--script` and `--screenshot` paths only.
  - New staging scripts go in a scratch folder, or in `app/assets/scripts/` if they are worth
    bundling.
  - Turn on the seasons or a time of day if they help the picture.
- **The HUD.** Show the in-match HUD in at least six of the ten pictures, because that is what
  players see. The pure scenery shots may hide it, if the game has a way to.
- **Resolution.** Capture at 1920x1080 or larger, at the game's own size. The Microsoft Store
  needs 1920x1080 or more (16:9 preferred). The Snap Store allows up to 3840x2160, 2 MB each.
- **Looking.** Look at every picture you take with Read. Reject any shot that:
  - is empty, blurry or dark;
  - has a floating or broken model;
  - has the camera inside terrain;
  - has an overlay covering the subject.

  A picture passes only if the subject named in its caption is plainly there, large enough to
  read (`verify-screenshots-critically`).
- **Where the pictures go.** Save them as `app/docs/img/247-NN-<subject>.png`.

## Listings

- **Microsoft Store kit.** Replace all ten screenshots in
  `packaging/microsoft-store-kit/source/screenshots.json` with the new pictures. Each gets an
  English caption that says what is in the picture, in plain words. Translate the ten captions
  into all 36 other languages in `localized-copy.json`, in the style of the existing ones. Rebuild
  with `build_submission.py`; its validation must pass.
- **Snap Store.** Choose the best four of the ten for the screenshots in
  `packaging/snapstore/source/listing.json`, then rebuild `upload/` and `listing.md` with the
  kit's builder and run its test. Keep each file within 2 MB.
- **Site.** Leave the site alone unless the owner asks.

## Done when

1. The ten pictures are posted on issue #246 with their captions, for the owner's approval.
   Merge only after the owner approves (`validate-in-ticket`).
2. Both kits build and validate.
3. The release gate passes, or, if only docs, packaging and scripts change, the kits' own
   checks and the name scan pass.
