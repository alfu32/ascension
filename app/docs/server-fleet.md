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
        ├─ /fleet/         → fleet service :18095  (console page and API, own login)
        ├─ /s/<name>/…     → fleet service :18095  (router: http + websocket)
        └─ /ws, /status    → fleet service :18095  (router: the default instance, for old links)
                                   │
                    ┌──────────────┼──────────────────┐
                    ▼              ▼                  ▼
              rom serve      rom serve          rom serve        one systemd unit each:
              "main" :7401   "weekend" :7402    "test" :7403     ascension-manager@<name>
              /s/main/       /s/weekend/        /s/test/         (--path /s/<name>/),
                                                                  each the child of its manager
```

- **Instance:** one `rom serve` process. It holds one match, its own state folder, port and
  version, and its own admin password and access token. Its own `/admin/` page (task 187) runs
  that match.
- **Fleet service (`rom-fleet master`, new):** a small resident service that does three things
  (its managers are described in section 2a):
  - **Instances:** creates, starts, stops, restarts, upgrades and removes them.
  - **Usage:** measures CPU, memory and disk per instance and for the whole host.
  - **Routing:** routes HTTP and WebSocket requests from nginx to the right instance by path.
- **Fleet console:** served by `rom-fleet master` itself at `/fleet/`, from files compiled into
  the binary, in the same look as the admin pages. It depends on no other runtime (owner,
  2026-11-30: the host may move away from ArchiSource).
  - Its login is a token given at daemon start, by default (`--auth token`; read from a file
    or the environment, see section 5).
  - `--auth archisource` instead accepts ArchiSource's session and the `ascension.fleet`
    permission, for single sign-on while ArchiSource is used. Leaving ArchiSource is then a
    setting.
- **Each instance's admin page is hosted by its own manager process,** not by the game server
  (owner, 2026-11-30). The owner, verbatim: "i'd much rather not have to reconnect due to the
  self-restart and have a long running companion that can restart the server it manages
  without restarting itself". See section 2a.

### 2a. Three tiers: fleet, managers, game servers (owner, 2026-11-30)

The owner, verbatim: "so the master page (server-fleet) spawns managers, these have a short
lived admin page link, the admin page configures the game (and also can start/stop/resume it ).
the fleet page can also stop/start the uderlying admin and admin-managed service."

| Tier | Process | Serves | Controls |
| --- | --- | --- | --- |
| Fleet (master) | `rom-fleet master`, one per host, a systemd user unit | the console API (behind ArchiSource), the router, usage totals | spawns, starts, stops, upgrades, archives and removes **managers**; tells a manager to stop or start its game; mints short-lived admin links |
| Manager | `rom-fleet manager --instance <name>`, one per instance, unit `ascension-manager@<name>` | that instance's admin page | **its game server**, as a child process: configure, start, stop, pause and resume, new match, restart on a crash or a new version; live actions through the game's token API |
| Game server | `rom serve`, the manager's child | the match: `/ws`, `/status` | — |

- **Restarts.** A game server restart never takes its admin page down, because the manager is
  not the game. The fleet can restart a manager without touching any other instance.
- **Stopping a manager stops its game**: the game runs in the manager's systemd unit, so its
  cgroup is the instance's. The usage figures per instance count both together.
- **Routing.**
  - The fleet sends `/s/<name>/admin/…` to the manager's port.
  - It sends the game traffic (`/s/<name>/ws`, `/s/<name>/status`) straight to the game
    server's port, with no hop through the manager.
- **The short-lived admin link.** "Open admin" in the console asks the fleet for a link
  `/s/<name>/admin/login/ticket?t=…`, valid 60 s and usable once. The ticket is an HMAC over
  instance, expiry and nonce, keyed with that manager's secret. The manager checks it and sets
  its session.
  - The manager also keeps a password login (its admin secret), for use without the console.
- **One binary, two modes.** `rom-fleet master` and `rom-fleet manager` share the code. In the
  cluster phase (4) a manager may run on another host and report to the master.
- **The built-in page in `rom serve`** (task 187) remains for anyone running a single server
  with no fleet. Under a manager, the game server runs with a token only, and its own page is
  off.

**What each kind of change needs:**

| Change | Needs |
| --- | --- |
| Pause or resume, game speed, save now, join keys, autosave interval, disconnect policy, curfew roster | Nothing: the manager forwards it to the running game (its control API). A curfew change mid-match goes through the journalled curfew order. |
| New match (map, seats, pace, age) | No process restart: the game sets up the new match in-process (task 187). The manager may instead start a fresh process (when the game is down or a version changes). |
| New version, recovery after a crash | The manager restarts its game server; the admin page stays up and shows the state and the last log lines meanwhile. |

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
  admin.secret    the instance page's password, mode 0600, read by its manager
  admin.token     the access token, mode 0600, read by the game server (--admin-token-file)
archive/<name>-<date>/   a removed instance's state, kept until purged
registry.sqlite          the fleet's own records (section 6)
presets.json             shared match presets (moved from today's controller)
```

