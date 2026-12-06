# Task 215: A space centre in the Freedom age launches satellites and probes

Owner, 2026-12-06 (chat, following issue #217): nuclear power plants come from the Freedom age
(task 214), but energy has no use that early "unless we allow a spaceport (space centre?) that
builds satellites and space probes". The owner chose all four launches below.

Content in data (`app/db/content/generate.py` → seed, models); simulation code in `rom-sim`
only where a mechanic does not exist yet (orbiting a planet, revealing a band of the surface),
driven by component rows, tags and modifiers, never by key. Computer players (`rom-ai`) learn to
use it from data. The renderer draws satellites in orbit if it does not already draw orbiting
units (reuse task 201's space drawing or the orbital craft).

## Read first

- `AGENTS.md` (hard rules 1–5, counter rule in CLAUDE.md is not affected: satellites do not
  fight), `app/docs/database.md` (components, modifiers, how to add a building and a unit),
  `app/docs/content.md`, `app/docs/world-model.md` (orbit, home planet, the star-system view that
  opens in the Fusion age, CLAUDE.md task 138).
- Cards and STATUS rows of the orbital fighters and bombers, orbit and landing (search
  `orbital`), task 201 (space drawing), task 214 (the nuclear reactor and energy from the
  Freedom age).

## Change

- **The space centre** (`bld.space_centre`), a building of the Freedom age, behind that age's
  research, one per player (or a small number; say which), costing metal and wealth, with an
  energy upkeep while it works. It launches four kinds of satellite as units; each launch costs
  energy (the main sink) and metal, and takes time.
- **Observation satellite:** orbits the home planet on a fixed inclined path, revealing a band of
  the surface below it as it passes (fog of war lifted along the band while it is over it), for
  a limited life (say a few game minutes), then decays.
- **Communication satellite:** while in orbit, a lasting bonus through modifier rows (for example
  research speed and commerce income, a few percent each), at most a small number at once
  (stacking capped).
- **Navigation satellite:** while in orbit, units on the home planet move and aim slightly better
  (small speed and accuracy modifiers), at most one or two count.
- **Space probe:** leaves the planet and explores the home star system: reveals its bodies and
  their resources (stored, shown when the system view opens in the Fusion age), and shortens the
  research toward space travel a little (a modifier on the Spacefaring advance or its science).
  One or a few per player. It does not open travel before the Spacefaring age.
- Satellites do not fight and cannot be targeted by ground weapons; leave anti-satellite weapons
  for later (say so in the report).
- Every number lives in rows; report the table (costs, times, lives, bonuses).
- Models for the space centre (launch pad, gantry, tower, era of the Freedom age) and for the
  satellites (small bodies with panels and dishes) in `app/db/models/`, as the other models.

## Done when

- **Gate:** green; database lint empty; `generate.py --check` fresh. Hashes change (old → new);
  duel table and fight matrix re-run (no unanswered strengths).
- **Tests** (scenarios twice, equal hashes): a space centre launches each satellite; the
  observation satellite reveals a band and stops when it decays; communication and navigation
  bonuses apply while in orbit and are capped; a probe reveals the home system's bodies; the
  energy is spent.
- **Computer players** build a space centre in the Freedom age when they have energy, and launch
  at least the communication satellite (report the tick in the playthrough).
- **Screenshots** (game window only): the space centre with a launch; a satellite in orbit over
  the home planet; the band revealed by an observation satellite; the system view in the Fusion
  age showing bodies a probe found.

Issue #218 (follow-up of #217, owner in chat).
