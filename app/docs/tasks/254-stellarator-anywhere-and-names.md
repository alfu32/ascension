# Task 254: stellarators on any habitable planet, at any time, with readable names (simulation)

Owner, issue #252 (2026-12-21), verbatim:
"Let's drop the requirement that stellarators can be dropped only on planets that the ascended
player had terraformed. The player can drop them anytime on any inhabitable planet.
Also the ascended player will have in the adressbook all the addresses of stellarators they have
dropped/created.
The stellarator addresses have to have readable names (solar system - planet code). That name
will also be clearly displayed above the gate the same way we display city names."

Owner, 2026-12-21: go ahead without waiting for approvals. The choices below are the
orchestrator's.
- Only the good places stellarators. This is a CLAUDE.md decision and stays.
- "Anytime" means no cooldown.

Task 255, after task 253 merges, shows the names in the HUD and above the gate (rom-app and
rom-render). This task is the simulation part only.

## Read first

- `AGENTS.md`: hard rules (determinism, data not names, orders only, the generated seed).
- `app/docs/ascended-play.md`, section 4 (the stellarator, "As built").
- `app/crates/rom-sim/src/stellarator.rs`: `stellarator_site`, `place_stellarator`, the address
  book, the addresses. Also `stellarator_tests.rs`.
- `placement_turned` and what it checks for a player (territory, explored ground, fog, building
  rules), and how planets get their display names. The minimap shows "Planet Asellus Australis
  I": find where that name comes from.
- `app/db/content/generate.py`, near `ascended.stellarator_cooldown`. `seed.sql` is generated,
  so never edit it by hand.

## Change (rom-sim, generate.py with the regenerated seed, the doc)

1. **Any habitable planet.**
   - The owner could only place stellarators on planets they had terraformed. Find what blocks
     placement elsewhere today: the site check, `placement_turned`'s rules for the placing
     player (territory, explored or visible ground, the player having no presence on that
     planet), or anything else.
   - The only rules left are:
     - an ascended player of the good;
     - a habitable planet, or a body brought to life;
     - never Empyrean, never a system's plane;
     - open, passable land clear of buildings.
   - Any player's planet counts, home worlds included, and so does unexplored ground. A test
     places one on a habitable planet the player never touched and never terraformed.
   - If the block turns out to be in rom-app (the palette or the ghost), say exactly where in
     the report and leave it for task 255.
2. **Anytime.** Set `ascended.stellarator_cooldown` to 0 and keep the mechanism. A test places
   two in a row.
3. **The placer's address book.** Placing a stellarator puts its address in the placing
   player's book at once, with or without the survey. Saved and hashed like the book today.
4. **Readable names.**
   - Every stellarator gets a name made of its planet's display name, the system's name plus
     the planet's numeral, the one the minimap shows. Example: "Asellus Australis I".
   - A second or later stellarator on the same planet gets " 2", " 3" and so on, in the order
     they were placed. The number is fixed at placement and stays when an earlier one goes.
   - For a body brought to life, use that body's display name.
   - Give a public read for the renderer: the name of a stellarator, and the names of the
     stellarators at an address, for the book.
   - Deterministic and saved. If a new save column is needed, bump the save format in rom-save
     the way task 252 did (format 41 → 42), and note it in `app/docs/database.md`.
5. **Docs.** Update `app/docs/ascended-play.md` section 4: placing, cooldown 0, the book and
   the names.

## Tests

- **Placing:** on an untouched, never-terraformed habitable planet; twice in a row; never on
  Empyrean.
- **The book:** a placed stellarator's address is in the placer's book.
- **Names:** two on one planet are "X I" and "X I 2"; the name survives a save and load.
- **Determinism:** extend the stellarator scenario test that runs twice and compares hashes.
- **Gate (from `app/`):** the full release gate, plus the database check in `AGENTS.md`.

## Scope

rom-sim, rom-save if a column is needed, `generate.py` with the regenerated seed, and the docs.
No rom-app, rom-render or rom-ai change: task 253 is working in rom-app and rom-render.
