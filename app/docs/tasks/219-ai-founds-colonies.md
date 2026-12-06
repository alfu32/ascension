# Task 219: Computer players found automated colonies

Found in task 214 (0.185.0): no computer player founded an automated colony in 260 000 ticks of
AI matches, at 0.183.0 or after. The research is chosen (it is ranked high since task 214), but
the colony wish (score 520) always loses to the crowded town's other wishes. Automated colonies
now come in the Spacefaring age (key `age.starfaring`), so they should be part of the computer
players' late game.

`rom-ai` only (plus its tests). Driven by data (colony components, `et_colony_site`), never by key.

## Read first

- `AGENTS.md`, `app/docs/computer-player.md`, `research/05-computer-opponents.md`,
  `app/docs/tasks/73-automated-colonies.md` (the colony, its governor, the caps 5/5/5), task 214's
  report in `app/docs/database.md` ("The late economy (task 214)") and its rom-ai test
  `a_brain_researches_the_colony_in_its_age_and_founds_one`.

## Change

- Find why the colony wish loses (scores, placement, the crowded-town logic, a missing site) and
  make computer players found automated colonies once researched, as a planned step of their
  economy, up to a sensible number by difficulty (say the numbers), without starving their
  military or their way to the next age.

## Done when

- **Gate** green. Playthrough, duel and fight matrix re-run (old → new); the duel must stay
  20-0 for `balanced:moderate` against `balanced:easiest`.
- **Report:** in AI matches reaching the Spacefaring age (seeds 1–3), the tick and age of each
  player's first automated colony and how many each holds at the end.
- **Tests** (scenario twice, equal hashes): a brain in a crowded town in the Spacefaring age with
  the research founds a colony.

Issue #222. Starts after task 215 (both change rom-ai).
