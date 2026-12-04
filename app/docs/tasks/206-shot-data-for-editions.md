# Task 206: More shot data for the render extension

A follow-up to task 199 (`app/docs/hd-seams.md`). The HD program's first effects found that the
`shots` hook lacks some facts about each shot. Every default here keeps the community edition
unchanged: pixel-identical, as task 199 proved with `ROM_STILL_CLOCK`.

Crates: `rom-render` (`ShotView`, `ShotFlight`), `rom-app` (filling them from the snapshot),
and the schema and seed for one presentation column.

## What to add

1. **Rounds and tracers per weapon.**
   - Automatic and single-shot weapons cannot be told apart today: machine gunners and
     musketeers both fire one shot every 30 ticks, and `et_weapon` says nothing about bursts.
   - Add a presentation column to `et_weapon`: `rounds_per_shot` (default 1; the visible rounds
     drawn for one simulated shot) and `tracer_every` (default 0 = every round looks the same).
     Fill them for automatic weapons in the seed (machine guns, assault rifles, autocannons and
     the like).
   - The simulation ignores both. They are drawing data, documented as such in
     `app/docs/database.md`, and the lint views stay empty.
   - Carry both on `ShotView` and `ShotFlight`. The community renderer draws exactly what it
     draws today: it may ignore them.
2. **What the shot hits.** On `ShotFlight`, the kind of thing struck: ground (with its terrain
   or tile kind), water, building, vehicle, soldier, shield or air. It comes from the target the
   simulation already resolved, and is `None` when not known.
3. **The ground under an impact.** The ground height and tile kind at the impact point, also
   for shots at units, so an effect can leave a mark on the ground under a struck unit.
4. **The shooter's player colour.** The owner's colour as the HUD draws it (`[u8; 3]`).
5. **A settings hook for editions.** An `Edition` can declare a few boolean or choice settings
   (for example "Bloom: on/off"). The launcher's settings screen shows them, saves them with the
   other settings, and hands them to the render extension's factory. The community edition
   declares none, so its settings screen is unchanged.

## Proof

- **Pictures:** before and after, battle, city and system, with `ROM_STILL_CLOCK`, the same
  seed and the same script: 0 differing pixels.
- **Hashes:** the playthrough, ascension and duel values are unchanged.
- **The settings screen** of the community edition is unchanged.
- **Tests:**
  - the seed's automatic weapons carry `rounds_per_shot` > 1;
  - `ShotFlight` reports the hit kind for a shot at a unit, a building and the ground;
  - an edition setting reaches the factory.
- **Docs:** `app/docs/hd-seams.md` documents every new field and the settings hook.

Queued after 205; it touches `rom-render`, like tasks 203 and 204.
