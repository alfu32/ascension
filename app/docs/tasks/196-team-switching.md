# Task 196: Switching teams during a match

**Owner, 2026-11-30 (later the same day): free for everyone.** Every build shows the ask and
leave controls; read "HD only" below as "every build".

The owner, 2026-11-30 (chat, verbatim): "team chosen at start for regular, teams switchable
mid-game in HD edition." After task 195 (teams at setup). See `app/docs/editions.md`.

## The rule (every build, so matches stay shared)

- **Asking to join.** A player asks to join another team: an order `RequestTeam(team)`.
  - The request shows to that team's members (human or computer).
  - **The first member to accept** (an order `AcceptTeam(player)`) brings them in.
  - **Computer players** accept a request from a player who is not at war with them (no fight
    between them in the last 5 minutes), and refuse otherwise. Keep it simple and say what you
    chose.
- **Leaving** is an order `LeaveTeam`. It takes effect at once, and the player becomes a team of
  one.
- **Joining or leaving** stops attacks in progress between the new teammates. Former teammates
  become enemies only after a grace time of 60 s (in game time). That grace time is a constant
  in rules data, not code.
- **A request expires** after 2 minutes of game time.
- **Everything is a journalled order:** determinism, replays and saves.
- **The match setup can forbid switching** (an option, default allowed). A free host sees it,
  since the rule is in every build.

## The controls (HD only)

- **The HUD's DIPLOMACY panel** (today a placeholder) lists the teams. It shows "ask to join"
  next to each, "leave my team", and incoming requests with accept and decline.
- **Only with the `hd` feature.** A free build shows requests made to its team, and its human
  players can accept or decline them, so shared matches work both ways. It cannot ask or leave.
  Make sure that is fair, and say so if you see a problem.

## Crates

`rom-sim` (orders, rule), `rom-match`, `rom-net`, `rom-save`, `rom-ai` (accepting), `rom-app`
(the panel, behind `hd` for asking and leaving), the rules data for the grace time. After task
195.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests. The free build
  (`--no-default-features` plus base features) has no ask or leave controls.
- **Hashes:** playthrough and ascension unchanged.
- **Determinism:** a match where a player switches team mid-way replays to the same hash, and
  survives a save and load.
- **Tests:**
  - request, accept, join;
  - request expiry;
  - leave, and the grace time before old teammates can fight;
  - a computer player's answer;
  - the setup option forbidding switches.
- **Screenshot** `docs/img/196-*.png` of the DIPLOMACY panel with a request, opened with Read.
- Report as AGENTS.md says.
