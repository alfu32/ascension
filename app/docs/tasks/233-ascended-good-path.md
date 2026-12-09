# Task 233: The good path: terraform, create planet bodies, create stars, win

Owner, chat 2026-12-09: the good ascended terraforms planet bodies; 5 terraformed unlock planet
creation; 5 more created and terraformed unlock star creation; 5 star systems created win the
game, and the match ends for everyone. Design: `app/docs/ascended-play.md`, section 2.

Crates: `rom-sim` (powers, counters, cooldowns, new bodies and systems, the end reason),
`rom-mapgen` only for shared generation helpers the new body or star reuses, `rom-render` and
`rom-app` (power buttons and targeting on the system view and star map, counters in the HUD),
`rom-match`/`rom-app` report (new end reason). Schema and seed: constants and order kinds.

## Read first

`AGENTS.md`; `app/docs/ascended-play.md`; `app/docs/bringing-life.md`; `app/docs/ascension.md`
("How a match ends"); task 59 (jump network, routes) and `app/docs/world-model.md`; task 232's
merged code.

## Change

1. Terraforming (bring life + paint) is for the good only; a body brought to life counts.
   `ascended.good_terraform_n` (or every body of a map with fewer) opens planet creation.
2. Create a planet body on a free orbit of any system except the galactic centre: a dormant
   barren surface (`life_n`), drawn and selectable like other bodies. Created bodies later
   brought to life count; `ascended.good_create_n` opens star creation.
3. Create a star at a point of the star map clear of other systems by the map's spacing: a new
   system, star kind from the seed and tick, joined to its nearest systems by the map's route
   rule. No planets.
4. Cooldowns `ascended.create_body_cooldown`, `ascended.create_star_cooldown`; counters and
   cooldowns shown to the player; every player told by an event line.
5. `ascended.good_star_n` stars created → `EndReason::AscendedVictory { player }`: end dialog,
   report, keep playing as today.
6. Hard rule 9 as extended by the owner: edits by orders, deterministic, saved, re-bake only
   what they touch.

## Done when

Gate green; scenario run twice with equal hashes (terraform, unlock, create a body, a star,
the win); save and load mid-path; screenshots (game window only): a created planet in a system,
a created star on the star map with its routes, the end dialog of an ascended victory.

Owner, chat 2026-12-09; issue #233. After task 232.
