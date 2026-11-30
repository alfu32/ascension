# Task 191: Downloads without the server tools; hosting only from the launcher

The owner, 2026-11-30 (verbatim): "lets keep fleet and server cli out of the distribution for
now, the regular users can still host (start) lan games from the gui but not from the command
line ....".

A LAN-only restriction on hosting is not part of this task: the owner has parked it (see
memory and `docs/server-fleet.md`). "Host a game" keeps working as today.

## What exists

- Every release package ships two programs:
  - `rise-of-man`, the game and launcher;
  - `rom`, the command line, whose `rom serve` is the dedicated server.

  See `.github/workflows/release.yaml` (`cargo build -p rom-app -p rom-cli`, the `rom --version`
  check), `scripts/release/common.py`, `appimage.py`, the other package scripts and
  `test_release.py`.
- `rom-fleet` is not packaged; it is built only on the owner's server.
- The game program takes hosting options on its command line (`crates/rom-app/src/args.rs`):
  - `--host <port>`;
  - `--bind`;
  - `--keys`;
  - `--serve` (the headless server window, `net/server_window.rs`);
  - and the match options that go with them.

  The launcher's four modes are Play, Host a game, Join a game and Run a server
  (`launcher/simple.rs`). It starts the game as a child process with those arguments.

## What changes

1. **Packages ship only the game.**
   - Every package (AppImage, snap, MSIX, macOS, the Windows and Linux archives, and any other
     the scripts build) leaves out `rom`.
   - The release workflow builds and checks only `rom-app`.
   - CI (`ci.yml`) still builds and tests the whole workspace, `rom-cli` and `rom-fleet`
     included; the gate and the owner's server need them.
   - Update `test_release.py`.
2. **Hosting only from the launcher.**
   - The game program no longer accepts hosting on its command line: `--host`, `--bind`,
     `--keys`, `--serve` and the hosting-only options.
   - The launcher hands the host settings to the game it starts through a private handoff, not
     visible flags. For example, a JSON document on the child's standard input, or a file of
     mode 0600 named by an internal argument, read once and deleted. Choose one and document it
     in `docs/launcher.md` as internal.
   - `--help` and the usage text no longer mention hosting.
   - Joining from the command line (`--connect`, `--key`) stays, and so do single-player
     options.
   - **Loading a save from the command line** of a match that was hosted: say what happens,
     either refused with a message pointing to the launcher, or loaded as a single-player
     match. Pick the safer one and test it.
3. **"Run a server" leaves the launcher,** along with the headless server window. Keep that code
   behind a cargo feature that is off by default (for example `server-window`), so a
   development build can still use it. The distributed build is built without it.
4. **Docs.**
   - README: "Play together" and the dedicated-server lines say that the official servers are
     run by the project and players host from the launcher.
   - `docs/network.md` and `docs/launcher.md`.
   - The public site picks the README up at the next deploy.

## Crates and files

`rom-app` (args, launcher, the server window behind a feature), `.github/workflows/release.yaml`,
`scripts/release/*`, the README and docs. Not `rom-net`, `rom-cli` or `rom-fleet`: they stay as
they are for the server.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests (with the default
  features).
- **Hashes:** playthrough and ascension unchanged.
- **Tests:**
  - every hosting flag on the game's command line is refused with a message naming the
    launcher;
  - the launcher's handoff starts a hosted game with the chosen options (port, keys, match
    options, curfew);
  - the handoff file, if a file is used, is mode 0600 and gone after reading;
  - the release scripts' tests list no `rom` in any package.
- **A local package build** (AppImage at least) contains no `rom`, and the hosted game starts
  from the launcher.
- **Screenshots** `docs/img/191-*.png`, each opened with Read: the launcher's home with three
  modes.
- Report as AGENTS.md says.
