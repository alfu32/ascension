# Task 214: Food keeps pace in the late ages, research costs climb steeper, the nuclear reactor has its time

Owner, issue #217 (2026-12-05), three economy items:

1. **Food is capped too low in later ages.** In the last ages energy gathering reaches
   thousands, even ten thousand, while food stays capped around 600. More upgrades are welcome.
2. **Library research costs should climb even more steeply** with each age than task 209 made
   them ("slightly bigger" per-age coefficient).
3. **The nuclear reactor is skipped.** The owner always seems to go straight to fusion: the
   nuclear reactor needs the Automation age and Computing (`tech.science.8`), the fusion plant
   the Fusion age (one age later) and Machine Learning, so the reactor lives for one age at
   most.

Data first: `app/db/content/generate.py` (regenerate the seed; `generate.py --check` fresh),
seed and model rows. Code only in `rom-ai` if the computer players need to learn something new
(from data, never by key). No schema change without stopping to report it.

4. **Space ship order** (owner, chat 2026-12-06, answering issue #217 item 6 and a follow-up):
   survey ships come first, then corvettes, then frigates. Note the age keys are shifted
   against their names: key `age.starfaring` is shown as the Spacefaring age (ordinal 10, travel
   opens), key `age.expansion` as the Starfaring age (11). The Fusion age keeps only the view of
   the home star system (CLAUDE.md, task 138).

5. **Automated colonies come too late; nothing becomes free** (owner, chat 2026-12-06): the
   automated colony (`bld.auto_colony`, research `tech.auto_colonies`, task 73) arrives in the Age
   of Abundance, when the Abundance research makes everything cost nothing, so there is no reason
   to build one. Automated colonies move to the Spacefaring age (key `age.starfaring`). Zero cost
   "takes away the incentive to build": the Abundance research no longer makes everything free;
   it gives a large discount instead, half price (`cost.all` × 50 % rather than × 0).

## Read first

- `AGENTS.md`; `app/docs/database.md` (modifiers, income caps, how content is generated);
  `app/docs/tasks/209-costs-rise-by-age.md` and its STATUS row (the age factors, the income
  steps, `View::modified_income`); `app/docs/content.md`.
- The food chain: which buildings and units gather food, the caps on them (commerce cap, gather
  rates, slots, modifiers) and which upgrades raise them, age by age.

## Change

1. **Food:** find what holds food near 600 in the late ages while energy reaches thousands, and
   give food a ladder of later upgrades and income steps (modifier rows) so that late-age food
   income stays in proportion to what the late ages cost in food. Report per age, for a
   computer player in the playthrough: food, metal and energy income before and after.
2. **Research costs:** raise the per-age factor for library researches (not units or
   buildings) so it climbs about a quarter more steeply than now (for instance the research
   factor = the unit factor ^ 1.25: 4.4 → about 6.4 in the Fusion age, 10 → about 18 in the
   space ages). Report the table. Keep every advance reachable: the computer players must still
   reach the last ages in the playthrough and duels.
3. **Nuclear reactor:** make it available earlier, so it has a life before fusion: from the
   Freedom age (`age.information`, ordinal 7; owner correction 2026-12-06, was the Modern age),
   behind that age's science research, with its output, costs and upkeep scaled to that age; the
   fusion plant stays where it is and stays better. Check the computer players build it. Energy
   has no use that early: card 215 (a space centre launching satellites and probes that spend
   energy) gives it one, so no energy sinks here. Check that `res.energy` is a usable resource
   (shown in the HUD, storable) from the Freedom age once a reactor produces it; if it only
   becomes a resource later, make it available from the Freedom age in data and report how.

4. **Space ships:** in the Spacefaring age (key `age.starfaring`) the survey ship is available
   on reaching the age (today it needs the Starfaring age) and the corvette behind one research
   of that age; in the Starfaring age (key `age.expansion`) the space frigate (today in the Fusion
   age) on reaching the age and the space cruiser behind one research of that age. The battleship
   stays in the Age of Abundance. Move their upgrades, models and any research that leads to them
   with them; check nothing in the Fusion age needed the frigate (counter rule: every unit that
   outranges and beats its target type needs a countermeasure now or one upgrade away; the fight
   matrix must stay without unanswered strengths). Computer players still build space fleets.

5. **Automated colony and the end of free costs:**
   - `tech.auto_colonies` and `bld.auto_colony` require the Spacefaring age (key
     `age.starfaring`) instead of the Age of Abundance; the research is priced for that age (task
     209 factors and the steeper research factor of item 2); the colony and site prices stay as
     task 73 set them unless they make no sense in that age (say so). The automated research lab
     follows the research as now. The rom-ai colony governor works from that age; report the tick
     and age of the first automated colony in the playthrough.
   - The Abundance research's `cost.all` modifier becomes half price instead of zero. Find
     everything that relied on free costs in the last ages (the ascension project, the computer
     players' late-game spending, scripts, tests, `content.md`) and make it work at half price;
     the playthrough must still reach the Galactic Federation and the ascension scenario must
     still ascend. The free age advances into ages 12–14 (content.md, task 209) are a separate
     rule: leave them as they are and say so.

## Done when

- **Gate:** green; database lint empty; `generate.py --check` fresh. Hashes change (old →
  new); duel table and fight matrix re-run (no unanswered strengths).
- **Measures:** per-age income table (food, metal, energy) before/after; research factor table;
  mean age duration of the computer players before/after (no age more than 1.5× slower than at
  0.182.0 on average); the age the computer players first build a nuclear reactor.
- **Screenshot** (game window only): the build menu in the Freedom age with the nuclear reactor.

Issue #217 (items 4, 5, 6 and 7) and the owner's follow-ups in chat.
