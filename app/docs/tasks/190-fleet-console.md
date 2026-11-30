# Task 190: The fleet console and the launcher's public server list (fleet phase 3)

The spec is `app/docs/server-fleet.md`: sections 2, 7, 9 and 12. It builds on task 189's API.

## Part A: the console page

The page on the ArchiSource runtime replaces today's server page. It is a React page in
ArchiSource's format (one `server.jsx`).
- The orchestrator gives the agent a copy of today's page as the starting point and the look,
  and deploys the result; the page is not kept in this repository.
- **The instances table:**
  - name, title, version, state, players, phase, tick, CPU, RAM against its limit, disk;
  - a totals row for the instances and one for the host;
  - 24-hour sparklines.
- **Actions:**
  - create (preset or full options, limits, public, title);
  - start, stop, restart, upgrade, archive, restore, purge (purge confirmed twice);
  - default flag;
  - rotate token or password (shown once);
  - "open admin";
  - the log.
- **Versions:** the list, build from a tag with its live log, remove an unused version.
- **Presets and the audit list.**

## Part B: the launcher's public server list

- The Join form gains a list of public servers from `https://<host>/s/` (section 9), with title,
  version, players and phase. Choosing one fills the address `https://<host>/s/<name>/`.
- The host is a setting, by default the official one.
- A server on another version is shown greyed, with the reason.

## Crates

Part A: none (an ArchiSource page). Part B: `rom-app`, and `rom-net` if the list call fits
there.

## Done when

- **Part A** is checked against a local `rom-fleet` with a fake ArchiSource `/api/me`.
- **Part B** passes the gate from `app/`: fmt, clippy `-D warnings`, workspace tests.
- **Screenshots** `docs/img/190-*.png` of the console and the Join list, each opened with Read.
