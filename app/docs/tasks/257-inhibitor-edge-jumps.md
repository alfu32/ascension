# Task 257: inhibited systems are entered and left at their edge; a clear notice with advice

Owner, 2026-12-22, issue #254, in chat after issue #253 (cancelled as task 256). Their ships could not leave
a system because an enemy who shared their planet had built a jump inhibitor there. Ships built
in a system have no arrival route, so the old rule ("leave only back the way you came") refused
every destination, and the refusal was a small event line that went unnoticed.

The owner's decision:

- drop the "back the way you came" rule;
- an enemy inhibitor's reach stays its whole star system, but jumps in and out of that system
  happen at its edge;
- an order to jump given to a ship inside the system makes the ship travel to the edge first,
  then jump;
- show "clearer and bigger" messages, "maybe a dialog with advice on what to do".

Owner, 2026-12-21: go ahead without waiting for approvals. Details below the owner did not name
are the orchestrator's choices.

## The new rule (rom-sim)

An enemy inhibitor (a complete, active `et_inhibitor` of a player at war with the ship's owner)
**holds** its star system for that ship. In a held system:

1. **No jump starts inside.** A ship sent to another system first flies at its normal in-system
   speed to the system's edge, then charges there and jumps along **any** route.
   - It flies to the edge point facing the route's next system (`World::system_edge(system,
     toward)`).
   - The order stays one order. The simulation runs the legs itself, so players and computer
     players give the same orders as today.
   - A ship already at the edge charges at once.
2. **No jump ends inside.** A jump into a held system always comes out at the edge facing where
   it came from, even when the player has explored that system. The ship then flies at in-system
   speed to the point it was sent to.
   - A voyage passing through a held system comes out at one edge, crosses the system at
     in-system speed to the edge facing its next system, charges there and jumps on.
3. **The charge penalty stays.** `charge_pct` (50) applies to every charge in a held system, at
   the edge too.
4. **The arrival strike stays, for the same ships as today.** A jump whose target point lies within
   `arrival_radius` (12 tiles) of the inhibitor's planet is struck once, where it comes out at the
   edge. A ship sent to the edge, or beside another planet, is spared.
5. **Destroying the inhibitor frees the system at once.** A ship on an edge leg that is no longer
   needed charges where it is.
6. **The old rule goes.** Remove the "back the way it came" refusal:
   - `jump_refused` and its callers in `space.rs`, `airlift.rs` and `wealth.rs`;
   - `SimError::HeldByInhibitor` and the order failure "inhibited".

   Freighters (`wealth.rs`) and airlifts (`airlift.rs`) take the same edge legs. Keep
   `arrived_from` only if something else still needs it.
7. Own and allied ships are never held. A player's own inhibitor never holds its own ships.

## The notice (rom-app)

- **When it appears.** The first time an order of `me` sends ships out of, into or through a
  system held against `me`, a dialog opens in the match HUD. It appears once per system and per
  inhibitor; a new inhibitor or another system shows it again.
- **What it says** (wording may be tightened, the content may not):
  - Title: "Enemy jump inhibitor".
  - Body: "Romans (2) hold the Sol system with a jump inhibitor on Sol III. Your ships cannot jump
    inside it: they fly to the edge of the system first (about 40 s here), charge 50 % longer, and
    come in at the edge too. Ships jumping in close to Sol III are struck for 1 000 hit points."
  - "What to do":
    - "Destroy the inhibitor: bombard it with cruisers or battleships, or land troops from a
      transport."
    - "Or jump to the edge or to another planet of the system, out of its strike."
- **Buttons:**
  - "Show the inhibitor": the camera flies there, as for an alert;
  - "Select ships to attack it": select the ships `me` has in that system, if any;
  - "OK".
- **The ship's card** on an edge leg: "Flying to the system edge to jump: 32 s". After arriving
  in a held system: "Flying in from the edge: 20 s".
- **The event line** gains a short line each time the edge rule applies to an order:
  "Ships flying to the edge of Sol to jump (enemy inhibitor)". No dialog after the first.
- **The star-map hover** over a held system replaces the old "only back the way it came" text with
  the new rule in one line, plus the strike line as now.
- **The faint ring** at the system's rim stays: that is now where jumps happen.
- Follow the in-match dialogs already there (find the ascension or end-of-match dialog in
  rom-app and draw this one the same way). Add a `hud` script command that opens it, so a picture
  can be taken.

## Read first

- `AGENTS.md`: hard rules (determinism, integers only in rom-sim, data not names, one way in).
- `app/docs/world-model.md`, "Routes, jumps and inhibitors (task 70)", the jump-from-anywhere rule
  of task 111 and the inhibitor item.
- `app/docs/tasks/256-inhibitor-jump-radius.md`, for context only. It was cancelled: do not build
  its radius.
- rom-sim:
  - `jumps.rs`: `inhibition`, `jump_refused`, `arrived_from`, `arrival_blow`, `jump_charge_ticks`,
    `jump_inhibitors`;
  - `space.rs`: `system_edge`, the travel order and its legs (around lines 470–500 and 725–750),
    and the arrival placement (around line 897–935);
  - `airlift.rs`, `wealth.rs`, `curfew.rs`, `lib.rs` (`SimError::HeldByInhibitor`);
  - the tests that use inhibitors (`airlift_space_tests.rs` and any `*tests.rs` that grep finds).
- rom-ai, `fleet.rs` (around line 661), which plans around enemy inhibitors. Change it only if a
  test shows the computer players stuck or wasting ships.
- rom-app: `space_view.rs`, `selection.rs`, `alert_view.rs` and the existing in-match dialogs.
- rom-render: `space.rs` and `scene/space.rs` (the held-system ring).

## Schema and data

- No schema change is expected: `et_inhibitor.reach = 'system'` already means the whole system.
- Update the comments on `et_inhibitor` in `app/db/schema.sql` to the new rule.
- If a data value must change, change `app/db/content/generate.py` and regenerate `seed.sql` (never
  edit `seed.sql` by hand), and keep the lint views empty.
- Bump the save format if voyage state changes.

## Tests

- rom-sim scenario tests:
  - **The owner's case.** Two players share a planet, and B builds an inhibitor there. A's ships,
    built in that system, are ordered to another system. They fly to the edge, charge 50 % longer,
    and jump. They used to be refused.
  - Any route out of a held system works, not only the way back.
  - A jump into a held system aimed beside a far planet comes out at the edge, is not struck, and
    flies in.
  - A jump aimed beside the inhibitor's planet comes out at the edge, is struck (as today), and
    flies in.
  - A voyage through a held system crosses it edge to edge and goes on.
  - Destroying the inhibitor mid-leg makes the ship charge where it is.
  - Own and allied ships are unaffected.
  - Freighters and airlifts through a held system still complete.
- A determinism test that runs a scenario with these legs twice and compares state hashes.
- rom-app tests for the notice:
  - the text;
  - it appears once per system and inhibitor;
  - the buttons' targets.
- Baselines: report the playthrough hash, the duel (20–0 at mean_tick ≈ 37 419 before) and the
  fight matrix (301, 0 unanswered). A change is expected only where inhibitors take part; explain
  any move.

## Pictures

Take them through the game's own window (`--screenshot`) and save them in
`app/docs/img/257-*.png`. Check each by eye.

- the notice dialog;
- ships flying to the edge, with the card line;
- ships coming in from the edge of a held system;
- the star-map hover.

The task 70 and 111 scripts (`app/docs/tasks/70-*-script.txt`, `111-*-script.txt`) reach an
inhibitor state.

## Docs

- `app/docs/world-model.md`: rewrite the "Jump inhibitors" item for the new rule (task 257,
  2026-12-22; say the "back the way it came" rule was dropped and why).
- `app/docs/hud.md`: the notice.
- `app/docs/database.md`: the `et_inhibitor` wording.

## Gate

- Run the full release gate from `app/` with `CARGO_INCREMENTAL=0` and `CARGO_BUILD_JOBS=4`.
- No other gate may run on the shared build folder at the same time.
- Run the database check from `AGENTS.md`.

## Scope

- rom-sim with its tests, rom-app and rom-render for the notice, the card text and the hover.
- rom-save if the format moves.
- rom-ai only as said above.
- Commit on the task branch; do not push or merge.

## Amendment (owner, 2026-12-22, same day): the field grows with upgrades

The owner: "maybe the inhibitor should have upgrades ... first planet, then close orbit then
system, with radiuses clearly displayed".

This replaces "an enemy inhibitor's reach stays its whole star system" above. Everything else in
the card stays, with **"the edge" read as "the boundary of the held field"**.

1. **The field.** Each inhibitor holds a circle around its planet: its **field radius**. Enemy
   ships may not start or end a jump inside the field.
   - Leaving: a ship inside flies out to the boundary, at the point facing the route's next
     system, then charges and jumps.
   - Arriving: a jump aimed inside the field comes out at the boundary, on the side facing where
     the ship came from, and the ship flies in.
   - A ship outside every field charges where it stands, as anywhere.
   - When the radius reaches past the system's rim, the boundary is the system's edge, and the
     rule is exactly the card's.
   - Several inhibitors in one system: the ship must be outside all their fields.
2. **Three tiers.**
   - **Planet** (as built, starfaring age, the age key `expansion`): the planet and its orbit.
     The radius just covers the orbit where ships hold over the planet; measure it and choose a
     round value.
   - **Close orbit**: 12 tiles, the planet's orbit and its moons (today's `arrival_radius`). Comes
     with the research **Orbital Inhibition Field**, age `abundance`, at the inhibitor building.
   - **Whole system**: comes with the research **System Inhibition Field**, age `galactic`, at the
     inhibitor building. Its radius is a value larger than any system's rim, so the boundary is
     the edge.
   - Costs: in the range of the spaceport's route research of the same age (see
     `ROUTE_RESEARCH` in `generate.py`). The tier-2 research is the prerequisite of tier 3.
3. **Data, not names.**
   - The radius is a stat of the inhibitor (for example `field_radius`, milli-tiles).
   - The base value goes in a new column `et_inhibitor.field_radius`; this card allows that
     schema change.
   - The two researches raise it through `modifier` rows (AGENTS.md rule 2). No code branches on
     a tech key.
   - Read it with `effective_stat`, so an inhibitor gains the tier as soon as its owner completes
     the research.
4. **The strike and the charge penalty.**
   - The arrival strike keeps its own `arrival_radius` (12 tiles) and its rule: it hits a jump
     aimed within 12 tiles of the planet, where the ship comes out.
   - The charge penalty applies to every enemy charge in a system that holds an enemy inhibitor,
     at the boundary too (as today).
5. **The radius clearly displayed.**
   - In the system view, each inhibitor's field is a ring at its radius around its planet. A
     whole-system field is the existing ring at the rim.
   - The ring has the owner's colour, is faint, and gets a short label on hover: "Jump inhibitor
     field (Romans): close orbit, 12 tiles".
   - Draw it for the owner, for allies, and for any player who has explored the ground where the
     inhibitor stands (the same knowledge rule rom-ai's `fleet.rs` uses).
   - Show it in the planet view too when zoomed out far enough to see the orbit.
   - The star-map hover and the notice name the tier and the radius: "…hold a 12-tile field
     around Sol III (close orbit)…".
   - The inhibitor's selection card shows its tier and radius, and the next research that widens
     it.
6. **Tests, in addition to the card's.**
   - Each tier's radius and the research that raises it.
   - A ship just outside a planet-tier field charges where it stands.
   - The owner's shared-planet case at every tier.
   - The modifier takes effect on existing inhibitors when the research completes.
7. **Pictures, in addition.** The three field rings: planet, close orbit and system, each in the
   system view. Also the inhibitor's card showing its tier.
8. **Docs.**
   - `world-model.md` and `database.md` describe the tiers.
   - Add the two techs to the technology list in the docs, wherever the spaceport techs are
     listed.
9. **Each tier with its age (owner, same day).** Each research is enabled by the age advance:
   Wider Orbit Inhibition Field only from the abundance age, Solar Inhibition Field only in the
   galactic age and after the wider orbit (the usual age prerequisite); a test shows neither can
   be researched in the age before its own.
10. **Names (owner, same day).** The tiers are **planetary**, **wider orbit** and **solar**
    wherever players read them ("Jump inhibitor field (Romans): wider orbit, 12 tiles"); the
    researches are **Wider Orbit Inhibition Field** (`tech.wider_orbit_inhibition`) and **Solar
    Inhibition Field** (`tech.solar_inhibition`), replacing the names above.
