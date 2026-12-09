# Task 232: The ascended planet has a surface; avatars, side choice, elimination

Owner, chat 2026-12-09: the planet around the black hole has geography and climate. An
ascended player picks one unit type as its avatar there, the avatars fight each other in god
view and first person, the planet heals them, and a player whose avatar is killed is
eliminated. "Ascended beings can only be killed by other ascended beings." On ascending the
player chooses good or evil. The whole design is in `app/docs/ascended-play.md`, sections 1 and
"Hard rules"; this card does section 1.

Crates: `rom-mapgen` (Empyrean's surface), `rom-sim` (avatar, healing, elimination, side,
orders), `rom-render` and `rom-app` (the ascension dialog, Empyrean drawn as a planet, the
avatar under direct control), `rom-ai` only as far as a computer player must choose a side and
an avatar to keep ascending (a simple rule; task 236 does the rest). Schema and seed: the new
`game_constant` rows and anything the side, avatar or order kinds need, with both lint views
empty (`app/docs/database.md`).

## Read first

`AGENTS.md`; `app/docs/ascended-play.md`; `app/docs/ascension.md` (task 76: ascending,
celestial home, descending, how a match ends); `app/docs/bringing-life.md` (dormant surfaces);
`app/docs/world-model.md`; `app/docs/climate-model.md`; `app/docs/direct-control.md`;
`rom-mapgen` `add_celestial_home`; `rom-sim` `ascension.rs`, `victory.rs`; `rom-save` (format,
`docs/database.md` "How a match ends").

## Change

1. Empyrean becomes a planet with a surface made before play (land, seas, relief, biomes, no
   deposits), the size of a small habitable planet; the climate draws it. Its system stays
   unreachable by anything material.
2. The ascension dialog: choose good or evil and one avatar unit type among the land units the
   faction could train at that moment (no aircraft, ships, spacecraft; by unit class and tags,
   never keys). Stats frozen with the player's modifiers at ascension.
3. The avatar stands on Empyrean at a spawn point spread from the others; it takes damage only
   from other avatars; healing `ascended.avatar_heal_pct` per game second; allies' avatars do
   not fight. God view and direct control (first person) work on Empyrean.
4. Avatar killed → the player is defeated (tally: tick and killer). An ascended player is no
   longer "never defeated"; the match-end rules stay.
5. Descending removes the avatar and ends side and counters; a later ascension chooses again.
6. State hashed and saved (save format bump), snapshot fields for the HUD; the diplomacy tab
   shows each ascended player's side.

## Done when

Gate green; playthrough hash and ascension hash recorded (they change if the playthrough
ascends: say why); a scenario run twice with equal hashes (two ascended players, avatars fight,
one dies and is defeated; healing; a material unit cannot harm an avatar); screenshots (game
window only): the ascension dialog, Empyrean from orbit and at ground level with two avatars,
an avatar in first person.

Owner, chat 2026-12-09; issue #232. First of 232–236 (all share rom-sim: one after another).
