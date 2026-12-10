# Ascension Microsoft Store listing kit

Store ID `9NMRFVFPS745`, package `K3D0.Ascension-CE`
(`packaging/msstore-identity.txt`, `packaging/windows/store-identity.json`).

**Import the folder `packaging/microsoft-store/` in Partner Center** (Store listings →
Import listings). It holds one CSV, `listingData-9NMRFVFPS745-ascension.csv`, ten desktop
screenshots and four Store logos. The CSV has one column per language, the same 38 locale
columns as the Partner Center export, every one filled with Ascension's title, short and long
description, features, search terms, hardware notes, release notes and screenshot captions;
the `default` column carries the US English copy. The copy describes the game as of 0.204
(fifteen ages, teams, cooperative building, the curfew, public servers, slow presets, seasons,
piloting, ascended play with its good and evil paths, stellarators, drop-in games); the
fleet, sold separately (`app/docs/editions.md`), is not advertised. Screenshot paths are written as `microsoft-store/<file>.png`,
relative to the selected folder.

**Before importing, compare with a fresh Partner Center export.** The field rows (names, IDs
and types) and the language columns of `source/listingData-9NMRFVFPS745-template.csv` come
from an export of another listing on the same account, with its values cleared. Export
Ascension's listing once from Partner Center; if its rows or columns differ, put the export's
rows in the template (values cleared) and rebuild.

The packages are not part of this kit: upload `ascension-X.Y.Z-windows-x64.msix` and
`ascension-X.Y.Z-windows-arm64.msix` from the GitHub release in the Packages section.

## Contents

- `source/`: the template CSV, the English copy (`en-us.json`, `en.json`), the other 36
  languages (`localized-copy.json`, drafts to be reviewed by native speakers, each with its
  ten screenshot captions under `captions`), the screenshot list with the English captions
  (`screenshots.json`), Microsoft's supported-language codes, and the scripts and their
  tests.
- `locales/<locale>/`: the generated copy of each language as text files, for review.
- `artwork/`: the Store logos and promotional image, SVG and PNG, drawn from the game's
  emblem and HUD colours (`render_artwork.py`). The 2:3 poster art (720 x 1080) and the 1:1
  box art (1080 x 1080) keep the name in the top two-thirds, and the 16:9 super hero art
  (`PromoImage1920x1080`) carries no title, text or interface, as Microsoft asks.
- `documentation/`: submission steps, certification notes, the privacy policy (Markdown and
  HTML), a quick start, the language table and a screenshot gallery.
- `screenshots-manifest.json`, `language-coverage.json`, `validation-report.json`: generated
  records of what was built and checked.

## Rebuild and check

```sh
python3 packaging/microsoft-store-kit/source/render_artwork.py     # needs cairosvg
python3 packaging/microsoft-store-kit/source/build_submission.py   # needs Pillow
python3 -m unittest discover -s packaging/microsoft-store-kit/source -p 'test_*.py'
```

The builder checks every field against Partner Center's limits (lengths, at most seven search
terms and 21 words, at most ten desktop screenshots), the image sizes, and the import folder
itself: exactly one CSV, a flat folder, every referenced file present and every file
referenced. The tests run in the release workflow. Nothing here talks to Partner Center:
import, age rating, pricing and submission are done by hand (`documentation/SUBMISSION.md`).

## Screenshots

Ten desktop screenshots, chosen from `app/docs/img/` (`source/screenshots.json`), each scaled
to 1920 pixels wide. Several captures are 1280 or 1600 pixels wide; they are scaled up, which
softens them slightly. New captures at 1920 x 1080 would look sharper.

| # | File | Source | Caption |
| --- | --- | --- | --- |
| 1 | `01-city-and-dogfight.png` | `orbital-dogfight.png` | A city of the space ages on its round home planet, with aircraft fighting overhead |
| 2 | `02-town-snow.png` | `222-town-snow.png` | A snowbound town of the Industrial Age under a winter sky |
| 3 | `03-cog-at-sea.png` | `167-cog-leaving.png` | A medieval cog carries soldiers to another shore |
| 4 | `04-jet-pilot.png` | `211-jet-pilot.png` | Piloting a jet fighter in first person over a city |
| 5 | `05-shield-line.png` | `156-up.png` | A shield line holds attackers back in the Spacefaring Age |
| 6 | `06-debris-ring.png` | `234-debris-ring.png` | A planet destroyed by an ascended player leaves a ring of debris beside a living world |
| 7 | `07-lift-off.png` | `170b-orbit.png` | A barracks lifts off on its engines, bound for another planet |
| 8 | `08-stellarator.png` | `235-link.png` | A stellarator opens a link to another star system |
| 9 | `09-destroyed-city.png` | `234-destroyed-city.png` | A city destroyed by an ascended player burns among its ruins |
| 10 | `10-launcher.png` | `183-presets.png` | Quick matches, galactic wars and slow games from an evening to a week |

## Partner Center requirements used

Checked on 2026-11-30 against Microsoft's
[App screenshots, images, and trailers for MSIX app](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/screenshots-and-images)
(updated 2026-08-24):

- up to 10 desktop screenshots, PNG, at least 1366 x 768 (up to 3840 x 2160), under 50 MB,
  each with a caption of at most 200 characters per language;
- Store logos as PNG: 2:3 poster art 720 x 1080, 1:1 box art 1080 x 1080 and the 1:1 app
  tile icon 300 x 300; text may be laid over the bottom third of the poster and box art;
- 16:9 super hero art, 1920 x 1080: no title or other text, no app interface, key imagery
  above the bottom third.

From Microsoft's
[Add and edit Store listing info for MSIX app](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/add-and-edit-store-listing-info)
(updated 2026-08-24): description up to 10 000 characters, plain text, no URLs; *What's new*
up to 1500 and blank on a first submission; up to 20 features of 200 characters; short
description up to 1000, but only the first 270 show in some views (the tests keep every
language within 270); up to 11 hardware lines of 200 characters each.

The text limits the builder checks (title 256, short description 1000, description 10 000,
release notes 1500, features and hardware lines 200, at most seven search terms of 21 words
in all) are unchanged from the earlier kit; this update did not re-check them.

The Snap Store kit, built the same way, is in `packaging/snapstore/`.
