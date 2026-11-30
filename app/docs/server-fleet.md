# Server fleet: many game servers on one host, one console

The owner, 2026-11-30 (verbatim): "i think that with the server management page mvedd on the
binary server itself, we could have the current pageon archisource list and manage the started
serveres, spawn new ones, list the total cpu/disk/ram usage per instance and total and generally
manage each instance start/stop, access auth token, manage a (new) instances/cluster management
service that routes requests from nginx to each of the server ( maybe path based ).... give me a
spec."

This is a specification, not yet a task card. The open questions at the end are the owner's to
answer; phases become cards once they are settled.

## 1. Where we are

| Piece | Today |
| --- | --- |
| Game server | One `rom serve` process: one match, one state folder, port 7400, a systemd user service (`ascension.service`), started by `serve.sh` with the options in an env file. |
| Its admin page | Task 187 (in progress) moves the page into `rom serve` itself: `/admin/`, a password from the launch, a session cookie. |
| Controller | `ascension-admin` (Python, port 18081) drives the one service through `systemctl --user`. |
| Console | A React page on ArchiSource. ArchiSource's own login guards it (its session cookie is checked by the controller). |
| nginx | `/ws` and `/status` go to port 7400, `/ascension/admin/api/` to the controller, `/` to the public site. |
| Binaries | `~/ascension-bin/rom-<version>` and a symlink `rom`. Each version is built on the host (about 3.5 min). |
| Host | 2 ARM cores, 11 GB RAM, 20 GB disk free. An idle lobby uses about 17 MB. |

Two things already make path routing work: `rom serve --path /p/` serves under a prefix, and the
game accepts a server address with a path (`https://host/p/` becomes `wss://host/p/ws`).

## 2. What we build

Three layers.

```
 browser / game client
        │  https://ascension-euw-1.duckdns.org
        ▼
 nginx ── /                → the public site (static)
        ├─ /fleet/api/     → fleet service :18090  (console API, ArchiSource login)
        ├─ /s/<name>/…     → fleet service :18090  (router: http + websocket)
        └─ /ws, /status    → fleet service :18090  (router: the default instance, for old links)
                                   │
                    ┌──────────────┼──────────────────┐
                    ▼              ▼                  ▼
              rom serve      rom serve          rom serve        one systemd unit each:
              "main" :7401   "weekend" :7402    "test" :7403     ascension@<name>.service
              /s/main/       /s/weekend/        /s/test/         (--path /s/<name>/)
```

- **Instance:** one `rom serve` process. It holds one match, its own state folder, port and
  version, and its own admin password and access token. Its own `/admin/` page (task 187) runs
  that match.
- **Fleet service (`rom-fleet`, new):** a small resident service that does three things:
  - **Instances:** creates, starts, stops, restarts, upgrades and removes them.
  - **Usage:** measures CPU, memory and disk per instance and for the whole host.
  - **Routing:** routes HTTP and WebSocket requests from nginx to the right instance by path.
- **Fleet console:** the ArchiSource page, rewritten to list and run the instances. It stays
  behind ArchiSource's login.
- **Each instance's admin page is hosted by the fleet service,** not by the instance (owner,
  2026-11-30). The owner, verbatim: "i'd much rather not have to reconnect due to the
  self-restart and have a long running companion that can restart the server it manages
  without restarting itself". See section 2a.

### 2a. The fleet service as each instance's companion

An instance's page is served by the fleet service at `/s/<name>/admin/`. It is the same page as
task 187's, with the same files and the same relative API calls.
- **Live actions** go from the page to the fleet, which forwards them to the instance's
  `/admin/api/` with the instance's access token.
- **Process actions** are done by the fleet itself: restart, a new version, starting again
  after a crash, and a new match in a fresh process when wanted.
- **While the instance is down or restarting,** the page stays up, shows the state and the last
  log lines, and offers "restart". The admin never logs in again because of a restart.
- **The built-in page** in `rom serve` (password login) remains for anyone running a single
  server without the fleet. Behind the fleet, an instance runs with a token only, and its own
  page is off.

**What each kind of change needs:**

| Change | Needs |
| --- | --- |
| Pause or resume, game speed, save now, join keys, autosave interval, disconnect policy, curfew roster | Nothing: the running instance applies it (its control API). A curfew change mid-match goes through the journalled curfew order, so every machine agrees. |
| New match (map, seats, pace, age) | No process restart: task 187 sets up the new match inside the running process. Players rejoin the new lobby, as they would anyway. The fleet may instead start a fresh process if the instance is down or should change version. |
| New version, recovery after a crash | A process restart, done by the fleet while the page stays up. |

