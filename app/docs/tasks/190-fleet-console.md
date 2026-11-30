# Task 190: The fleet console page and the launcher's public server list (fleet phase 3)

The spec is `app/docs/server-fleet.md`: sections 2, 7, 9 and 12. It builds on task 189's API.

## Part A: the console page, built into `rom-fleet master`

The page is served at `/fleet/` from files compiled into the binary: plain HTML, CSS and JS in
the admin pages' look, nothing from a CDN. It replaces the ArchiSource page. The owner may move
away from ArchiSource, so the console must stand alone.
- **Login:** the master's login screen asks for the login token (`--auth token`, the default). With `--auth archisource`, a link
  to ArchiSource's login when there is no session.
- **The instances table:**
  - name, title, version, state of the manager and of the game, players, phase, tick, CPU, RAM
    against its limit, disk;
  - a totals row for the instances and one for the host;
  - 24-hour sparklines.
- **Actions:**
  - create (preset or full options, limits, public, title);
  - start, stop and restart the manager; start and stop the game;
  - upgrade, archive, restore, purge (purge confirmed twice);
  - default flag;
  - rotate token or password (shown once);
  - "open admin" (the short-lived ticket link);
  - the log.
- **Versions:** the list, build from a tag with its live log, remove an unused version.
- **Presets and the audit list.**

## Part B: the launcher's public server list

- The Join form gains a list of public servers from `https://<host>/s/` (section 9), with title,
  version, players and phase. Choosing one fills the address `https://<host>/s/<name>/`.
- The host is a setting, by default the official one.
- A server on another version is shown greyed, with the reason.


## Part C: the manager's page under the fleet (found in task 189's demonstration)

- **While the game server is down,** the embedded admin page (task 187's) shows "Loading…" and
  a row of "the game server is stopped" errors under the manager's bar. Hide or dim the embedded
  sections, and show one clear state instead: the manager's bar with Start and the log lines.
- **The note about restarts.** Under a manager, the embedded page's line "Starting, stopping and
  restarting the server process stay with the system's service manager…" is wrong. The manager
  does that from its bar, so say so, or hide the line when the page runs under a manager. The
  game's admin API can report that it runs under a manager.

## Crates

Part A and C: `rom-fleet` (and `rom-net`'s page for C). Part B: `rom-app`, and `rom-net` if the list call fits there.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests.
- **Part A** is tested against a local `rom-fleet master`, with both logins (the ArchiSource one
  with a fake `/api/me`).
- **Screenshots** `docs/img/190-*.png` of the console and the Join list, each opened with Read.
