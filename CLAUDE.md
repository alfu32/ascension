# CLAUDE.md

Guidance for Claude Code in this repository.

@AGENTS.md

`AGENTS.md` holds the project rules shared with every implementer. The rest
of this file is about how the orchestrating session runs the work.

## Status

Implementation follows `app/docs/implementation-plan.md`, phase by phase.
The current state of every task is in `app/docs/tasks/STATUS.md`.

## Decisions already made (do not reopen without the owner)

- The game is titled **Ascension**, subtitle **Rise of Man**. The repository
  folder and crate prefix (`rom-`) keep their names.
- The HUD mock-ups and icon sheets in `app/docs/img/` are look-and-feel
  references only. The layout and chrome are approved; the HUD is authored
  as vector artwork and rasterised by the game (`app/docs/hud.md`). No fantasy subjects.
- **World model (2026-11-13): round planets and star systems** —
  `app/docs/world-model.md`. Planets are cube-sphere surfaces of integer tiles
  (circumference ≈ 150 buildings, 50 % land); star systems hold habitable
  planets and resource bodies; the camera zooms continuously from surface to
  star map once a player reaches the space age, and is bound to the home
  planet before that. Each race's home planet is in its own system.
  Owner, 2026-11-23 (task 138): the view of the player's own star system
  opens one age sooner, in the Fusion age (view only; travel and the star map
  as before).
- Resource planets are claimed by keeping a starship beside them; planetary
  terrains host buildings and ground battles.
- Identity ladder: historical nation (ages 0–7) → continental bloc (8–9) →
  united humanity (10+).
- A player picks a race before the match and keeps it. By default races start
  on separate home worlds with equivalent technology and meet only in space;
  a setup option (owner, 2026-11-18, task 89) can instead put players of
  different races together on the same planet, in any map style.
- Ages are counted from 0 when the owner names them (ordinal; the HUD shows
  ordinal + 1). Age 14, the Galactic Federation (owner, 2026-11-26, task 164),
  is the last age; age 13 is the Age of Galactic War (renamed from Galactic
  Empires). A player who has researched everything at the
  library may ascend (task 76, decided 2026-11-17); a player must complete
  the ascension before being defeated. Travel between galaxies is parked.
- **Ascended play (owner, 2026-12-09, tasks 232–236, `app/docs/ascended-play.md`):** the
  planet around the black hole has geography and climate; an ascended player chooses good or
  evil and one land unit type as its avatar there; only ascended beings harm ascended beings,
  and a player whose avatar dies is defeated. The good terraforms, then creates planet bodies,
  then stars (5 each; 5 stars win); the evil destroys cities, planets, star systems (5 each,
  everything on the target lost, home worlds included; 5 systems win). An ascended win ends the
  match. Descending stays. The good places stellarators (instant travel, any player may use
  them).
- A match with human players ends when no human is left in it (every human
  defeated; ascended humans still count), with an end dialog and a match
  report; when only humans are left they may keep playing. Matches without
  humans never end this way (owner, 2026-11-21, task 117).
- **Open worlds (owner, 2026-12-31, tasks 260–263):** an open-world network match starts at
  once and never ends (only the operator stops it; an ascended win is announced, the world goes
  on). A free slot holds nothing until a person takes it; start sites are planned before play.
  An away player's domain is idle unless they opted in to the server-side adviser. A defeated
  player is ejected and the slot is reset for the next person. Admission is open and listed in
  the launcher (no keys; seat tokens, per-address limits, kick and ban, optional password); up
  to 64 slots if the measurements allow.
- The directional light that represents the sun orbits the planet orb by
  default (day and night for everyone); night stays playable. Presentation
  only for now. Say it this way: the star does not orbit the planet.
- Simulation fixed at 20 ticks per game second; game speed is a user setting.
- SQLite is the authoring and save format; the tick loop never runs SQL.
- In-match HUD is drawn by raylib; all other screens are GPUI.
- **Editions (owner, 2026-11-30, final that day):** the game download is complete (`rom`,
  `rom serve`, Run a server and every gameplay feature, cooperative building, assisted affairs
  and team switching included); only the fleet (`rom-fleet`) is sold and it is not in the
  downloads; a future HD edition brings improved graphics from the private repository
  (`app/docs/editions.md`).
- **HD edition (owner, 2026-12-04):** built as a separate HD program in the private repository
  `alfu32/ascension-hd` on top of this repository's crates (pinned to a release tag): better
  models and textures, effects (moving tracers, energy bolts), weather and fog, recorded sound.
  This repository gains only hooks whose defaults keep the community edition (the free download)
  unchanged (task 199). Direct control of a unit (first person, aircraft and spaceships too) is
  gameplay and free in every edition (task 200): a thin layer that turns keys and mouse into the
  existing orders, built first and released with priority.
