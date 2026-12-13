# Ascension Snap Store listing kit

The snap is `ascension` (`ascension_X.Y.Z_<arch>.snap`, built by `scripts/release/snap.py`).
This folder holds what its store page needs; nothing here talks to the store.

- `listing.md`: every text field, ready to paste: title, summary, description (in the store's
  Markdown), categories, licence, website and contact links, and the order of the images.
- `upload/`: the files to upload, flat: `icon.png`, `banner.png` and four screenshots.
- `source/listing.json`: the text and the screenshot list. `scripts/release/snap.py` reads the
  name, title, summary and description from it, so the snap's own metadata and the store page
  say the same thing. Edit the text here, never in `listing.md`.
- `source/build_listing.py`, `source/test_listing.py`: the builder and its checks.

## Rebuild and check

```sh
python3 packaging/snapstore/source/build_listing.py    # needs Pillow and cairosvg
python3 -m unittest discover -s packaging/snapstore/source -p 'test_*.py'
python3 -m unittest discover -s scripts/release -p 'test_*.py'
```

The builder renders the icon and the banner from the game's emblem (`packaging/ascension.svg`)
with the Microsoft Store kit's renderer, copies the screenshots whole at their captured size
from `app/docs/img/`, writes `listing.md`, and checks every file against the limits below. The
tests run in the release workflow, need only the standard library, and also check that the
snap's metadata is the listing's text.

## Uploading (by hand)

1. Sign in at https://snapcraft.io with the account that owns the name `ascension`, open
   *My snaps* → `ascension` → **Listing**.
2. **Title**, **Summary** and **Description**: paste from `listing.md`. A snap uploaded later
   carries the same text, so it does not undo the edit.
3. **Icon**: upload `upload/icon.png`.
4. **Images**: upload `upload/banner.png` and the four screenshots, in the order of
   `listing.md`. The store recognises the banner by its file name, `banner.png`; it shares the
   five image slots with the screenshots, which is why there are four screenshots and no
   banner icon.
5. **Categories**: Games, then Entertainment.
6. **Website and contact links**: the website, the contact (the issue tracker) and the source
   code, from `listing.md`.
7. **Additional information**: licence `Proprietary` (the game is all rights reserved,
   `LICENSE`).
8. Save.

## Store limits used

Checked on 2026-11-30. Canonical's page for these limits,
[Store listing and branding](https://forum.snapcraft.io/t/store-listing-and-branding/16397)
(the forum copy of the former `snapcraft.io/docs/store-listing-branding`; that address now
returns "page not found" and the new snap documentation at https://snapcraft.io/docs/ has no
listing page), says:

| Item | Limit | Here |
| --- | --- | --- |
| Summary | 79 characters (snapcraft's own check allows 78) | 67 |
| Categories | up to two | Games, Entertainment |
| Description | Markdown: bold, italics, lists (`* item`), URLs, code; no headings | bold, lists, one URL |
| Icon | JPEG or PNG, 1:1, at most 512 x 512 | PNG, 512 x 512, 97 kB |
| Screenshots | up to 5; GIF, JPEG or PNG; 480 x 480 to 3840 x 2160; aspect ratio between 1:2 and 2:1; 2 MB each | 4 PNG, 1881 x 1048, the largest 1.9 MB |
| Banner | JPEG or PNG, exactly 3:1, 720 x 240 to 4320 x 1440 (1920 x 640 or more recommended), 2 MB; named `banner.png`/`.jpg` | PNG, 1920 x 640, 145 kB |
| Banner icon | optional, `banner-icon.png`/`.jpg`, shown over the left of the banner | not used |
| Slots | the banner and a banner icon count towards the five screenshots | banner + 4 |

The same thread records (December 2024) that the Listing page itself also accepts SVG icons,
from 40 x 40 up, and limits the icon file to 256 kB; the builder keeps the icon within 256 kB.
Canonical's blog post
[Make your snap store page pop](https://snapcraft.io/blog/make-your-snap-store-page-pop)
gives the banner's name, ratio and sizes, the five-image limit shared with the banner, the
79-character summary, up to two categories, and the website and contact links.

## Screenshots

| # | File | Source | What it shows |
| --- | --- | --- | --- |
| 1 | `01-modern-battle.png` | `app/docs/img/247-05-modern-battle.png` | Two Modern Age armies of tanks and infantry clash outside a city |
| 2 | `02-automation-city.png` | `app/docs/img/247-07-automation-city.png` | Printing gantries raise new buildings in an Automation Age city |
| 3 | `03-many-cities.png` | `app/docs/img/247-08-many-cities.png` | Ten cities of one nation spread across the round home planet in the Automation Age |
| 4 | `04-space-cruisers.png` | `app/docs/img/247-09-space-cruisers.png` | Six space cruisers built at the spaceport hold orbit above the capital |

The store shows screenshots without captions. The snap is the free edition: the fleet, sold
separately (`app/docs/editions.md`), is not advertised.
