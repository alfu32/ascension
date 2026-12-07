# Task 227: No enemy-territory attrition; drones reach a city across

Owner, issue #229 (2026-12-07): "Eliminate enemy territory attrition." and "Drones of the drone
operators have a larger range, around one city diameter range." Owner's answer in chat: about
32 tiles (a city's building area across).

`rom-sim` (`src/attrition.rs` and its callers), data (`app/db/content/generate.py` → seed),
`rom-app` only if a HUD text mentions attrition, docs.

## Read first

`AGENTS.md`; `app/docs/database.md` (attrition: `combat.attrition_per_period`,
`combat.attrition_floor_hp`, `attrition_taken`/`attrition_dealt` stats, `et_supply`, the
measurements that tuned attrition); `app/docs/content.md` (towers' attrition upgrades, supply
carts); `rom-sim/src/attrition.rs`; `generate.py` `drone_operator`, `DRONE_CLOUD` (leash 7000 +
strike 1000 today), task 120's card; `app/docs/tasks/71-*.md` and the memory of the counter rule
in `database.md` (every unit that outranges and beats its target needs a counter now or one
upgrade away; the fight matrix shows 0 unanswered).

## Change

1. **Attrition removed:** units in enemy territory take no attrition damage. Remove the
   mechanism (code, constants, the `attrition_taken`/`attrition_dealt` stats and their
   modifiers such as the towers' upgrades) cleanly rather than setting it to zero; say what each
   removed modifier gave and whether anything replaces it (towers keep their other upgrades).
   Supply carts keep repairing vehicles; their attrition relief goes. Update every text that
   mentions attrition (tooltips, docs).
2. **Drone reach about 32 tiles:** the operator's drones strike up to about 32 tiles from it
   (`leash + strike_range`), the operator's sight follows (it must see what it strikes, or rely on
   allied sight: say which), the drone speed keeps a strike's flight time reasonable (say the
   numbers). The drones stay vulnerable to anti-air and the operator stays fragile; run the fight
   matrix and keep 0 unanswered; if the operator now outranges everything in its age, name its
   counter (anti-air, counter-drone, artillery, aircraft) with numbers.
3. Computer players: check they still use operators sensibly at the new range.

## Done when

- Gate green; database lint empty; `generate.py --check` fresh; hashes old → new; playthrough
  reaches the Federation; ascension ascends; duel table and fight matrix re-run (0 unanswered).
- Tests: a unit standing in enemy territory loses no hit points over a minute (scenario twice,
  equal hashes); a drone operator strikes a target 30 tiles away and not one 34 tiles away.
- Screenshot (game window only): an operator's drones striking a target about a city across.

Issue #229 (part). After task 223 (shared rom-sim and data).
