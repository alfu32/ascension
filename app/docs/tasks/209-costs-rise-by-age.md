# Task 209: Unit and research costs rise steeply from age to age

The owner, 2026-12-05 (verbatim): "i think the base prices for newly available units ( after age
upgrade) as well as price increase for research should be higher from one age to another ....
for instance spaceshipts should have a base price at least 10x higher than wha tit is right
now."

Data first: `app/db/seed.sql` (`cost` rows, and gather rates or deposit sizes if the economy
needs them). `rom-ai` only if computer players stall under the new prices, with the reason.

## Read first

- `AGENTS.md`, `app/docs/database.md`, `app/db/schema.sql` (`cost`, `tech`, `entity_type`,
  `prerequisite`, `modifier`, the game-setup options including research speed).
- `research/03-timeline.md` (ages), `research/05-computer-opponents.md`.
- The fight matrix and duel tests (`rom-ai`, `rom-cli` scenario tests): they read costs.

## Today (sum of all resources in `cost`, from the seed at 0.177.1)

| First age | Units: average cost | Research: average cost |
| --- | --- | --- |
| 0 Ancient | 48 | 400 |
| 3 Gunpowder | 165 | 572 |
| 6 Modern | 212 | 786 |
| 9 Fusion | 212 | 1382 |
| 10 Starfaring | 484 (spaceships 120–1000) | 665 |
| 12 Abundance | 934 (battleship 1700) | 2205 |

A Starfaring battleship costs about seven medieval knights; a modern tank costs barely more than
a gunpowder ship of the line.

The age advances cost 250 to 7500; Abundance, Galactic War and Federation have no cost.

## Change

- **Units cost more by the age they arrive in.** Multiply the cost of each unit (all its
  resources, and its `ramp`) by a factor from the age it first appears in:

  | First age | 0–1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 and later (spaceships and every space-era unit) |
  | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
  | Factor | 1 | 1.2 | 1.4 | 1.7 | 2 | 2.4 | 3 | 3.6 | 4.4 | 10 |

  - Spaceships end at least 10× today's prices (owner).
  - Round to tidy numbers (multiples of 5 or 10).
  - Keep the ratios between resources inside each unit.
- **Research costs rise the same way**, by the age the technology needs: the same factors on
  every technology, the age advances included.
  - Give Abundance, Galactic War and Federation advances a cost on the curve, unless the docs
    say they are free on purpose. In that case, report it and leave them.
  - The Federation project (20000 today) keeps its place as the most expensive research.
- **Buildings and their costs stay as they are.**
- **The economy follows.** Players must still be able to afford the new prices in a reasonable
  time:
  - Raise income per age (gather rates through `modifier` rows granted by the age advances,
    deposit sizes, trade and energy output) so that an age lasts at most about 1.5× as long as
    today.
  - Measure it with the playthrough and the computer-player tests.
  - Rule 2 applies: a new bonus is a `modifier` row, not code.
- **Computer players** still reach the space age and the ascension in the existing scenario
  tests. If they stall, fix the cause in data first, then in `rom-ai`, and report it.
- **The counter rule still holds:** the fight matrix stays answered (`unanswered=0`).
- **The rich-start scripts** in `app/docs/tasks/rich-start-*.txt`, which the launcher bundles,
  still grant enough to build a space fleet. Raise their grants if they no longer do.
- **The hashes change:** update the playthrough, ascension, duel and fight-matrix figures
  deliberately and report old and new values, with age-reach times before and after.

## Not in this task

- Ship sizes (task 208), building costs, the research-speed setting.

## Done when

- **Gate:** green, with the changed figures named.
- **Database:** loads with both lint views empty.
- **Tests:** a unit's cost is the old one times its age factor, for a sample unit from each of
  ages 0, 6 and 10; the space-age battleship costs at least 10× its old price.
- **Report:**
  - a before/after table like the one above, with the age-reach times of the playthrough;
  - the income changes, and why each was needed.

Issue #213.
