# Task 217: A decisive unit in the Age of Galactic War

Owner, 2026-12-06 (chat): the Age of Galactic War (key `age.galactic`, ordinal 13) gives no new
unit, so there is little reason to reach it. The owner chose "a decisive unit in age 13": a
capital ship of that age and a matching ground unit.

Content in data (`app/db/content/generate.py` → seed, models in `app/db/models/`); simulation code
only where a mechanic does not exist yet (say which), driven by components, tags and modifiers,
never by key. Computer players learn to build them from data.

## Read first

- `AGENTS.md`, `CLAUDE.md` (counter rule), `app/docs/database.md`, `app/docs/content.md` (space
  ships by age after task 214: survey ship and corvette in Spacefaring, frigate and cruiser in
  Starfaring, battleship in Abundance; shock marines in Abundance), `app/docs/unit-series.md`,
  `app/docs/models-in-meshcraft.md`, `app/docs/world-model.md` (orbit, bombardment from orbit).
- The fight matrix and duel commands in the release gate; the counter-rule memory: every unit
  that outranges and beats its target type needs a countermeasure effective now or one upgrade
  away.

## Change

- **Capital ship (working name: dreadnought):** trained at the space-capable building that trains
  the battleship, in the Age of Galactic War, expensive (metal, energy, wealth) and slow to
  build, at most a few per player (a population or count cap from data). It bombards a wide area
  of the surface from orbit (larger radius than the battleship's) and is strong against other
  ships. Name it in ordinary military vocabulary; say the name chosen.
- **Ground unit:** a heavy assault unit of the same age (e.g. powered-armour infantry or a heavy
  assault vehicle; no names taken from fiction), trained where shock marines are, a
  clear step up from them.
- **Counters:** each new unit has a countermeasure effective in the same age or one upgrade away
  (for the ship, e.g. a torpedo or boarding answer, or the battleship line upgraded; for the
  ground unit, an anti-armour answer). The fight matrix must show no unanswered strength.
- Models for both in `app/db/models/` in the art direction of that age.
- `content.md` and `unit-series.md` updated.

## Done when

- **Gate** green; database lint empty; `generate.py --check` fresh. Hashes change (old → new);
  duel table and fight matrix re-run (0 unanswered).
- **Tests** (scenario twice, equal hashes): each unit is trained only in its age; the ship's
  bombardment hits the wider area; the caps hold.
- **Computer players** build them in that age (report when, in an AI match reaching age 13).
- **Screenshots** (game window only): the capital ship in orbit bombarding; the ground unit
  beside shock marines.

Issue #220 (owner in chat). Starts after task 216 (both change the seed).
