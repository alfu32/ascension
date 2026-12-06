# Task 216: The last three advances cost, and each gives a strong bonus

Owner, 2026-12-06 (chat, following issue #217 and task 214): "the age advances 12–14 should cost
too, and what's the motivation to advance?" The advances into the Age of Abundance (key
`age.abundance`, ordinal 12), the Age of Galactic War (`age.galactic`, 13) and the Galactic
Federation (`age.federation`, 14) cost nothing (content.md, task 209), and ages 13 and 14 give
little besides the Ascension. The owner chose: price them on the curve, and give each advance a
strong lasting bonus. A decisive unit (task 217) and Federation powers (task 218) follow.

Data only (`app/db/content/generate.py` → seed); no simulation code unless a modifier stat is
missing (then stop and report).

## Read first

- `AGENTS.md`, `app/docs/database.md` (costs, modifiers, stats), `app/docs/content.md` (ages,
  the advance prices, the free advances into 12–14), `app/docs/tasks/209-*.md` and
  `214-late-economy.md` (age factors, the library factor, half price from the Abundance
  research, the measurements section "The late economy (task 214)" in `database.md`).

## Change

1. **Prices.** `tech.age.abundance`, `tech.age.galactic`, `tech.age.federation` cost food and
   knowledge, continuing the curve of the earlier advances (Spacefaring 16 500, Starfaring 27 500,
   about ×1.65 an age): about 45 000, 75 000 and 120 000 of each. The half price of the Abundance
   research applies to the last two as to everything. Tune so that the playthrough still reaches
   the Galactic Federation and the ascension scenario still ascends; report the final figures.
2. **Strong age bonuses** as modifier rows on the advances themselves (owner's example):
   - Age of Galactic War: +25 % to all income.
   - Galactic Federation: +25 % research speed, and every unit's armour +2.
   - Age of Abundance keeps its half price; add nothing there unless the numbers show it lags.
   Use existing stats; say which. Each bonus is shown in the advance's tooltip as the others are.
3. Update `content.md` (prices, bonuses, the end of free advances) and `ages.toml` texts if they
   mention free advances.

## Done when

- **Gate** green; database lint empty; `generate.py --check` fresh. Hashes change (old → new);
  duel table and fight matrix re-run (no unanswered strengths).
- **Report:** the three prices, the time from reaching each of ages 11–13 to the next advance
  (seeds 1–3, against 0.184.0 or the 214 release), and when the computer players advance.
- **Tests:** a player without the price cannot advance into age 12, 13 or 14; the bonuses apply
  after the advance (scenario twice, equal hashes).
- **Screenshot** (game window only): the age-13 advance tooltip with its price and bonus.

Issue #219 (owner in chat). Starts after task 215 (both change the seed).
