# Task 195: Teams chosen at setup (every edition)

The owner, 2026-11-30 (chat, verbatim): "team chosen at start for regular, teams switchable
mid-game in HD edition." The mid-game switch is task 196. See `app/docs/editions.md`.

## What exists

- The simulation already has teams (`player.team`):
  - vision is shared by a team (`rom-sim/src/vision.rs`);
  - victory and the ascension count teams (`ascension.rs`, `Outcome::Won { team }`);
  - captures speak of enemy teams.
- Setup puts every player on its own team (`rom-match/src/setup.rs`: "each on its own team").
- No form, lobby or command line lets anyone choose a team.
- The HUD's DIPLOMACY button is a placeholder.
- Task 192 adds `World::allied(a, b)` (same team) for cooperative building.

## What changes

1. **A team per seat at setup**, as a setup option. "None" means a team of one, the default and
   today's behaviour; otherwise teams 1–4.
   - It travels through the setup, the lobby (each player may pick their team in the lobby
     until the start; the host may lock teams), the protocol, the save, the report and
     `rom serve` / the admin page's new-match form (seats).
   - Check the save table's CHECKs and the save format.
2. **What a team means.** Check each rule against `player.team` and make it consistent:
   - **Not enemies.** Teammates do not attack each other: no target acquisition; attack orders
     on a teammate are refused. Task 184's `may_harm` has the "between players" logic to start
     from.
   - **Shared vision:** already there; confirm.
   - **Victory and defeat:** the team wins together, as built; confirm, and the end dialog and
     report show teams.
   - **Territory:** teammates' borders do not block each other's units. Building in a
     teammate's territory stays forbidden unless task 192's cooperative option is on.
   - **Computer players** respect teams: they don't attack teammates, and they may defend a
     teammate's city when it is in their reach. Keep that small; if it needs more, say so.
3. **The forms and the lobby.**
   - The launcher's Play and Host forms (simple and advanced): a team for each seat, the
     computers included.
   - The lobby shows the teams in colour bands.
   - The rankings panel and the end dialog group players by team.


## From task 192 (cooperative building)

- `World::allied(a, b)` (`rom-sim/src/vision.rs`) is the one place that decides alliance.
  `World::set_team_for_setup` and the script line `team <owner> <team>` exist for tests; use
  them, or replace them with the real setup path.
- Once teams exist, a computer player could place a building with no border rule (such as a
  wall) on an ally's land, and it would then belong to the ally. Check computer players' site
  choice with cooperative building on, and keep them to their own land unless that is clearly
  wanted.
- The free build refuses `--cooperative-building on` for a new match. The owner has since made
  every feature free (`docs/editions.md`), so this refusal can go.

## Crates

`rom-sim` (team checks), `rom-match` (setup), `rom-net` (lobby, protocol, admin form), `rom-save`,
`rom-ai` (no attacks on teammates), `rom-app` (forms, lobby, HUD). Starts after task 192, which
touches the same setup code.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests.
- **Hashes:** playthrough and ascension unchanged (with no teams chosen, everything is as
  today).
- **Determinism:** a two-against-two match run twice gives the same hash.
- **Tests:**
  - teammates never damage each other;
  - an attack order on a teammate is refused;
  - shared vision;
  - the team wins together;
  - a computer player does not attack its teammate;
  - teams survive a save and load;
  - the lobby carries a player's team choice.
- **Screenshots** `docs/img/195-*.png`, each opened with Read: the Play form with teams; a lobby
  with teams; rankings grouped by team.
- Report as AGENTS.md says.
