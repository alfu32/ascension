# Task 210: Every player of a network match sees the same looks

Found by task 207 (2026-12-05). In network play the client builds the scene looks
(`rom-app/src/shell.rs` → `looks::scene_looks(&rules, options.seed, …)`) from its own `--seed`,
not from the match's seed sent by the server (`start.setup`). Every look chosen from the seed
can then differ between players of one match, while the simulation stays in step. That covers
conifers and broadleaf trees per tile (task 204), material and colour variants, and other
seeded variety. The hashes are unaffected; only the pictures differ.

Crate: `rom-app` only. Presentation only: no simulation change.

## Read first

- `AGENTS.md`, `app/docs/hd-seams.md` (the world info and seed published to the renderer by
  task 207: `RenderBridge::publish_world`, `FrameContext.seed`).
- `app/crates/rom-app/src/shell.rs` (`show_match` and the three `publish_looks` calls),
  `looks.rs` (`scene_looks`), `net/` (where the client receives the server's setup),
  `world_info.rs`.

## Change

- Build the scene looks of a network match from the match's own seed, the one the server
  sent, as task 207 already does for `FrameContext.seed`.
- Check every other place that renders from `options.seed` while a network match is shown,
  and use the match's seed there too.
- A local match keeps using `--seed` as now.

## Two oddities to check while here (report; fix only if small and in `rom-app`)

1. HD-5 recorded the game's audio with `--audio-record` and default music. With
   `--music-volume 0` or `1`, the recording held only music and no game sounds. Find out why,
   and fix it if the cause is in `rom-app`.
2. A `--script` line `0 grant-age <age>` seemed not to change the HUD's age without
   `--universe`. Check whether that is a bug, and report it.

## Done when

- **Gate:** green, with the hashes, duel table and fight matrix unchanged.
- **Test:** a client started with a different `--seed` than the server's builds the same scene
  looks as the server's own window: compare the looks' seed and a sample of tree choices.
- **Network check:** your own `rom serve` on 127.0.0.1 and two clients, one with a different
  `--seed`. Both show the same forest mix at one `--look-at`. Window-only screenshots of both,
  0 differing pixels in the world area (`ROM_STILL_CLOCK`).

Issue #214.
