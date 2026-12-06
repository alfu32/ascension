# Task 218: Powers of the Galactic Federation

Owner, 2026-12-06 (chat): the Galactic Federation (key `age.federation`, ordinal 14, the last age)
gives only the Ascension project. The owner chose "Federation powers in 14": abilities that open
only there, for example a planetary shield over every own planet, and annexing a neutral or
weakened planet by influence.

Mechanics in `rom-sim` (deterministic, by orders only, driven by data), content in data, HUD
buttons in `rom-app` if a power needs one, drawing in `rom-render` if it shows. Say which crates
you touch; keep each power a component or modifier, never a key branch.

## Read first

- `AGENTS.md` (hard rules 1–5), `app/docs/database.md`, `app/docs/content.md`,
  `app/docs/world-model.md` (planets, systems, claiming resource planets by a starship beside
  them, the Ascension), task 157 (city shields: Missile, Laser, Energy Shield) and the shield
  emitter / shield gate buildings, task 130 (Total Network), `research/05-computer-opponents.md`.

## Change

Propose and implement two powers, priced so they matter but do not end a match by themselves;
put the proposal (numbers) at the top of the report:

1. **Planetary shield:** a project or building of the Federation age that shields every own
   planet: bombardment from orbit and landings against an own planet are reduced or stopped for
   a time, then a long recharge. Reuse the city-shield mechanic (task 157) where possible.
2. **Annexation by influence:** a power that takes over a neutral planet or one held by a
   weakened player (define "weakened" from data: e.g. few cities left there, no units in
   orbit), over time, at a price in wealth and knowledge, interrupted if the owner brings
   forces. Orders only; the computer players can use and resist it.

Computer players use both from data. A player who has ascended keeps them as before.

## Done when

- **Gate** green; database lint empty; `generate.py --check` fresh. Hashes change (old → new);
  duel and fight matrix re-run.
- **Tests** (scenario twice, equal hashes): the shield blocks a bombardment and a landing while up,
  then recharges; an annexation completes when uncontested and stops when contested; only
  Federation-age players can use them.
- **Screenshots** (game window only): a shielded planet under bombardment; an annexation in
  progress.

Issue #221 (owner in chat). Starts after task 217.
