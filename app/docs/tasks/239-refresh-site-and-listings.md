# Task 239: The public site and both store listings describe the game as of 0.204

Owner, chat 2026-12-10 (verbatim): "we need to refresh : https://ascension-euw-1.duckdns.org/index.html
we need to refresh the msstore and snapstore listings". Issue #239.

The site's home page is `README.md` (`site/README.md`); the Snap Store copy is
`packaging/snapstore/source/listing.json`; the Microsoft Store copy is
`packaging/microsoft-store-kit/source/` (English `en-us.json`, `en.json`; 36 other languages in
`localized-copy.json`). They describe the game as of 0.170 to 0.188. Since then, among others:

| Release | What players notice |
| --- | --- |
| 0.188.0 | a lost capital passes to the largest city |
| 0.189.0, 0.190.1, 0.192.0, 0.194.0, 0.196.0 | seasons: snow with volume and a soft snow line, autumn colours and fallen leaves, clouds and their shadows, winter lights in towns |
| 0.190.0 | the last three age advances cost, each with a strong bonus |
| 0.191.0 | trade routes scale with cities; caravans find their own route |
| 0.193.0 | drone operators reach 32 tiles |
| 0.195.0 | computer players found automated colonies |
| 0.197.0 and earlier (task 200, 211) | piloting: take direct control of a soldier, a tank, an aircraft or a spaceship |
| 0.198.0 | inner forest trees carry their leaves high |
| 0.199.0 | ascended play: the ascended planet, an avatar, the good or the evil path |
| 0.200.0 | the good path: terraform worlds, create planets, create stars (five stars win) |
| 0.201.0 | walls, gates, towers and minefields inside forests |
| 0.202.0 | drop-in network games: join any time, no waiting lobby |
| 0.203.0 | the evil path: destroy cities, planets, star systems (five systems win) |
| 0.204.0 | the stellarator: dial a star system's address, step through in normal time |

Read `app/docs/ascended-play.md` (the "As built" parts), `app/docs/network.md` (drop-in),
`app/docs/climate.md` if present, and the release notes of those versions
(`gh release view <v> --repo alfu32/ascension --json body --jq .body`) for the facts.

## Change

1. **`README.md`** (the site's home page): bring "How it plays" up to date. A short section on
   the seasons and the weather (presentation only; say so plainly), piloting, the late-game
   changes in a sentence or two where they belong, the forest defences in "Walls, gates and
   shields", drop-in games in "Play together", and the section "Ascension, and bringing worlds
   to life" rewritten for ascended play: the avatar, good or evil, the five-step wins, the
   stellarator. Add a few pictures from `app/docs/img/` (look at each before choosing: e.g.
   `222-town-snow.png`, `222-globe-north-winter.png`, `211-jet-pilot.png`, `233-*.png`,
   `234-destroyed-city.png`, `234-debris-ring.png`, `235-link.png`, `235-dialpad.png`,
   `237-tower.png`, `238-joined.png`) in the README's existing two-column table style. Keep
   the README's tone and length per section; do not touch "Technical part" beyond the design
   documents table (add `ascended-play.md`, `climate.md` and any other new design document).
2. **Snap Store** (`packaging/snapstore/`): update `source/listing.json` (description bullets:
   the seasons, piloting, ascended play with its two paths and the stellarator, drop-in games),
   keep the summary within 78 characters, regenerate `listing.md` with `build_listing.py`, run
   its test. Choose new screenshots (up to five; the store shows them uncaptioned, at most
   the store's size rules in `packaging/snapstore/README.md`) that show the newest things at
   their best, e.g. a snowy town, the ascended planet or a destroyed world, a stellarator
   link, a space battle; regenerate `upload/` with the kit's script if it has one, else copy
   and size them as the README says. Also update `scripts/release/snap.py`'s description so
   the snap carries the same text.
3. **Microsoft Store** (`packaging/microsoft-store-kit/`): update the English copy (description,
   features, short description, search terms, release notes "what's new in 0.204") and the
   screenshot list (ten; replace the weakest with the new pictures, with captions). Update all
   36 other languages in `localized-copy.json` to say the same (translate carefully, in the
   style of each language's existing copy; feature lines must stay within the field limits the
   build checks). Rebuild with `build_submission.py` so `packaging/microsoft-store/` (the CSV
   and the screenshots) and `locales/` are regenerated; its validation must pass. Keep the
   fleet out (sold separately, `app/docs/editions.md`). The kit's README says "as of 0.170":
   make it "as of 0.204".
4. Leave `site/` alone except `site/README.md` if a page is added; the orchestrator rebuilds and
   deploys the site after merge (it needs a release build and the screenshots of every model).

## Rules

- Content names: no names of other games, studios or fiction (AGENTS.md).
- The game is "all rights reserved"; "free to download and play" stays.
- Pictures only from `app/docs/img/` (the game's own screenshots); never capture the desktop.
- Say "the sun's light orbits the planet" (never "the sun orbits the planet") if the day is
  mentioned.
- No Rust crate changes. Run the kits' own tests (`python3 -I -m pytest` or `unittest` as
  they are written) and `python3 -I scripts/release/check_headers.py`.

## Done when

The README reads up to date and its pictures load (relative links); both kits rebuilt with their
checks green; the diff lists every changed copy field; a short report of what each store needs
uploaded by hand (Snap Store screenshots and banner on snapcraft.io; Partner Center import of
`packaging/microsoft-store/`).