### Why a router in the fleet service, not nginx locations per instance

Writing one nginx `location` per instance means reloading nginx on every create or delete, and
that needs root. A router in the fleet service changes routes at once and runs as the ordinary
user, so nginx is set up once and never touched again. The cost is one extra local hop and a
WebSocket proxy to write. `rom-net` already has the WebSocket stack (`tungstenite`), so the
fleet service is a Rust crate in this workspace and reuses it.

## 3. Instances

**Name.** `[a-z0-9-]{1,24}`, unique, chosen at creation. The URL path is `/s/<name>/`.
- The instance flagged default (section 12) answers the old `/ws` and `/status` links.
- Names are never reused while an archived instance still holds one.

**Files** (all under `~/ascension-fleet/`):

```
instances/<name>/
  state/          rom serve --state-dir (match, saves, journal)
  instance.env    options for this instance (see below), mode 0600
  admin.secret    the admin password, mode 0600, read through --admin-password-file
archive/<name>-<date>/   a removed instance's state, kept until purged
registry.sqlite          the fleet's own records (section 6)
presets.json             shared match presets (moved from today's controller)
```

**The systemd unit.** One template unit, `ascension@.service` (systemd `--user`):

```
[Service]
EnvironmentFile=%h/ascension-fleet/instances/%i/instance.env
ExecStart=%h/ascension-fleet/bin/serve-instance.sh %i
Restart=on-failure
MemoryMax=${ASC_MEMORY_MAX}
CPUQuota=${ASC_CPU_QUOTA}
```

- `serve-instance.sh` runs `rom-<version> serve --resume --state-dir … --bind 127.0.0.1
  --port <port> --path /s/<name>/ --admin-password-file … $ASC_MATCH_ARGS [--curfew
  "$ASC_CURFEW"]`. The roster is passed as one argument, as today's `serve.sh` does.
- The unit is written once. Creating an instance writes its env file and runs
  `systemctl --user enable --now ascension@<name>`.

**instance.env.**
- **`ASC_VERSION`:** the instance's game version. Instances may run different versions side by
  side: a long match stays on its version while a new one starts on the newest.
- **`ASC_PORT`:** from 7401–7499, allocated by the fleet.
- **`ASC_MATCH_ARGS`, `ASC_CURFEW`:** the match options, as today.
- **`ASC_MEMORY_MAX`, `ASC_CPU_QUOTA`:** resource limits; defaults 2 GB and 100 % (one core).
- **`ROM_ADMIN_TOKEN`:** the access token (section 5).

**Lifecycle.**

| Action | What happens |
| --- | --- |
| Create | Check the name and the resources (section 8). Allocate a port, write the files, generate the admin password and token, start the unit, wait until `/status` answers, register the route. The match options come from a preset or the full form; they can also be left for the instance's own page. |
| Start / stop / restart | `systemctl --user start|stop|restart ascension@<name>`. A stop is graceful: `rom serve` saves on SIGTERM, as now. The route stays and answers 503 "stopped" while the instance is down. |
| Upgrade | Only when the instance has no match running (lobby or between matches), or with the owner's explicit "upgrade and restart". It changes `ASC_VERSION` and restarts. The match resumes only if its save loads in the new version; otherwise the fleet refuses the upgrade and says why. |
| New match | Done on the instance's own page (task 187), in-process. The console links there. |
| Archive | Stop, disable, move the state to `archive/`, free the port, drop the route. Restoring brings it back under the same name if that name is free. |
| Purge | Delete an archived instance's files. It asks for a second confirmation. |

## 4. Versions

- **The version list:** the console lists the built versions (`~/ascension-fleet/bin/rom-<v>`)
  and which instances use each one.
- **"Build version":** the fleet runs one fixed script, `build-version.sh <tag>`: fetch the
  tags, check out the tag in a build tree, `cargo build --release -p rom-cli` with
  `CARGO_BUILD_JOBS=1` and `nice`, `rom build-rules`, copy the binary.
  - The tag must match `^\d+\.\d+\.\d+$` and exist upstream. No other input reaches the shell.
  - Only one build runs at a time; the log streams to the console.
- **Removal:** a version that no instance uses can be removed.

