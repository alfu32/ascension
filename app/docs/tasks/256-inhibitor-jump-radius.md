# Task 256: inhibitors forbid jumps only near their planet; impulse flight across the radius

Owner, issue #253 (2026-12-22): "in the presence of inhibitors spaceships can still travel to
other stars but at a much slower rate, the explanation is that the inhibitor has an action radius
outside which jumps can be made, the rest of the voyage having to be done at a slower (impulse)
speed".

Owner, 2026-12-21: go ahead without waiting for approvals. The choices below are the
orchestrator's; the issue is told so.

## Today (task 70, 104, 111; `app/docs/world-model.md`, "Routes, jumps and inhibitors")

An enemy inhibitor holds every enemy ship anywhere in its star system: it may leave only back
along the route it arrived by, and its charge takes half as long again (`charge_pct` 50). An enemy
ship that jumps in within 12 tiles of the inhibitor's planet (`arrival_radius`) takes a fixed
1 000 hit points, once.

## The new rule

1. **The jump radius.** Each inhibitor has an action radius around its planet
   (`et_inhibitor.jump_radius`, milli-tiles). An enemy ship (not own, not allied) may not charge
   or jump inside that radius. It may not come out of a jump inside it either.
2. **Leaving.** An enemy ship inside the radius that is sent to another system first flies at its
   normal in-system speed ("impulse") straight out to the radius boundary. It then charges there
   and jumps along **any** route. The rule "back only the way it came" is removed.
   - A ship outside the radius charges where it stands, as anywhere.
   - The charge penalty (`charge_pct`) stays, for every enemy ship in the system, as now.
3. **Arriving.** A jump whose end point lies inside an enemy inhibitor's radius ends at the
   boundary, on the line from the boundary towards the point it was sent to. The ship then flies
   the rest at impulse speed.
   - The arrival blow (`arrival_damage`) keeps its rule. It strikes a ship whose jump was aimed
     within `arrival_radius` of the inhibitor's planet. That ship is struck where it comes out,
     at the boundary.
   - A ship that jumps to the system's edge or beside another planet is spared, as now.
4. **The voyage does this by itself.** The order stays one order: "go to that point in that
   system". The simulation splits the voyage into these legs: impulse out, charge, jump(s),
   impulse in. Players and computer players send the same orders as today, and rom-ai needs no
   change. Several inhibitors in one system: the union of their radii.
5. **The size of the radius.** Pick `jump_radius` so that, for a frigate leaving from the orbit
   of the inhibitor's planet, the impulse leg out takes about 45 game seconds. It must never
   reach past the system's rim. Report the value and the measured times for a corvette, a frigate
   and a battleship. It is a data constant in `app/db/content/generate.py` (the seed is
   generated: edit `generate.py`, regenerate `seed.sql`, never edit `seed.sql` by hand).
   `arrival_radius` stays 12 tiles.
6. **What players see.**
   - The faint boundary that is now drawn at the rim of a held system is drawn at the jump radius
     instead, in the system view.
   - The star-map mark stays.
   - The hover over the held system says "Enemy jump inhibitor: no jumps within N tiles of
     <planet>; ships fly out at impulse speed", plus the strike line as now.
   - A ship's card on an impulse leg says "Impulse to the jump boundary: 32 s", or "Impulse to
     <target>: 20 s" after arrival.
   - The message that today refuses a route ("only back the way it came") goes away.

## Read first

- `AGENTS.md`: hard rules (determinism, data not names, one way in, the shared schema).
- `app/docs/world-model.md`, "Routes, jumps and inhibitors (task 70)" and the jump-from-anywhere
  rule of task 111.
- `app/docs/database.md`, "Routes and jumps" and `et_inhibitor`.
- `app/db/schema.sql`, `et_inhibitor` (line ~532). `app/db/content/generate.py` (around
  `INHIBITOR_*`, line ~999 and ~1047).
- rom-sim:
  - `jumps.rs` (`inhibition`, `arrival_blow`, `unreachable_reason`, `jump_inhibitors`);
  - `space.rs` and the voyage and charge code it calls;
  - `airlift.rs` and `airlift_space_tests.rs`, which use inhibitors;
  - `curfew.rs`, `wealth.rs` and `world.rs` (their inhibitor references).
- rom-rules: where `et_inhibitor` is loaded.
- rom-render and rom-app: where the held-system boundary, the hover text and the ship's charge
  card are drawn (search for `inhibit`).

## Schema (this card allows it)

- Add `jump_radius INTEGER NOT NULL DEFAULT 0 CHECK (jump_radius >= 0)` to `et_inhibitor`. Its
  comment: no enemy jump starts or ends within this distance of the inhibitor's planet.
- Update the `reach` comment: the system still bounds the charge penalty.
- Load it in rom-rules.
- Bump the save format if the voyage state changes.
- Keep the lint views empty and the seed loading. Note the change in `app/docs/database.md`.

## Tests

- rom-sim scenario tests:
  - an enemy frigate beside the inhibitor's planet, sent to a system other than the one it came
    from, flies out to the boundary, charges, jumps and arrives (it used to be refused);
  - the time it takes is longer than without the inhibitor by about the impulse leg;
  - a fleet sent to a point beside the inhibitor's planet comes out at the boundary, is struck
    (the blow as before), and flies in;
  - a fleet sent to the system's edge is not struck and not moved;
  - own and allied ships are unaffected;
  - destroying the inhibitor mid-leg frees the ship to charge at once.
- A determinism test that runs a scenario with these legs twice and compares state hashes.
- Update the existing tests that expect the "back only the way it came" refusal.
- Baselines must not move except where inhibitors are involved. Report the playthrough hash, the
  duel (20–0 at mean_tick ≈ 37 419 before) and the fight matrix (301, 0 unanswered). If one
  moves, explain why.

## Pictures

Take them through the game's own window (the `--screenshot` path), saved in
`app/docs/img/256-*.png`:

- the boundary ring at the jump radius in the system view;
- a ship flying out at impulse with its card;
- the hover text.

The task 70 and 111 scripts (`app/docs/tasks/70-*-script.txt`, `111-*-script.txt`) reach an
inhibitor state.

## Docs

- `app/docs/world-model.md`: rewrite the "Jump inhibitors" item for the new rule (keep the
  history line: task 256, issue #253).
- `app/docs/database.md`: `et_inhibitor.jump_radius`.

## Gate

- Run the full release gate from `app/` (fmt, clippy -D warnings, test --workspace --locked), with
  `CARGO_INCREMENTAL=0` and `CARGO_BUILD_JOBS=4`.
- No other gate runs on the shared build folder at the same time.
- Run the database check from `AGENTS.md`.

## Scope

- rom-sim, rom-rules, the schema and `generate.py`/`seed.sql`, with their tests.
- rom-save if the format moves.
- rom-render and rom-app only for the boundary ring, the hover and the card text.
- No rom-ai change unless a test shows the computer players stuck. Report it if so.
- Commit on the task branch; do not push or merge.
