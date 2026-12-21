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

The packages are not part of this kit. The Release workflow submits them (next section); by hand,
upload `ascension-X.Y.Z-windows-x64.msix` and `ascension-X.Y.Z-windows-arm64.msix` from the GitHub
release in the Packages section.

## Release to the Microsoft Store (task 251)

After the GitHub release is published, the job `msstore` of `.github/workflows/release.yaml` runs
`scripts/release/msstore.py`, which uses the documented Microsoft Store submission API
(Partner Center, Entra ID client credentials):

1. It downloads the x64 and arm64 `.msix` of the release (package version `X+1.Y.Z.0`, see
   `SUBMISSION.md`) and the release notes.
2. It creates a submission, which Partner Center clones from the last published one, and changes
   only the packages (both architectures in one submission; the old ones are removed) and
   "What's new". The text above the workflow's "Ascension — Rise of Man X" line of the release
   notes (the changelog) becomes the release notes in every language; with no changelog they
   are left as they were. Listing text, pictures, prices and age rating stay as they are.
3. It commits the submission, so it goes to certification. The job summary shows the submission
   id and its status.

**A pending submission.** A draft (`PendingCommit`) or a failed one (`CommitFailed`,
`PreProcessingFailed`, `CertificationFailed`, `ReleaseFailed`, `PublishFailed`) is deleted and
replaced. One in certification or publishing is never cancelled: the job ends with a
`::warning::` naming the version and the state, and the next release submits. A Store failure
never blocks or undoes the GitHub release (the job runs after `publish`).

**One-time setup (owner).**

1. Make one submission by hand in Partner Center, with the age-rating questionnaire (the API
   needs it). Afterwards change submissions that the workflow created only through the API:
   editing one in Partner Center stops the API from committing it (delete it there, then re-run).
2. Partner Center, Account settings → User management → Microsoft Entra applications: add (or
   create) an application and give it the **Manager** role. Open it: copy the **Tenant ID** and
   **Client ID**, and use **Add new key** to create the client secret (copy it at once; it
   cannot be shown again). Note the expiry date; the job fails with "Entra ID token request
   failed" when the secret has expired, so create a new one and replace the GitHub secret.
3. The **Seller ID** is under Account settings → Organization profile → Legal info (Developer
   tab), "Microsoft Store seller ID".
4. GitHub repository → Settings → Secrets and variables → Actions: secrets `MSSTORE_TENANT_ID`,
   `MSSTORE_CLIENT_ID`, `MSSTORE_CLIENT_SECRET`, `MSSTORE_SELLER_ID`, and the variable
   `MSSTORE_PUBLISH` set to `true`. Without all four secrets and the variable the job is skipped
   with one notice line. (Submission API v1 identifies the app by its Store ID from
   `packaging/windows/store-identity.json`; the seller ID is required for the gate and reserved.)

**Older version by hand.** Actions → Release → Run workflow, with the input `version` set to a
published release (for example `0.211.0`). Only the `msstore` job runs, on that release's assets.

**Limits.** Apps with mandatory updates, Store-managed consumables or Pricing Version 2 get HTTP 409
from this API; the job then fails with the message and the upload stays manual.

## Tips through Store add-ons (tasks 249 and 250)

Outside a package the launcher's yellow "Buy me a coffee" button opens the buymeacoffee.com QR
(task 249). In the MSIX (the program has a Windows package identity, `GetCurrentPackageFullName`)
the same button opens the **tip add-ons**, paid through Microsoft's own purchase dialog
(`Windows.Services.Store`), as Microsoft Store policy 10.8.2 asks of games. The tips unlock
nothing.

**Creating the add-ons in Partner Center** (done for the first three on 2026-12-21):

1. Apps and games → Ascension-CE → Add-ons → *Create a new add-on*, product type **Consumable**
   (choose **Developer-managed** when asked: the game reports each purchase fulfilled at once
   with quantity 1; a Store-managed consumable also works, the game then fulfils its whole
   balance, but the Release workflow's submission API refuses apps with Store-managed
   consumables, see "Limits" above). Product ID: any (`tip.coffee`); the game uses the Store ID.
2. Pricing and availability: a price tier per tip, rising from coffee to dinner; all markets.
3. Store listing: the name ("Buy me a coffee", "Buy me lunch", "Buy me dinner"), the
   description that says it unlocks nothing, and the 300 x 300 icon, all in
   `artwork/addons/` (its `README.md`).
4. Submit. Each add-on's Store ID (`9N…`, 12 characters) is on its overview page.

**Where the IDs go:** `app/assets/launcher/store-tips.json`, one entry per tip (`storeId`,
`label`, `icon`). A tip with an empty `storeId` is not shown; with none the Store package hides
the button. No third-party payment option is needed in Partner Center: the payment is Microsoft's
own. The code is `app/crates/rom-app/src/launcher/tips.rs` and `store.rs`; `app/docs/launcher.md`
describes the pop-up.

**Testing a purchase** works only from a Store-installed package: the app must be published
(it may be hidden from search, or a package flight for the owner's account), installed from the
Store and started once. A sideloaded MSIX from the GitHub release has a package identity too,
so it shows the tips, but the Store does not sell to it; a purchase there ends with "The purchase
did not go through".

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
to 1920 pixels wide. They were captured with the game's own `--script` and `--screenshot` in its
window on the desktop, 1881 x 1048 (the window manager keeps the window a little under 1920 x 1080),
from matches played by computer players or set up within the rules (task 247).

| # | File | Source | Caption |
| --- | --- | --- | --- |
| 1 | `01-classical-city.png` | `247-01-classical-city.png` | A Classical Age city at work, with scaffolding around new buildings beside its farms and forest |
| 2 | `02-medieval-army.png` | `247-02-medieval-army.png` | A Medieval army of pikemen, knights and trebuchets marches out of town in formation |
| 3 | `03-industrial-winter.png` | `247-03-industrial-winter.png` | An Industrial Age city in winter, with factories, star forts and a crane over a new building |
| 4 | `04-modern-battle.png` | `247-04-modern-battle.png` | Two Modern Age armies of tanks and infantry clash outside a city |
| 5 | `05-naval-battle.png` | `247-05-naval-battle.png` | Warships fight in a bay while cranes raise a Modern Age city on the shore |
| 6 | `06-automation-city.png` | `247-06-automation-city.png` | Printing gantries raise new buildings in an Automation Age city |
| 7 | `07-many-cities.png` | `247-07-many-cities.png` | Ten cities of one nation spread across the round home planet in the Automation Age |
| 8 | `08-space-cruisers.png` | `247-08-space-cruisers.png` | Six space cruisers built at the spaceport hold orbit above the capital |
| 9 | `09-home-star-system.png` | `247-09-home-star-system.png` | The home star system: its star, four planets and the cruiser fleet beside the home world |
| 10 | `10-destroyed-city.png` | `247-10-ascended-destroys-city.png` | A city destroyed by an ascended player burns among its ruins |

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
