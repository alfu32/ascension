# Task 197: Store listings brought up to date: Microsoft Store and Snap Store

The owner, 2026-11-30 (chat, verbatim): "you need to update the ms store listing csv in a folder
for upload including screenshots and all necessary art for the store listing, same for the snap
store".

## What exists

- **The Microsoft Store kit,** `packaging/microsoft-store-kit/`, last brought up to date around
  0.148 (fourteen ages). Read its `README.md` first.
  - `source/`: the template CSV, the English copy (`en-us.json`, `en.json`), the other 36
    languages (`localized-copy.json`, drafts), the screenshot list with captions
    (`screenshots.json`), the builder (`build_submission.py`), the artwork renderer
    (`render_artwork.py`) and their tests.
  - The builder writes the import folder `packaging/microsoft-store/`: one CSV
    (`listingData-9PHHR2KQKVJ2-ascension.csv`, 38 language columns), ten desktop screenshots
    and the Store logos, and checks Partner Center's limits.
  - The title stays **Ascension RTS**, a reserved name in Partner Center: do not change it.
- **The Snap Store folder,** `packaging/snapstore/`, is empty. The snap's own metadata (title,
  summary, description) comes from `scripts/release/snap.py`.
- **Screenshots** of the current game are in `app/docs/img/`, 450+ of them. The recent tasks'
  captures are named by task number, for example:
  - `184-curfew-on.png`, `186-curfew-editor.png`;
  - `190-join-servers.png`, `192-ally-built-farm.png`;
  - `195-lobby-teams.png`, `195-rankings-by-team.png`;
  - the space ages and the HUD captures.

## What to do

1. **The English copy, for the game as it is now (0.170):**
   - fifteen ages, the last the Galactic Federation;
   - round planets and star systems;
   - computer players at a human pace for each difficulty;
   - slow-game presets (an evening to a week);
   - teams at setup, and cooperative building between teammates;
   - the curfew for long online games;
   - LAN and online play, with public servers listed in the launcher and dedicated servers;
   - lift-off buildings;
   - the Ascension.

   Read the README and `docs/editions.md`. Do not advertise the fleet (it is sold separately,
   `docs/editions.md`). Keep within every Partner Center limit the builder checks. Write the
   release notes for the current version.
2. **The other 36 languages:** regenerate the drafts from the new English, with the same
   structure, still marked as drafts for review by native speakers (as now). Keep the
   reserved title.
3. **Screenshots:** choose the ten best current captures, at least 1920 pixels wide where
   possible and none older than the features they show. Write a caption for each in
   `screenshots.json` (English, and translated with the copy), then rebuild. Look at each one
   with Read before choosing it. No screenshot with a secret-looking string (a key or token).
4. **Artwork:** check the Store logos and promotional image still match the game's look (the
   emblem, the HUD colours). Re-render only if they are wrong or missing a size Partner Center
   now asks for.
5. **Rebuild and check:** `render_artwork.py` if needed, `build_submission.py`, and the kit's
   tests. Then `validation-report.json`, `language-coverage.json` and `screenshots-manifest.json`
   are refreshed.
6. **The Snap Store kit** in `packaging/snapstore/`, the same idea:
   - `listing.md`, ready to paste: title, summary (79 characters at most), description in the
     store's Markdown subset, categories, website, contact, licence ("Proprietary", see
     `LICENSE`), and links.
   - **Images:** the icon (PNG, the size the store wants), the banner (and banner icon if the
     store still uses one), and up to five screenshots, each within the store's size and
     weight limits.
   - `README.md` with the upload steps (snapcraft.io → the snap's Listing page) and the limits
     used, with the date they were checked.
   - **Check the current requirements** on snapcraft.io's own documentation (web search),
     and cite the pages in the README.
   - **Match the snap's metadata:** make `scripts/release/snap.py`'s summary and description
     match the listing, so the snap's own text agrees with the store page. Keep the snap's
     tests passing (`scripts/release/test_release.py`).
7. **Docs:** update the kit README and `documentation/SUBMISSION.md` where things changed.

## Rules

- **Nothing is submitted.** The owner imports and uploads by hand. Do not log in anywhere.
- **No names** of reference games, studios, films or composers, and never the word
  "hyperlane", in any language.
- **Licences:** fonts or images used in the art must be ours or under licences AGENTS.md
  allows.
- **Python only for the kit:** no Rust build is needed.

## Done when

- `python3 -m unittest discover -s packaging/microsoft-store-kit/source -p 'test_*.py'` and
  `python3 -m unittest scripts/release/test_release.py` (or how that test is run) pass.
- `packaging/microsoft-store/` holds the new CSV, ten screenshots and the logos, with nothing
  else in it.
- `packaging/snapstore/` holds the listing, the images and the README.
- **Report** the screenshots chosen (file, caption, source) and any limit you had to work
  around.
