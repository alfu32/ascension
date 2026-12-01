# Task 193: Computer-assisted civilian and defense affairs

**Owner, 2026-11-30 (later the same day): free for everyone.** Keep it behind the `hd` cargo
feature, which is on by default and in every release build; nothing is hidden from free players.

The owner, GitHub issue #195 ("Cooperative", 2026-11-30, verbatim): "And let's add computer
systems for civilian affairs, which means developing the economy and buildings, and defense
affairs, both toggleable separately and during the game for each player. … These features are
premium and should only be active in the premium version."

Owner, 2026-11-30: matches can be shared. A player with the assistant may play with free players.
See `app/docs/editions.md`.

## Since this card was written

Task 198 (0.173.0) built `--autopilot <profile:difficulty>` (`crates/rom-app/src/autopilot.rs`):
a `rom_ai::Brain` running for this machine's own seat, giving its orders through the person's
order sink, optionally driving the HUD (`hud_driver`) and the camera (`camera_director.rs`).
Build the two assistants on it:
- run only the chosen managers (civilian: economy, build, research when ticked; defense:
  militia and the army's home defence), not the whole brain;
- switch them on and off at any time in the match from the HUD;
- no camera director and no HUD driving for the assistant: the person keeps the camera and the
  HUD.

## What it is

Two assistants, which a human player switches on and off separately at any time during a match:
- **Civilian affairs:**
  - the economy (workers to resources, training citizens);
  - the buildings (houses, production, storage, new cities when the player allows);
  - research and age advances, if the player ticks "research too" (off by default).
- **Defense affairs:**
  - the player's armies answer intruders in their territory;
  - defenses are kept staffed and repaired;
  - towers and walls where the computer player would build them;
  - no attacks outside the player's own territory.

## How

- **The assistant is the computer player's own managers** (`rom-ai`: economy, build, research,
  militia, army) run for the human's seat, at the pace of a difficulty the player chooses
  (default "moderate", task 182's human-pace rules).
- **It acts only through ordinary orders** for that player, submitted like the player's own
  (AGENTS.md hard rule 3).
- **It runs on the player's own machine.** In a network match the client runs it and sends its
  orders like the player's clicks, so other machines need nothing. The free build does not
  contain it.
- **It respects the player.**
  - Units and buildings the player has given an order to in the last minute are left alone.
  - Groups the player has reserved (control groups) are never taken.
  - Spending stops at a reserve the player can set.
- **Turning it off** stops it at once. Nothing it began is undone.
- **Determinism:** the assistant's choices come from the world and a seeded generator, as for a
  computer player. A match with an assistant must replay to the same hash from its journal: the
  orders are journalled like any.

## Where

- `rom-ai`: a way to run chosen managers for a human seat, behind a cargo feature `assist`
  that is off by default.
- `rom-app`:
  - feature `hd`, which enables `rom-ai/assist` (add it if task 192 has not);
  - two toggles in the HUD (a small panel, in the HUD's look, `docs/hud.md`), the pace and the
    reserve;
  - the client loop submits its orders.

  The free build (`--no-default-features`) shows nothing and contains none of it.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests. The free build
  (`cargo build -p rom-app --no-default-features` plus the base features) compiles without the
  assistant.
- **Hashes:** playthrough and ascension unchanged.
- **Tests:**
  - with civilian affairs on, a human seat left alone grows its economy and buildings within a
    set time, and the result replays to the same hash from the journal;
  - with defense on, intruders in its territory are answered, and no unit leaves the territory
    to attack;
  - units the player just ordered are left alone;
  - turning it off stops orders on the next tick.
- **Screenshots** `docs/img/193-*.png`, each opened with Read:
  - the toggles in the HUD;
  - a match where the assistant built the town.
- Report as AGENTS.md says.
