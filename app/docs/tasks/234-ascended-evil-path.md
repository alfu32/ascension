# Task 234: The evil path: destroy cities, planets, star systems, win

Owner, chat 2026-12-09: the evil ascended cannot terraform; it destroys cities, then planets,
then stars, each with a long cooldown; 5 cities unlock planetary destruction, 5 planets solar
destruction, 5 systems destroyed win the game. Owner's answers: everything on the target is
lost, home worlds included; the win ends the match for everyone. Design:
`app/docs/ascended-play.md`, section 3.

Crates: `rom-sim` (powers, counters, cooldowns, removal of a city / body / system and all on
it, defeat checks, the end reason), `rom-render` and `rom-app` (power buttons and targeting,
destruction effects: a city's ruins, a planet's debris ring, a star going out; counters in the
HUD). Schema and seed: constants and order kinds.

## Read first

`AGENTS.md`; `app/docs/ascended-play.md`; `app/docs/ascension.md`; `rom-sim` capture, defeat
and victory code; resource-body claims and ships in transit; task 232 and 233's merged code
(the end reason `AscendedVictory`).

## Change

1. Destroy a city of a non-allied player: buildings to ruins, units in the city's area die.
   Cooldown `ascended.destroy_city_cooldown`; `ascended.evil_city_n` opens planets.
2. Destroy a planet or resource body (never Empyrean): cities, units, buildings, ships in orbit,
   claims lost; the body leaves its system (a fading debris ring). Cooldown
   `ascended.destroy_planet_cooldown`; `ascended.evil_planet_n` opens systems.
3. Destroy a star system (never the galactic centre): every body and ship in it lost, routes
   closed. Cooldown `ascended.destroy_star_cooldown`; `ascended.evil_star_n` →
   `AscendedVictory`.
4. Players left with nothing go through the ordinary defeat checks; the match-end rules apply.
5. Every player is told when a power is used (event line, star-map trace).
6. Deterministic, saved, re-bake only what is touched; a planet with the camera on it moves the
   camera away cleanly.

## Done when

Gate green; scenario run twice with equal hashes (destroy 5 cities, a planet with a player's
last city → defeat, a system, the win); save and load mid-path; screenshots (game window only):
a destroyed city, a planet's debris ring, a system going dark on the star map.

Owner, chat 2026-12-09; issue #234. After task 233.
