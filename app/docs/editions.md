# Editions

**Current direction (owner, 2026-11-30, later the same day), verbatim:** "you know what, i'll
just allow it, ill change the marketing structure, on;y sell the fleet, while the future hd
version will have improved graphics."

- **The game download is complete.** `rom`, `rom serve`, "Run a server" and hosting from the
  command line stay in every download. Task 191 is cancelled.
- **The fleet (`rom-fleet`) is the product that is sold.** It is not in the downloads; it is
  built on the owner's server. Its source is in this public repository (all rights reserved).
  Moving it to the private repository before the first sale is an open question.
- **The gameplay features are free for everyone:** cooperative building (task 192), the
  computer-assisted affairs (task 193) and team switching (task 196). The `assist` cargo feature
  (named `hd` until task 199) stays on by default, and the release builds use the defaults. It
  carries only the computer-assisted affairs (`rom-ai`'s `assist` feature); team switching and
  the cooperative-building switch are in every build.
- **HD is a future graphics edition:** better models, textures, rendering and sound. Its content
  lives in the private repository (CLAUDE.md).

**HD edition (owner, 2026-12-04):**
- **Where:** a separate HD program built in the private repository `alfu32/ascension-hd`, on top
  of this repository's crates pinned to a release tag.
- **What it adds:**
  - higher-detail models and textures;
  - effects: bullets as moving tracers, energy bolts and beams with a glowing core;
  - weather and fog;
  - recorded, realistic sound in place of the generated sounds.
- **The community edition (the free download) is not affected.** This repository gains only
  hooks whose defaults draw and play exactly what the game does today (task 199,
  `app/docs/hd-seams.md`).
- **Both editions play together in one match.**
- **Direct control of a unit** (first person, aircraft and spaceships included) is gameplay and
  free in every edition (task 200).
- **The `hd` cargo feature is renamed `assist`** (task 199): it only carried the
  computer-assisted affairs. `default = ["assist"]`; `--no-default-features` builds the game
  without them.
- **How an edition is built (task 199):** `rom-app` is a library with a thin program. The
  community edition's `main` calls `rom_app::run(Edition::community())`; the HD program calls
  `rom_app::run` with its own `Edition` (its name, its render extension and its sounds).
  Everything else is shared, so the editions play together. The hooks are described in
  `app/docs/hd-seams.md`.

The sections below record the plan this replaced, for reference.

## Earlier plan (superseded the same day)

The owner's product range, 2026-11-30 (verbatim):

- "ascension RTS : free ( includes lan parties )"
- "ascension HD : payed, 29.99 a piece includes computer assisted features, can lan party, maybe
  better models ( higher poly, better textures )."
- "ascension CAFE : includes fleet and cli server, payed, 59.99 up to 32 seats."
- "ascension OP : includes fleet and cli server, payed 299.99 up to 1024 seats"
- "ascension BUSINESS : includes all of the above, 999.99 payed annualy"

The owner also said: "i want to be able to freely test these features but they shouldnt be active
on the regular distribution."

## How editions are built

*Superseded by the direction above: the feature is now `assist`, and only the fleet is kept out
of the downloads. Kept as the record of the earlier plan.*

The code is one codebase in this repository (owner, 2026-11-30). Each edition is chosen at build
time with cargo features.

| Feature | Turns on | In |
| --- | --- | --- |
| `hd` | premium gameplay: the computer-assisted affairs (task 193); the switch for cooperative building in the setup forms (task 192) | HD, BUSINESS |
| `server-window` | the launcher's "Run a server" and the headless server window (task 191) | development builds; later CAFE, OP, BUSINESS |
| (separate programs) | `rom` (the command line with `rom serve`) and `rom-fleet` | not packaged in RTS (task 191); later CAFE, OP, BUSINESS |

- **Development builds:** premium features are on by default, so `cargo run`, the release gate
  and every test cover them.
- **The free release (RTS):** built with them off (`--no-default-features` plus the base
  features). Its program does not contain the premium code; it is not merely hidden.
- **Rule features are in every build.** A feature that changes the game's rules, such as
  cooperative building, has to be computed identically on every machine of a match. Its rule is
  therefore in every build, free included. Only an edition with the matching feature can switch
  it on in a match's setup, and free players can join such a match (owner, 2026-11-30: option
  (a)).
- **Per-player features** run only on the machine of the player who uses them and act through
  that player's ordinary orders. Such a feature, like the computer-assisted affairs, is absent
  from the free build, and matches remain shared between editions.

## Releases (owner, 2026-11-30)

One tag gives one GitHub release with three families of assets:
- RTS, the game without `hd`;
- HD, the game with `hd`;
- the server bundle (`rom`, `rom-fleet`, the fleet's units and install notes, Linux only).

Neither game family contains the server tools (task 191). The owner may delete published releases
later.

## Teams (owner, 2026-11-30)

"team chosen at start for regular, teams switchable mid-game in HD edition."
- **Every edition:** teams chosen at setup (task 195).
- **Every edition:** switching teams during a match (task 196): the owner made the gameplay
  features free later the same day, so every build shows the ask, answer and leave controls of
  the diplomacy panel. The rule is in every build, so matches stay shared.

## Licences, registration and expiry (not built yet)

- **Unlocking:** the download unlocks its edition (owner, 2026-11-30). Later, a one-time
  registration with an email confirmation will count the copies in circulation.
- **Tracing:** a unique ID can be stamped into each copy's licence file at download, so a leaked
  copy points back to its buyer. Device fingerprinting is not planned: it is fragile and
  invasive.
- **Expiry:** "i effing hate to block thinks". An expired yearly licence (BUSINESS) shows
  reminders from time to time; nothing is blocked.
- **Seats:** the CAFE and OP limits are still to be defined. The owner is weighing seats against
  fleets and servers ("1 fleet, 4-8 servers … or 16 fleets, 128 servers, 1024 seats").
