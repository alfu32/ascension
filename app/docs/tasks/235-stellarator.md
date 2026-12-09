# Task 235: The stellarator: instant travel between places on planets

Owner, chat 2026-12-09: the good ascended places rings on planets that let units travel
instantly; any player may use them; each has the address book of all the others; big enough
for every unit except spacecraft; the dialing ring holds the link at most two revolutions; the
receiving ring becomes active, cannot dial out, and only the dialing ring breaks the link. The
owner named it a **stellarator** (a knotted conduit that twists space-time; travel takes no
time); dialing lights the knot's sections one after another; an open link lenses the space
inside the knot with a shimmer like water. Design: `app/docs/ascended-play.md`, section 4.

Crates: `rom-sim` (the building's state: links, timers, travel), `rom-models`/model file (the
stellarator model: a twisted knot on a ring base), `rom-render` (dial lights, lensing and
shimmer shader, address-book panel), `rom-app` (orders), seed (`bld.stellarator`, its model
file, constants, order kinds).

## Read first

`AGENTS.md`; `app/docs/ascended-play.md`; `app/docs/models-in-meshcraft.md` and an existing
model file; `research/02-rendering-ui-stack.md` (shaders; Intel SIMD16 note in `terrain.fs`
history); `app/docs/hd-seams.md`; task 232 and 233's merged code.

## Change

1. `bld.stellarator`: neutral, placed by the good ascended (cooldown
   `ascended.stellarator_cooldown`) on open land of any planet with a surface; footprint the
   smallest square whose opening clears the largest land or air unit (measure and say).
2. Address book: every other stellarator by planet and place. Dial: both idle → link owned by
   the dialing player; receiving side active, cannot dial; only the dialing side (its player or
   the time limit, `stellarator.link_days` × `world.day_ticks`) closes it.
3. Travel: units ordered into the dialing stellarator come out at the receiving one at the next
   tick on free tiles; one way (dialing → receiving); spacecraft refused; no pathfinding through
   stellarators in this task.
4. Look: the twisted conduit; dialing lights its sections in sequence; an open link lenses the
   space inside the knot with a water-like shimmer, on both ends. A hook for the HD edition
   (`hd-seams.md`).
5. State hashed and saved.

## Done when

Gate green; scenario run twice with equal hashes (place two, dial, travel, refused cases, the
time limit, closing); screenshots (game window only): a stellarator idle, dialing (sections
lit part way), an open link with the lensing, units arriving; bench with an open link in view.

Owner, chat 2026-12-09; issue #235. After task 234.