## 5. Authentication and access

There are three doors.

1. **Console and fleet API.** These stay behind ArchiSource, as today's controller is: every
   `/fleet/api/` request carries the ArchiSource session, and the fleet checks it with
   ArchiSource's `GET /api/me`. Only a principal with the `ascension.fleet` permission passes.
   The router paths (`/s/…`) are not behind this login: players and the instance pages use them.
2. **An instance's page.**
   - **Behind the fleet,** the fleet serves the page and checks the login: the instance's admin
     password, a session cookie with `Path=/s/<name>/admin/`, and rate-limited login. The
     instance itself only takes the access token.
   - **Without a fleet,** `rom serve`'s own page (task 187) does the same.
   - The console shows the password once at creation and offers "rotate": it writes a new
     secret file and the instance reads it on its next login check.
   - **"Open admin" from the console** needs no typing. The fleet already knows who is logged
     in to the console, so it sets the instance page's session directly.
3. **The access token** (`ROM_ADMIN_TOKEN`): a random 256-bit token per instance.
   - It lets the fleet call the instance's `/admin/api/` with `Authorization: Bearer …` (status
     details, save now, pause).
   - The console can show it, copy it once, and rotate it. Rotating restarts nothing: the
     instance re-reads the file.
   - It never appears in a URL, a log or the registry in clear: the registry keeps only its
     hash.

**Join keys** for players stay per instance, on the instance's page.

## 6. The fleet's records

`registry.sqlite`, owned by the fleet service:

```sql
CREATE TABLE instance (
  name        TEXT PRIMARY KEY,         -- [a-z0-9-]{1,24}
  port        INTEGER NOT NULL UNIQUE,  -- 7401..7499
  version     TEXT NOT NULL,            -- 0.164.1
  state       TEXT NOT NULL CHECK (state IN ('running','stopped','archived','failed')),
  memory_max  INTEGER NOT NULL,         -- bytes
  cpu_quota   INTEGER NOT NULL,         -- percent of one core
  public      INTEGER NOT NULL DEFAULT 0, -- listed for the launcher (phase 3)
  title       TEXT NOT NULL DEFAULT '', -- shown to players
  token_hash  TEXT NOT NULL,
  created     TEXT NOT NULL, updated TEXT NOT NULL
);
CREATE TABLE sample (                   -- usage, every 10 s, 24 h kept, then 1 per 5 min for 30 days
  name TEXT, at INTEGER, cpu_pct INTEGER, rss INTEGER, disk INTEGER, players INTEGER, tick INTEGER
);
CREATE TABLE host_sample (at INTEGER, cpu_pct INTEGER, mem_used INTEGER, mem_total INTEGER,
                          disk_used INTEGER, disk_total INTEGER, load1 INTEGER);
CREATE TABLE audit (at TEXT, who TEXT, action TEXT, target TEXT, outcome TEXT);
```

## 7. Usage figures

**Per instance**, sampled every 10 s:
- **CPU and memory:** from the unit's cgroup (`CPUUsageNSec`, `MemoryCurrent`, `MemoryPeak`
  through `systemctl --user show`), so child processes count too;
- **disk:** the size of its folder, computed every 5 minutes;
- **players and tick:** from its `/status`.

**For the host:**
- **CPU:** from `/proc/stat`;
- **memory:** `/proc/meminfo`;
- **disk:** `statvfs` of the fleet folder and of `/`;
- **load:** the load average.

**On the console:**
- a table of instances: state, version, players, phase, tick, CPU, RAM against its limit, disk;
- a totals row: the instances' sum, and the host as a whole;
- 24-hour sparklines;
- "the rest of the host": what the host uses beyond the instances (nginx, ArchiSource, the
  site).

## 8. Limits and safety

- **Admission.** A create or start is refused when the host's free memory minus the other
  instances' unused limits is below the new instance's `memory_max`, or when the disk is over
  85 % full. The console says which limit stopped it.
- **Size.** At most 20 instances by default; the setting is in the fleet's config.
- **Input.** Every option reaches `rom serve` through checked values, as the controller checks
  them today. No shell sees user text except the curfew roster, which is passed as one quoted
  argument after a character check.
- **Router limits.** It drops a WebSocket idle for more than 10 minutes (the game pings more
  often), limits request bodies to 64 KiB, adds `X-Forwarded-For` and `X-Forwarded-Proto`, and
  removes the prefix before passing the request on (or passes it with `--path`; pick one and
  test both the game and the admin page).