**The systemd unit.** One template unit per instance's manager, `ascension-manager@.service`
(systemd `--user`):

```
[Service]
EnvironmentFile=%h/ascension-fleet/instances/%i/instance.env
ExecStart=%h/ascension-fleet/bin/rom-fleet manager --instance %i
Restart=on-failure
MemoryMax=${ASC_MEMORY_MAX}
CPUQuota=${ASC_CPU_QUOTA}
```

- **The manager** starts its game server as a child process: `rom-<version> serve --resume
  --state-dir … --bind 127.0.0.1 --port <port> --path /s/<name>/ --admin-token-file …`, with the
  match options. It passes them as an argument list, never through a shell, so the curfew
  roster is one argument.
- **The game in the manager's cgroup.** Stopping the manager stops the game, the limits cover
  both, and the usage figures count both.
- **Creating an instance** writes its env file and runs
  `systemctl --user enable --now ascension-manager@<name>`.

**instance.env.**
- **`ASC_VERSION`:** the instance's game version. Instances may run different versions side by
  side: a long match stays on its version while a new one starts on the newest.
- **`ASC_PORT`:** from 7401–7499, allocated by the fleet.
- **`ASC_MATCH_ARGS`, `ASC_CURFEW`:** the match options, as today (task 238 adds `--drop-in`, the one
  flag without a value, and `--seat-free-after <game minutes>`; the console's new-instance form
  offers both).
- **`ASC_MEMORY_MAX`, `ASC_CPU_QUOTA`:** resource limits; defaults 2 GB and 100 % (one core).
- **`ROM_ADMIN_TOKEN`:** the access token (section 5).

**Lifecycle.**

| Action | What happens |
| --- | --- |
| Create | Check the name and the resources (section 8). Allocate a port, write the files, generate the admin password and token, start the unit, wait until `/status` answers, register the route. The match options come from a preset or the full form; they can also be left for the instance's own page. |
| Start / stop / restart | The manager: `systemctl --user start|stop|restart ascension-manager@<name>`, which stops or starts its game with it. The game alone: the manager's `game/start` and `game/stop`. A stop is graceful: `rom serve` saves on SIGTERM, as now. The route stays and answers 503 "stopped" while the instance is down. |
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

1. **Console and fleet API** (`/fleet/` and `/fleet/api/`), behind one of two logins, chosen at
   launch:
   - **`--auth token`** (the default): a login token given at daemon start (owner,
     2026-11-30).
     - It is read from `--login-token-file <path>` or the environment variable
       `ROM_FLEET_LOGIN_TOKEN`, never as the flag's own value: any user on the host can read a
       process's command line, and the unit file and shell history would keep it too.
     - `rom-fleet master init-token [--login-token-file <path>]` writes a random 256-bit token
       to the file (mode 0600) and prints it once. Running it again rotates the token; the
       master re-reads the file.
     - The page asks for the token once and compares it in constant time, then sets a session
       cookie (`HttpOnly`, `SameSite=Strict`, `Path=/fleet/`, `Secure` behind https, 12 h).
       Logins are rate-limited per address, and POSTs check the Origin.
     - The unit:
       `ExecStart=%h/ascension-fleet/bin/rom-fleet master --login-token-file %h/.config/ascension/fleet-token`
   - **`--auth archisource`:** the ArchiSource session, checked with its `GET /api/me`; only a
     principal with the `ascension.fleet` permission passes.

   Both sit behind one trait, so another provider (OIDC) can be added later. The router paths
   (`/s/…`) are not behind this login: players and the instance pages use them.
