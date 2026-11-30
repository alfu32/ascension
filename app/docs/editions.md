# Editions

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
- **HD:** switching teams during a match (task 196). The rule is in every build, so matches stay
  shared, and only HD shows the controls.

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