- **Audit.** Every console action is written to `audit`, with who did it from `/api/me`.
- **A failed instance** (its unit in the failed state) shows red with the last 50 log lines. It
  never restarts in a loop: systemd's `StartLimitBurst` stays on.

## 9. Fleet API (`/fleet/api/v1/`)

| Method | Route | Does |
| --- | --- | --- |
| GET | `instances` | List with live status and the latest sample. |
| POST | `instances` | Create `{name, title, version, preset or options, memory_max, cpu_quota, public}`. |
| GET | `instances/<name>` | Details, its routes, the 24-hour samples. |
| POST | `instances/<name>/start`, `/stop`, `/restart` | Lifecycle. |
| POST | `instances/<name>/upgrade` | `{version, force}`. |
| POST | `instances/<name>/archive`, `/restore`, `/purge` | Lifecycle. |
| POST | `instances/<name>/token` | Rotate the access token; returns it once. |
| POST | `instances/<name>/password` | Rotate the admin password; returns it once. |
| GET | `instances/<name>/log?lines=200` | The unit's journal. |
| GET | `host` | Host figures and history. |
| GET | `versions` | Built versions and who uses them. |
| POST | `versions/build` | `{tag}`; one build at a time. |
| DELETE | `versions/<v>` | Remove an unused version. |
| GET / POST | `presets` | Shared presets (moved from today's controller). |
| GET | `audit` | The last 500 actions. |
| GET | `/s/` (public, phase 3) | The public instances: name, title, version, players, phase, for the launcher's server list. |

## 10. Moving from today

1. **Install:** build `rom-fleet` and install its unit. It registers today's server as the
   instance `main`, flagged default, by pointing at `~/ascension-server`, so nothing is copied
   or lost. It moves to the new folder layout at a quiet moment. Afterwards `main` is an
   ordinary instance: it can be stopped, archived or lose the default flag.
2. **nginx, once** (needs root, a one-time step for the owner): `/s/`, `/ws`, `/status` and
   `/fleet/api/` go to 127.0.0.1:18090. A player's old link `…/ws` keeps working through the
   default instance.
3. **The console page** replaces `server.jsx` on ArchiSource. The old controller
   (`ascension-admin`) stops once the console has covered it for a week.
4. **Old units:** `ascension.service` and `serve.sh` are removed after the move.

## 11. Phases (each becomes a task card)

| Phase | Work | Crates and places |
| --- | --- | --- |
| 0 | Task 187: the admin page inside `rom serve` (in progress). | `rom-net`, `rom-cli` |
| 1 | Instance hooks: `/admin/api/process` (RSS, CPU, uptime), a live curfew change through the journalled order, checks that `--path` works for the game behind a stripping and a non-stripping proxy. Token access and relative page paths are already in task 187. | `rom-net` |
| 2 | `rom-fleet`: registry, units, lifecycle, admission, router (HTTP and WebSocket), the instance pages as companion (login, proxying live actions, process actions, the page while an instance is down), usage sampling, API, audit, the build script, the move of `main`. | new crate `rom-fleet`; scripts in `scripts/fleet/` |
| 3 | The console page on ArchiSource. The launcher's "public servers" list from `/s/`. | ArchiSource page (server); `rom-app` for the list |
| 4 (later) | Several hosts: the registry gains a `host` column; a small agent on each host does the lifecycle and sampling; the router proxies to other hosts over a private network. Not built now; the records leave room for it. | — |

## 12. Decisions (owner, 2026-11-30)

1. **Who creates instances:** only the owner, the ArchiSource admin with `ascension.fleet`.
2. **Listing:** public instances are listed in the launcher (phase 3).
3. **Limits:** 2 GB and one core per instance by default.
4. **Versions:** old versions are kept for running matches. A release does not move instances.
5. **Routing:** by path, `/s/<name>/`.

**The default instance.** Nothing has to run all the time.
- `main` is only the name today's server gets when it moves into the fleet.
- "Default" is a flag the owner gives to at most one instance. The old `/ws` and `/status`
  links (saved server addresses without a path) reach that instance.
- With no instance flagged, those links answer 404 with "no default server: ask for the
  server's link".
- The `instance` table gains `is_default INTEGER NOT NULL DEFAULT 0`, with a partial unique
  index so that at most one row is 1.
