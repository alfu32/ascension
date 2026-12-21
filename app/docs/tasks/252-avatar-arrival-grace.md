# Task 252: an avatar's arrival grace and stronger avatars

Owner, issue #251 (2026-12-21): "if another ascended player is already there and aware of their
environment, and the new player that ascends lands on that planet, they might get killed very
fast because it will take some time for them to realize where they are … Maybe to have a
cooldown period of a grace period in which they cannot be attacked. I don't know, like 5 game
minutes or something like this. We could also give them those units that represent the player,
give them more hit points. … we need to adapt that first and foremost."

Owner, 2026-12-21: go ahead without waiting for approvals. The choices below are the
orchestrator's and are written into `app/docs/ascended-play.md` by this task.

Task 253 (the journey to the galactic centre and the avatar marker, rom-app and rom-render) runs
beside this one. It will show the grace from the render snapshot field this task adds.

## Read first

- `AGENTS.md`: hard rules. Determinism, data not names, orders only, units of measure, and the
  generated seed.
- `app/docs/ascended-play.md`, section 1: the avatar, healing and elimination.
- `app/crates/rom-sim/src/avatars.rs`: `apply_path` (the avatar is made), `avatar_spawn`,
  `may_wound`, `heal_avatars`. Also `avatars_tests.rs`.
- How damage reaches an entity in rom-sim (search for `may_wound`), and how game constants
  are read (`self.rules.constant("ascended.avatar_heal_pct")`).
- `app/db/content/generate.py`, near `ascended.avatar_heal_pct`. **`app/db/seed.sql` is
  generated**: change `generate.py` and regenerate (`app/docs/database.md`). Never edit
  `seed.sql` by hand.

## Change (rom-sim, plus two game constants in generate.py and the regenerated seed)

1. **Arrival grace.** A new avatar cannot be harmed for `ascended.avatar_grace_ticks` = 6000
   ticks (5 game minutes) from the tick it appears.
   - `may_wound` refuses any attack on an avatar in its grace.
   - The grace ends early, at once and for good, when the protected avatar itself starts an
     attack on another avatar. Otherwise a protected avatar could strike without risk.
   - Keep the tick the grace ends on the avatar's entry in the ascended state, so saves keep it
     and it stays deterministic.
   - Add a public read for the renderer: the ticks of grace left for an entity, 0 when none.
   - Descending and ascending again starts a new avatar with a new grace.
2. **Stronger avatars.** An avatar's maximum hit points are its frozen type stats times
   `ascended.avatar_hp_pct` = 300 %, set when it appears, and it starts full.
   - The heal of 2 % of its hit points per second scales with the new maximum.
   - Use whatever the sim already offers for a per-entity maximum. If an avatar's maximum
     cannot differ from its type's without a schema change, stop and report it (hard rule 5).
3. **Spawn away from danger.** `avatar_spawn` already picks the candidate farthest from the
   other avatars; keep that.
4. **Docs.** Update `app/docs/ascended-play.md` section 1 with the grace (its length, the early
   end, that it is saved) and the hit points.

## Tests

- **Grace:**
  - an avatar in its grace takes no damage from another avatar;
  - one tick after the grace ends it does;
  - a protected avatar that attacks loses its grace at once.
- **Hit points:** a new avatar's maximum is 3× its type's, and the heal per second scales with
  it.
- **Save:** the grace survives a save and load: save during the grace, load, and it ends on the
  same tick.
- **Determinism:** extend the avatar scenario test that runs twice and compares state hashes.
- **Gate (from `app/`):**
  - the full release gate: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets
    --locked -- -D warnings`, `cargo test --workspace --locked`;
  - the database check in `AGENTS.md`, with both lint views empty.
- The playthrough hash and the duel and fight-matrix baselines may move only if an avatar takes
  part in them. Report the old and new numbers.

## Scope

rom-sim, `app/db/content/generate.py` with the regenerated `app/db/seed.sql`, and the doc. No
rendering, no rom-ai change. The computer player keeps its avatar near its post, which still
works.