2. **An instance's page** is served by its manager:
   - **from the console:** a short-lived ticket link (section 2a);
   - **otherwise:** the manager's admin password with rate-limited login;
   - in both cases a session cookie with `Path=/s/<name>/admin/`.
   - The game server under it takes only the access token.
   - **Without a fleet,** `rom serve`'s own page (task 187) does the same.
   - The console shows the password once at creation and offers "rotate": it writes a new
     secret file and the instance reads it on its next login check.
   - **"Open admin" from the console** needs no typing: it uses the short-lived ticket link
     (section 2a).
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
| POST | `instances/<name>/ticket` | A one-time admin link, valid 60 s. |
| POST | `instances/<name>/game/start`, `/game/stop` | Ask the manager to start or stop its game server. |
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
   `/fleet/api/` go to 127.0.0.1:18095. A player's old link `…/ws` keeps working through the
   default instance.
3. **The console** at `/fleet/` replaces the ArchiSource page (`server.jsx`). The old
   controller (`ascension-admin`) and that page stop once the console has covered them for a
   week. ArchiSource stays only if `--auth archisource` is chosen.
4. **Old units:** `ascension.service` and `serve.sh` are removed after the move.

## 11. Phases (each becomes a task card)

| Phase | Work | Crates and places |
| --- | --- | --- |
| 0 | Task 187: the admin page inside `rom serve` (in progress). | `rom-net`, `rom-cli` |
| 1 | Instance hooks: `/admin/api/process` (RSS, CPU, uptime), a live curfew change through the journalled order, checks that `--path` works for the game behind a stripping and a non-stripping proxy. Token access and relative page paths are already in task 187. | `rom-net` |
| 2 | `rom-fleet`: registry, units, lifecycle, admission, router (HTTP and WebSocket), the instance pages as companion (login, proxying live actions, process actions, the page while an instance is down), usage sampling, API, audit, the build script, the move of `main`. | new crate `rom-fleet`; scripts in `scripts/fleet/` |
| 3 | The console page built into `rom-fleet master` (`/fleet/`). The launcher's "public servers" list from `/s/`. | `rom-fleet`; `rom-app` for the list |
| 4 (later) | Several hosts: the registry gains a `host` column; a small agent on each host does the lifecycle and sampling; the router proxies to other hosts over a private network. Not built now; the records leave room for it. | — |

## 12. Decisions (owner, 2026-11-30)

1. **Who creates instances:** only the owner: the console's single login, its login token or
   the ArchiSource admin with `ascension.fleet`.
6. **Standalone console** (owner, 2026-11-30, "if eventually i want to move away from
   archisource"): the master serves its own console and login. ArchiSource becomes an optional
   login.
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

## 13. As built (task 189, fleet phase 2)

The crate `rom-fleet` (one binary, `crates/rom-fleet/`) and `scripts/fleet/`. Plain threads and
blocking sockets, no async runtime; no new dependency (it reuses `rusqlite`, `httparse`,
`sha2`, `getrandom`, `serde`, `signal-hook` and, for tests, `tungstenite`). It depends on
`rom-net` without TLS and on nothing graphical; `rom-net` gained one public helper,
`server::admin_page_file`, so the manager serves task 187's page files.

```
rom-fleet master [--root <dir>] [--bind 127.0.0.1] [--port 18095] [--auth token|archisource]
                 [--login-token-file <file>] [--archisource-url http://host:port]
                 [--archisource-login <url>] [--max-instances 20] [--build-script <file>]
                 [--no-systemd]
rom-fleet master init-token [--login-token-file ~/.config/ascension/fleet-token]
rom-fleet manager --instance <name> [--root <dir>] [--port <n>]
rom-fleet adopt --name <name> --state-dir <dir> --port <p> --version <v> [--path-kept] [--title <t>]
```

`--root` defaults to `$ROM_FLEET_ROOT`, else `~/ascension-fleet`. `--no-systemd` runs the
managers as the master's own child processes (a local demonstration; the real host uses the
units).

### Routes

**The master** (`127.0.0.1:18095`, nginx in front):

