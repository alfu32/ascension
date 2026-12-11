# Task 241: The movie's computer players spread their cities

Owner, chat 2026-12-11 (verbatim): "another problem is cities being cramed toghther : 1. is hard
for the viewer to 'read' the city limits 2. with shields on there's efectively a blue mist over
the entire image that makes it difficult to read whats underneath .... its because the shields
are big and they are superimposed accumulating more and more blue mist effect ... cities have to
be spread more". Issue #241. The drawing side (shields as one layer, readable city limits) is
task 242.

## Owner's correction (chat 2026-12-11, verbatim)

"you misread the task : ... i meant in the movies ... rules of the game should not be affected,
only the agents that are building the movie have to take care that the cities are more spread out
to prevent shields overlapping too much."

So the game's rules stay as they are (`city.spacing` 20 tiles, the border radius, every hash, the
duel, the fight matrix). Only the computer players that play the movie (the autopilot) choose city
sites further apart.

## Why they are crammed

A new city may stand 20 tiles from another while a city's area reaches 16 to 24 tiles, and a
city's Energy Shield covers its area: neighbouring cities and their domes overlap by 12 to 28
tiles, so the city limits do not read and the overlapping domes pile up into a blue mist.

## Change (`rom-ai` only)

1. A brain option, `city_spacing: Option<i64>` (milli-tiles): `None` (default) is today's
   behaviour; `Some(d)` keeps every city, automated colony or expansion site the brain chooses at
   least `d` from every existing or queued city, falling back to the rules' spacing when nothing
   qualifies (never stalls). Suggested movie value about 52 tiles (two grown areas of 24 plus a
   gap). Documented in `app/docs/computer-player.md`.
2. Tests: with the option, no two of that player's cities closer than `d` (unless it fell back),
   run twice with equal hashes; without it, existing scenario hashes unchanged.
3. Task 240 wires `--autopilot-city-spacing` in `rom-app` and the movie script after this merges.

## Done when

Gate green; playthrough `7c7079042bfc68f4` / ascension `e7f7de3744724ddf`, duel and fight matrix
unchanged; the smallest city distance and cities per player with and without the option on the
movie's settings (Many Worlds, together, seed 5, `balanced:easiest` vs `builder:easiest`,
`--research-speed 500`).