- **Climate in the standard game (owner, 2026-12-06):** one periodic climate function per planet
  (seasonal energy balance, rain bands, snow, vegetation, moving weather; a pure function of
  planet and tick, its fixed parts baked once per planet) is in this repository. The standard
  game draws seasonal snow, the vegetation tone and the cloud layer with its shadows at every
  zoom; the HD edition adds falling rain and snow, storms and lightning, mist and fog, volumetric
  clouds and sound on top of it. Presentation only: the climate never affects gameplay.
- **Licence (owner, 2026-11-28):** the free version is "all rights reserved" (`LICENSE`).
  People may download it from the official channels and play it, host it free of charge and show
  it in videos and streams. Redistribution, modification, reuse and commercial use need the
  author's written agreement. The licence applies from the version after 0.158.0; earlier
  versions keep the terms they were published with (not named in public texts, owner
  2026-11-28). This repository stays public. The commercial Steam edition (better models, rendering, effects and
  sound) keeps its premium content in a separate private repository; that content never enters
  this one.

## Orchestration

The main session plans, writes task cards, reviews and merges. It delegates
implementation.

| Work | Who |
| --- | --- |
| Task cards, schema changes, review, release gate, merge | main session |
| Well-specified implementation tasks | Sonnet agent |
| Hard tasks: raylib-in-GPUI bridge, pathfinding and avoidance, computer-player military manager, shadow and material shaders | Opus agent |
| Mechanical work: seed data entry, repetitive structs, doc updates | Haiku agent |
| Extra implementer on well-specified tasks; second reviewer on merged work | Codex CLI |

Rules:

1. Every delegated task gets a card in the template from the implementation
   plan. An agent starts with no context: name the exact docs, tables and
   files it must read.
2. One git worktree per task, under `../rise-of-man-worktrees/<task>`. Parallel
   tasks must not share a crate. Task cards live in `app/docs/tasks/`; the
   ledger `app/docs/tasks/STATUS.md` is updated at every state change and
   describes what to do when an implementer hits a usage limit.
3. Stage files by name when committing (`git add <paths>`), never `git add -A`:
   the owner drops files into the tree and they must not be published unseen.
4. Review the diff and the gate output, not the agent's summary. A task is
   done only when the release gate passes in its worktree.
5. A task that fails review twice on one model is escalated, not retried a
   third time.
6. Never relax a hard rule to make a task pass. If the schema is missing
   something, change the schema deliberately (lint views empty, seed loads)
   and note it in `app/docs/database.md`.

### Codex CLI

Installed as `codex` (non-interactive: `codex exec`). It reads `AGENTS.md`.

```sh
# implement a task in a worktree; prompt is the task card
codex exec -m gpt-6.1-sol -c model_reasoning_effort=high \
  -C <worktree> -s workspace-write -c sandbox_workspace_write.network_access=true \
  --add-dir <repo>/.git -o <result-file> - < <task-card>
# second opinion on a branch
codex exec review
```

- Model: `gpt-6.1-sol` at high reasoning effort (owner's choice), passed per run.
- Network access lets `cargo` fetch crates.
- Codex cannot commit from a worktree (the shared `.git` stays read-only in its
  sandbox even with `--add-dir`). Tell it not to commit; the orchestrator
  commits after review.
- Pass sandbox and approval options per run; do not edit `~/.codex/config.toml`.
- It bills the owner's OpenAI account and sends prompts and file contents
  there. Use it for the purposes in the table above, not for anything
  containing secrets.
- Only its final message and the diff are visible, so review its output
  more strictly than a Claude agent's.

## Reference material on this machine

- Sibling project `../meshcraft` is the working example for the raylib 6 +
  GPUI bridge (`apps/desktop/src/gpui_app.rs`), sun and shadow map
  (`gpui_lighting.rs`, `assets/shaders/`), procedural materials and
  shader-defined vegetation, and the GPUI code editor. Port from it rather
  than re-deriving.
- The reference games are installed locally; their paths are in the session
  memory, not in this repository.

## Before publishing a version

Release gate green, database loads with empty lint views, name scan clean:

```sh
grep -rniE "<reference game names>" . --include='*.md' --include='*.sql' --include='*.rs' --include='*.toml'
```

Bump `version` by the semantic-versioning rule in `AGENTS.md` (minor for features, patch for
fixes only), commit, tag without a `v` prefix, push branch and tag.

Release notes (owner, issue #153, 2026-11-24): once the Release workflow has published
the release, put a short changelog of what players will notice and one or two screenshots
from the task's `app/docs/img/` at the top of its notes (`gh release edit <version>
--notes-file`), keeping the workflow's download text below. Link the pictures from the tag
(`https://raw.githubusercontent.com/alfu32/ascension/<version>/app/docs/img/<file>.png`), not
as release assets.

Standing instruction from the owner: **always commit, tag and push** finished,
verified work to `main` without asking. This covers ordinary forward commits
only — never force pushes, history rewrites or tag deletion.
