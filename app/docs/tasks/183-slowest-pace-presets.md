# Task 183: 1 % gathering and research, and slow-game presets

The owner, 2026-11-29, in chat (verbatim): "add even slower levels for research and resource
gathering ( 1% ) and use them to define presets for slower games on both the headless server
(deploy on ascension-euw-1) and the launcher. slower games presets combos should also be
available in the launcher."

Also from the same message (task 182's request): "set the defaults for presets for computer
players to easiest."

## What exists

- `crates/rom-sim/src/pace.rs` (task 159, task 166):
  - `EconomyPace::GATHER_RATES` = 100, 50, 25, 10, 5, 2;
  - `RESEARCH_TIMES` and `RESEARCH_SPEEDS` (speeds 1000 … 5).
- The launcher lists them in `crates/rom-app/src/launcher/mod.rs` (`gather-rate`,
  `research-speed`), with forms in `simple.rs` and `form.rs`.
- Built-in presets are in `crates/rom-app/src/launcher/presets.rs`.
- The network lobby carries the options (`crates/rom-net/src/protocol.rs`,
  `crates/rom-app/src/net/lobby.rs`); the match report shows them
  (`crates/rom-match/src/report.rs`).

## What changes

1. **Add the 1 % levels.**
   - Gathering rate 1 % becomes the last entry of `GATHER_RATES`.
   - Research speed 1 % means a research time of 10 000 %: the last entry of `RESEARCH_SPEEDS`,
     with its matching `RESEARCH_TIMES` entry.
   - **Rounding:** check that 1 % works with integer arithmetic. Income must accumulate its
     remainder, so that a gatherer at 1 % receives exactly 1/100 of the normal amount over
     time and never zero forever.
   - **Long research:** research times at 10 000 % must not overflow.
   - Add both values everywhere the lists are named: launcher choices, the simple form, the
     lobby, the report, the protocol validation and the docs.
2. **Slow-game presets in the launcher.** Add built-in presets. All of them have:
   - the first age, game speed 100;
   - two people plus two balanced computer players at **easiest**;
   - on disconnect: pause, then a computer player after 300 s;
   - autosave every 5 minutes.

   | Preset | Gathering | Research speed | Estimated length |
   | --- | --- | --- | --- |
   | Long evening | 50 | 50 | about 3.5 h |
   | All day | 25 | 25 | about 6.5 h |
   | Weekend | 10 | 10 | about 15 h |
   | Week | 2 | 5 | about 5 days |
   | Two weeks | 1 | 5 | about 12 days |
   | A month | 1 | 1 | about 4 weeks |

   - Name each preset with its estimate, as the server does ("Weekend - about 15 h").
   - Show the estimate in the preset's description.
   - **Measure** the length of the 1 % presets with a headless playthrough at those rates and
     correct the estimate if it differs by more than 25 %. If a full run is too long, measure
     the first two ages and scale.
3. **Easiest by default.** Every built-in preset's computer players are easiest (today most
   are `balanced:moderate`), and the simple form's default difficulty is easiest. A player's
   saved presets are not changed.
4. **The server.** The orchestrator updates the headless server's controller and presets
   after release (`~/ascension-admin` on the server). This task only makes sure `rom-cli`
   and the dedicated host accept `--gather-rate 1` and `--research-speed 1`.

## Crates

`rom-sim` (`pace.rs` and its tests), `rom-app` (launcher), `rom-net` (option validation, if
it lists values), `rom-match` (report), `rom-cli` (if it lists values).

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests.
- **Hashes:** the playthrough and ascension hashes are unchanged; they run at 100 %.
- **Determinism:** a scenario at 1 % gathering and 1 % research, run twice, gives the same
  state hash.
- **Tests:**
  - a gatherer at 1 % receives 1/100 of the 100 % income over a long run, give or take one
    unit;
  - a research at 1 % takes exactly 100 times as long;
  - each new preset loads with the right options and easiest computer players.
- **Screenshot** `docs/img/183-presets.png` of the launcher's preset list, opened with Read.
- **The measured lengths** are in the report.
- Report as AGENTS.md says.
