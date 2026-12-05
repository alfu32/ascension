# Task 212: A script's grant-age works on every map kind

Found by task 210 (2026-12-05), already noted under task 110. A `--script` line
`0 grant-age <age>` (and the `techs` and `ascension_ready` grants) is applied only in universe
matches: `build_universe_match` (`rom-match/src/setup.rs`) applies it, but for sphere and flat
maps `MatchSettings::build` calls `ScriptSetup::apply_grants`
(`rom-match/src/script_setup.rs`), which ignores the age, techs and ascension grants. A script
started without `--universe` then shows the player in the first age. Players are not affected:
scripts are a test and screenshot tool.

Crate: `rom-match` only (and its tests).

## Read first

- `AGENTS.md`; `app/docs/tasks/110-*.md` and its STATUS row.
- `rom-match/src/script_setup.rs` (`scan`, `apply_grants`), `rom-match/src/setup.rs`
  (`build_universe_match`, `MatchSettings::build`).

## Change

- Apply the age, techs and ascension grants the same way on every map kind: move the universe
  path's grant code into one function both paths call. Grants go through the same means the
  universe path uses now; no new back door into the simulation.
- Keep the universe path's behaviour exactly as now.

## Done when

- **Gate:** green; the playthrough, ascension, duel and fight-matrix figures unchanged (they do
  not use script grants; say so if one does and its figure changes).
- **Tests:** one scenario per map kind (flat, sphere, universe): a script granting
  `age.industrial` starts the player in that age with that age's techs; run twice, equal hashes.
- **Check:** `rise-of-man --script <file with "0 grant-age age.industrial"> --screenshot …`
  without `--universe` shows "Industrial Age" in the HUD (window-only screenshot).

Issue #216.
