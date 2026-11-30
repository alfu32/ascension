# Task 191: Downloads without the server tools; hosting only from the launcher; RTS, HD and server bundles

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

1. **Game packages ship only the game.**
   - Every game package (AppImage, snap, MSIX, macOS, the Windows and Linux archives, and any
     other the scripts build), RTS and HD alike, leaves out `rom`.
   - The server tools travel only in the separate server bundle described below.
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

## The bundles under one tag (owner, 2026-11-30)

The owner, verbatim: "id do the bundling of fleet and server through a separate release but under
the same tag ( nevermind they are published for now, ill delete the releases later ). id do the
release of HD toghether with regular for now ( still under the same release by tag )."

One tag gives one GitHub release with three families of assets:

| Family | Contents | Platforms |
| --- | --- | --- |
| `ascension-<v>-…` (RTS) | the game without the `hd` feature and without `rom` | every platform, as today |
| `ascension-hd-<v>-…` (HD) | the game built with `hd` (task 192's feature; task 193 adds more), without `rom` | every platform |
| `ascension-server-<v>-linux-<arch>.tar.gz` | `rom`, `rom-fleet`, `scripts/fleet/` (units, `build-version.sh`), a short `INSTALL.md` from `docs/server-fleet.md` section 13, LICENSE | Linux x86_64 and aarch64 |

- **One matrix.** The workflow builds the editions in its existing matrix: the free and HD
  builds of `rom-app` per platform, and the server bundle on the two Linux runners.
- **Names.** HD uses its own file names, and its own package identifiers where a package format
  needs one (AppImage name, MSIX identity, snap name), so it can be installed beside RTS. Store
  channels (if any publish automatically) keep receiving only RTS.
- **Release notes** list the three families.
- **The validate job** checks each family: the RTS build has no `hd` symbols (for example, a
  string only the `hd` build contains), the HD build has them, and the server bundle runs
  `rom --version` and `rom-fleet --version`.
- **`test_release.py`** covers the names and contents of each family.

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