| Path | Goes to |
| --- | --- |
| `/fleet/api/v1/…` | the console API (below) |
| `/fleet/`, `console.js`, `console.css`, `admin.css`, `curfew.js`, `art/…` | the console page (task 190), open without a session; it asks for the sign-in. `curfew.js` is the admin page's curfew editor, shared (task 194) |
| `GET /s/` | the public listing: `{servers: [{name, title, version, players, phase, drop_in, free_seats, open_world, active_players, admission, path}]}` of the public, running instances (`drop_in` and `free_seats`: task 238; `open_world`, `active_players`: task 260; `admission` — `key`, `open` or `password` — task 263, with those that need no key first, open worlds first among them) |
| `/s/<name>` | 301 to `/s/<name>/` |
| `/s/<name>/admin`, `/s/<name>/admin/…` | the instance's manager (port + 100) |
| `/s/<name>/…` (`ws`, `status`) | the instance's game server, HTTP or WebSocket, with no hop through the manager |
| `/ws`, `/status` | the default instance's game server; 404 "no default server: ask for the server's link" without one |

The router passes the path on as it came (the game runs with `--path /s/<name>/`, which also
answers the stripped form, task 188); for an adopted server still running at `--path /` it takes
`/s/<name>` off (the registry's `strip`). Both forms are tested against real servers. It adds
`X-Real-IP`, `X-Forwarded-For` and `X-Forwarded-Proto` (believing nginx's only from this machine),
refuses bodies over 64 KiB (413) and chunked bodies (411), drops a WebSocket with no traffic either
way for 10 minutes, and answers 503 with a short page while an instance is stopped, failed or not
answering. An unknown name answers 404.

**The console API** `/fleet/api/v1/`: every route of section 9, plus

| Method | Route | Does |
| --- | --- | --- |
| POST | `login` | `{token}` (`--auth token`): the session cookie; under `--auth archisource` 400, the ArchiSource session is used instead |
| POST | `logout` | ends the session |
| GET | `session` | `{ok, who, auth}` or 401 with `auth` |
| POST | `instances/<name>/default` | `{default: true|false}`: the default instance (at most one) |
| POST | `instances/<name>/listing` | `{title?, public?}` |
| GET | `versions` | also `build: {running, log, last}`, the build's log for the console |
| GET | `host?history=none` | the host without its every-10-s history (task 190); `spark` (below) is always there |
| GET | `choices?version=<v>` | the match options' lists (map styles, ages, computer players) from a running game's rules, preferring one on `<v>`: `{from, version, choices, defaults}`; 409 when no game runs (task 190) |
| POST | `curfew` | `{rows}` or `{text}`: the curfew editor's check, as the admin page's (`rom_net::server::check_curfew`); not audited (task 190) |

`POST instances` answers 201 with `{name, ready, password, token}`, the only time those two are
shown; `token` and `password` rotations and `ticket` likewise return their secret once.
`POST instances/<name>/purge` needs `{confirm: "<name>"}`. Errors are `{"error"}`: 400 for a value
that cannot be used, 404 for no such instance, 409 for a refusal (with the limit or state that
stopped it), 502 when systemd failed.

Task 190 added to each instance in `GET instances`: `game` (the game's state as its manager last
said: `running`, `stopped`, `crashed`, …; read by the sampler and after every action) and `spark`
(the last 24 hours in 96 buckets of 15 minutes: `{at, cpu, mem, players}`, the processor's mean
and the memory's and players' peak); `GET host` has `spark` likewise. Under `--auth archisource`
`GET session` without a session also names `login`, the address of `--archisource-login`
(`https://…` or a path on the site), which the page links to.

**A change to the registry made outside the master** (`rom-fleet adopt` beside a running master,
found installing 0.167.0) reaches the router at its next request: every request first compares the
registry file's modified time and length with those of the last route build, and builds the
routes again when they differ.

**The manager** (`127.0.0.1:<port + 100>`, under `/s/<name>/admin/`):

| Route | Does |
| --- | --- |
| `GET admin/`, `admin.css`, `admin.js`, `art/…` | task 187's page, with the manager's bar (`manager.js`, `manager.css`) |
| `GET admin/login/ticket?t=…` | checks the console's ticket (HMAC-SHA256 over instance, expiry and nonce, keyed with `manager.key`; 60 s; once), sets the session, 303 to the page |
| `POST admin/api/login`, `logout`, `GET session` | the password sign-in (`admin.secret`) and the session, as task 187's |
| `GET admin/api/manager/state` | `{instance, game: {state, version, pid, seconds, lastExit, restarts}, versions, log}` (`log`: the last 50 lines while the game is down) |
| `POST admin/api/manager/game/start`, `game/stop`, `game/restart` | the game server alone; the page stays up |
| `POST admin/api/manager/upgrade` | `{version, force}`: refused during a match unless forced; when the match does not come up on the new version the old one is started again and the answer says why |
| `POST admin/api/manager/fresh` | `{confirm: true, options?}`: a new match in a fresh process: the game stops, its state folder moves to `instances/<name>/matches/<UTC date>`, it starts again |
| `admin/api/…` (the rest) | passed on to the game with `Authorization: Bearer <admin.token>`; while the game is down 503 `{error, game}`, and `log` answers the manager's own last lines |

The master calls the manager's routes with `Authorization: Bearer <manager.key>`.

### The console page (task 190)

`crates/rom-fleet/page/console.{html,js,css}`, compiled in; the admin page's `admin.css` and art
come from `rom_net`, so both pages look alike. Plain script, nothing from elsewhere; it builds the
page with `textContent` only and passes the answers' strict `Content-Security-Policy`.

- **Sign-in:** the login token (`--auth token`), or under `--auth archisource` a link to its login
  page and "Try again".
- **Instances:** name with its badges (default, public, adopted) and title, version, the manager's
  and the game's state, players, phase, game time, processor against the quota, memory against the
  limit, disk and a 24-hour sparkline (processor cyan, memory gold); rows for all instances, the
  host and the rest of the host. Polled every 10 s.
- **An instance** (select its row): start, restart and stop its manager; start and stop its game;
  Open admin (the window opens on the click, then follows the 60 s ticket); a new page password and
  a new access token, each shown once in a box with Copy, kept only in the page's memory until
  hidden or signed out; title and public; the default flag; another version, with "even during a
  match"; archive, restore and purge (a confirmation, then the name typed); the log.
- **New instance:** name, title, version, limits, public; the match left to its page, a preset, or
  the options (the lists from `choices`, the admin page's curfew editor, "Save as preset").
- **Versions** (remove an unused one; build a tag with its live log), **Presets** (use, edit,
  delete) and **Audit**.

**The manager's page while its game is down.** The manager's bar hides the admin page underneath
while the game is not running (its calls would all fail) and shows one state: the game's state,
Start, the last log lines and Sign out; when the game answers again it tells the page to load
again. The manager marks the page it serves (`data-managed="fleet"`), and the page then says that
starting and stopping are on the manager's bar instead of the system's service manager.

**The launcher's public servers.** The Join form lists the public servers of a fleet host
(`GET <host>/s/`, `rom_net::fetch_public_servers`, over TLS for `https://`): title, name, version,
players and phase. Choosing one fills the address `https://<host>/s/<name>/`. The host is a
setting (`servers_host`, by default the official host). A server on another version than the
game is greyed, with the reason, and cannot be chosen.

### Files

```
~/ascension-fleet/
  bin/rom-fleet, bin/rom-<version>, bin/build-version.sh
  instances/<name>/instance.env   0600: ASC_VERSION, ASC_PORT, ASC_MATCH_ARGS, ASC_CURFEW,
                                  ASC_MEMORY_MAX, ASC_CPU_QUOTA, ASC_GAME (on|off),
                                  ASC_STATE_DIR (an adopted server's own folder)
  instances/<name>/admin.secret   0600, the page's password
  instances/<name>/admin.token    0600, the game's access token (--admin-token-file)
  instances/<name>/manager.key    0600, the key of tickets and of the master's calls
  instances/<name>/state/         the game's state folder
  instances/<name>/matches/       earlier matches (the game's --admin-archive-dir)
  archive/<name>-<UTC date>/      an archived instance's folder
  registry.sqlite                 0600
  presets.json                    the shared presets (the games' --admin-presets)
```

**What differs from sections 3 and 6, and why:**

- The access token reaches the game as a file (`--admin-token-file`), not as `ROM_ADMIN_TOKEN`
  in the environment, so a rotation needs no restart and the token is in no process's
  environment.
- systemd does not expand variables in `MemoryMax=` and `CPUQuota=`; the master sets them per
  instance with `systemctl --user set-property` (the template carries the defaults, 2 G and
  100 %). The manager reads `instance.env` itself, so the unit needs no `EnvironmentFile=`.
- `instance.port` may be NULL: an archived instance frees its port. The table also has
  `is_default` (with the partial unique index), `external` (adopted, still under its own
  service), `strip` and `archived_as`.
- The manager's port is the game's + 100 (7501–7599; 7500 for an adopted 7400).
- An instance's manager keeps the game's wanted state (`ASC_GAME`), so a manager restarted by
  systemd does not start a game the owner stopped. A game that crashes is started again at most
  three times in ten minutes; then it waits for "start" on the page. The unit keeps systemd's
  `StartLimitBurst`.

### Security

- Secrets (login token, admin passwords, access tokens, manager keys) are 256-bit values from
  the operating system in files of mode 0600, written through a new file and a rename. The
  registry keeps only the token's SHA-256. Every comparison is of digests, in constant time.
- Sessions (console and manager) are 32 random bytes from the operating system; only their
  digest is kept; cookies are `HttpOnly`, `SameSite=Strict`, limited to `/fleet/` or
  `/s/<name>/admin/`, `Secure` behind https, 12 h.
- Failed sign-ins, wrong tickets and wrong keys are limited per address: 5 a minute, then a wait
  of 30 s doubling up to an hour, during which even the right secret is refused (429).
- Every POST and DELETE from a browser needs the page's own `Origin` (or `Referer`), else 403.
- The login token comes from a file (refused when others can read it) or the environment, never
  a flag value. `init-token` prints it once.
- No answer and no log line carries a filesystem path or a secret: game and journal lines have
  the fleet, state and home folders replaced by names and other absolute paths by `[path]`;
  `key:` lines are masked. Errors from file operations name only their kind.
- No shell sees user text. Every command (`systemctl`, `journalctl`, `df`, `kill`, the game,
  `build-version.sh`) runs from an argument list. Match options are checked by type, range and
  character set before they reach `instance.env`; the curfew roster is read as the game reads it
  and passed as one argument; the tag for `build-version.sh` is checked against
  `^\d+\.\d+\.\d+$` (and again in the script).
- Answers carry a strict `Content-Security-Policy`, `X-Frame-Options: DENY` and `nosniff`.
- Every answer of the master, the router and the managers ends by shutting its write side and
  reading what the client still sends until it closes (at most 256 KiB or 2 s), so an early
  refusal (401, 403, 404, 413, 429) of a request whose body was never read reaches the client
  instead of a reset (found in the 0.167.0 release run; task 190).
- No root at run time: user units, ports above 1024, files in the home folder.

### Install on the server

1. **The binary** (on the host, about 4 minutes on 2 cores):
   ```sh
   cd <a checkout of the repository>/app && git fetch --tags && git checkout <release>
   CARGO_BUILD_JOBS=1 nice cargo build --release --locked -p rom-fleet -p rom-cli
   mkdir -p ~/ascension-fleet/bin
   install -m 0755 target/release/rom-fleet ~/ascension-fleet/bin/rom-fleet
   install -m 0755 target/release/rom ~/ascension-fleet/bin/rom-<version>
   install -m 0755 ../scripts/fleet/build-version.sh ~/ascension-fleet/bin/build-version.sh
   ```
2. **The units:**
   ```sh
   mkdir -p ~/.config/systemd/user
   cp ../scripts/fleet/ascension-manager@.service ../scripts/fleet/ascension-fleet.service \
      ~/.config/systemd/user/
   systemctl --user daemon-reload
   loginctl enable-linger "$USER"   # once, if user units must run without a login session
   ```
3. **The login token:** `~/ascension-fleet/bin/rom-fleet master init-token` writes
   `~/.config/ascension/fleet-token` (mode 0600) and prints the token once; keep it in a password
   manager. Running it again rotates it.
4. **The master:** `systemctl --user enable --now ascension-fleet.service`.
5. **Adopting `main`** (today's server, still running under `ascension.service` on port 7400 at
   `--path /`):
   ```sh
   ~/ascension-fleet/bin/rom-fleet adopt --name main --state-dir ~/ascension-server \
       --port 7400 --version <its version> --title "Ascension"
   ```
   It is registered without copying, flagged default, and the router reaches it at `/s/main/`
   and through the old `/ws` and `/status`. The command prints the new page password once. To
   move it in at a quiet moment: `systemctl --user disable --now ascension.service`, then "start"
   `main` in the console (`POST /fleet/api/v1/instances/main/start`); its manager runs the game on
   the same folder and port. Afterwards `serve.sh` and `ascension.service` can go.
6. **nginx, once (root),** right after `adopt` (the master must already listen on 18095, which is
   free on the host: 7400, 8080, 9090, 18080, 18081 and 18090 are taken; `main`'s manager will
   use 7500 once it moves in). The host's nginx today has `location /admin/`, `location = /ws`
   and `location = /status`, all to 127.0.0.1:7400. In one step:
   - **change** `location = /ws` and `location = /status` to `proxy_pass http://127.0.0.1:18095;`
     (blocks below): the router sends them to the default instance, `main`, still on port 7400;
   - **add** the map (in the `http` context, for example
     `/etc/nginx/conf.d/ascension-fleet-map.conf`) and `location /s/` and `location /fleet/`;
   - **keep** `location /admin/` → 7400 while `main` runs under its own service: it is that
     server's own page (task 187), and `/s/main/admin/` answers 503 until `main` moves in;
   - **later, once `main` has moved in** (its game then runs under its manager with the token
     only, so its own `/admin/` answers 404): **remove** `location /admin/`; the page is
     `/s/main/admin/`, opened from the console. No other nginx change follows.
   - `location /ascension/admin/api/` (the old controller, 18081) stays until the console page
     (task 190) has replaced it.

```nginx
# http context
map $http_upgrade $connection_upgrade {
    default upgrade;
    ''      close;
}
```

```nginx
# server block: the fleet (task 189)
location /s/ {
    proxy_pass http://127.0.0.1:18095;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection $connection_upgrade;
    proxy_buffering off;
    proxy_read_timeout 900s;
    proxy_send_timeout 900s;
    client_max_body_size 64k;
}
location = /ws {
    proxy_pass http://127.0.0.1:18095;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection $connection_upgrade;
    proxy_buffering off;
    proxy_read_timeout 900s;
    proxy_send_timeout 900s;
}
location = /status {
    proxy_pass http://127.0.0.1:18095;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-Proto $scheme;
}
location /fleet/ {
    proxy_pass http://127.0.0.1:18095;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    client_max_body_size 64k;
    proxy_read_timeout 600s;
}
```

`proxy_read_timeout` is above the router's 10-minute idle limit, so the router decides when an
idle game connection ends; the long read timeout on `/fleet/` covers an upgrade that waits for
the new version to load. Then `nginx -t && systemctl reload nginx`.

### Tests

`crates/rom-fleet/tests/`: `router.rs` (HTTP and WebSocket through the router to a real `rom_net`
server that keeps the prefix and to one behind a stripping route, the admin page through a
manager with the forwarded protocol, the body limit, the default instance on `/ws` and `/status`,
503 when stopped, the idle WebSocket), `manager.rs` (the page, password and ticket sign-in, live
actions passed on with the token, a token rotation, the game stopped and started under the page,
a fresh match, the sign-in limit), `lifecycle.rs` (fake units and a fake host: create, files and
modes, admission refusals, the instance limit, ports, stop, start, a failed unit, the default,
rotations, archive, restore, purge; adopting a running server and moving it in), `console.rs`
(the API refused without a sign-in, then end to end with in-process managers: create, ticket,
a player joining through `/s/<name>/` and the default `/ws`, game stop and start, instance stop
and start, the listing, usage, versions, the log and the audit; and `--auth archisource` with a
fake `/api/me`).

Task 190 added to `console.rs`: the page and its files without a session, `game` and `spark`,
`choices` and `curfew`, `host?history=none`, the ArchiSource login link, an adoption beside a
running master reaching its router, and 150 rounds of refused POSTs with 24 KiB bodies (403, 401,
404, 413) that must each get their answer, never a reset. `rom-net`'s `listing` tests read a list
(plain and chunked) from a local host; the launcher's `servers` tests the rows and the greyed
reason.

**The local demonstration** (`rom-fleet master --no-systemd`, the managers as its children,
debug builds): two instances made through the console API (`alpha` and `weekend`, the latter with
a curfew), a game client (`rom client …/s/alpha/`) joining `alpha` through the router, the
instance's page opened with a console ticket, the game server stopped and started under the page,
and a new match ("Tuesday league": Solar, three people and a computer, a curfew, half pace) set up
through the page's API. Without systemd there are no cgroup figures, so the memory and processor
samples stay empty there; players, tick and disk are sampled.

- `img/189-manager-page.png`: `alpha`'s page through `/s/alpha/admin/` with the manager's bar;
  the page now names the address players join, `…/s/alpha/` (task 187's page showed the origin
  only).
- `img/189-game-down.png`: the game server stopped; the page stays up with its state and last
  log lines.
- `img/189-new-match.png`: the new match set up from the page, after the game's restart.
