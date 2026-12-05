# Task 213: Landed orbital fighters and bombers take off when ordered to move

Owner, issue #217 (2026-12-05): orbital fighters and bombers are either in orbit or on the
ground; on the ground they can be ordered to move, and they do, sliding over the soil "like
earthworms". This is incoherent.

Crates: `rom-sim` (orders, movement, flight) and, if the drawing needs it, `rom-render`. Rules
only if the card's change needs a data flag that does not exist (then stop and report).

## Read first

- `AGENTS.md`; `app/docs/tasks/123-aircraft-fly-land-take-off.md` (jets: land, take off,
  `et_movement.takeoff_ticks`, landing reach), and the cards that added orbital craft and their
  orbit/landing (search the tasks folder and STATUS for `orbital_fighter`, `orbital_bomber`,
  `lift-off`, `orbit`).
- `rom-sim`: where a move order is applied to a landed flyer (`transport.rs`, flight and
  movement code), and how a landed jet answers a move order today.
- The rules rows of `unit.orbital_fighter` and `unit.orbital_bomber` (movement class, flight
  and orbit data).

## Change

- A landed flyer (any unit whose movement data says it flies or orbits; never by key) given a
  move order on the ground does not crawl over the soil: it takes off first and flies to the
  target, the way a landed jet does (check what jets do and make both coherent). Arrived, it
  behaves as a flyer of its kind does after a move (hover, circle, or stay in orbit above).
- If a flyer must be able to shift a short way on the ground (to clear a pad), keep that only
  for a short taxi distance, and say so; otherwise no ground movement for landed flyers at all.
- Attack and patrol orders on a landed flyer follow the same rule.
- The computer players' orders to landed craft keep working (they send the same orders).

## Done when

- **Gate:** green. The hashes may change (say old → new); the duel table and fight matrix are
  re-run and reported.
- **Tests:** scenarios run twice with equal hashes: a landed orbital fighter ordered to a point
  takes off and arrives flying; a landed orbital bomber ordered to attack takes off first; a
  landed jet behaves the same way; no landed flyer's position changes along the ground except
  through take-off.
- **Screenshot** (game window only): a landed orbital fighter ordered to move, a few seconds
  later, in the air.

Issue #217 (item 1).
