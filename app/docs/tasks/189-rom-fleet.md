# Task 189: `rom-fleet`, the fleet service and router (fleet phase 2)

The owner, 2026-11-30: one long-running companion that creates, starts, stops, restarts and
upgrades game server instances, measures them, routes nginx traffic to them by path, and hosts
each instance's admin page so it never goes down with the instance. The spec is
`app/docs/server-fleet.md`; read it whole. The owner's decisions are in its section 12: only the
owner creates instances; public listing; 2 GB and one core; old versions kept; routing by path.

It builds on tasks 187 (the admin page and API in `rom serve`) and 188 (the instance hooks).

## What to build

A new crate `rom-fleet`, one binary with two modes (spec section 2a): `rom-fleet master` (one
per host: registry, managers' units, the router, the console API, usage, versions, audit, admin
tickets) and `rom-fleet manager --instance <name>` (one per instance: runs its `rom serve` as a
child, serves its admin page, does the process actions and forwards live ones). It depends on `rom-net` for HTTP and
WebSocket, and on nothing graphical. It covers spec sections 2–10:

1. **The registry:** `registry.sqlite` as in section 6, including `is_default`.
2. **The instances:**
   - the systemd template unit `ascension-manager@.service` (in `scripts/fleet/`); the manager
     starts its game server as a child process, so stopping the manager stops the game;
   - the lifecycle through `systemctl --user` (section 3), driven through a small trait so tests
     use a fake;
   - port allocation and admission (section 8).
3. **The router:**
   - `/s/<name>/…` to the instance, HTTP and WebSocket both ways;
   - `X-Forwarded-*` headers, a 64 KiB body limit, the idle timeout;
   - 503 with a short page when an instance is stopped;
   - the default instance for `/ws` and `/status`.
4. **The manager's page:**
   - serves task 187's page files at `/s/<name>/admin/`;
   - logs in through a short-lived ticket from the master (HMAC, 60 s, single use) or through
     its password, then a session cookie;
   - forwards `api/…` to the instance with the instance's token;
   - handles the process actions on its child game server itself: start, stop, restart,
     upgrade, start after a crash, a new match in a fresh process;
   - while an instance is down, shows its state and the last log lines.
5. **The console API** `/fleet/api/v1/` (section 9), behind the login chosen at launch: `--auth
   token` (the default: a login token from `--login-token-file` or `ROM_FLEET_LOGIN_TOKEN`,
   never a flag value; `rom-fleet master init-token` creates and rotates it) or `--auth
   archisource` (`GET /api/me` with the
   `ascension.fleet` permission). Keep both behind one trait, and test them with fakes. The
   console page itself is task 190.
6. **Usage figures** (section 7): cgroup figures through `systemctl --user show`, `/proc` for the
   host, samples in the registry with the stated retention.
7. **Versions** (section 4): `scripts/fleet/build-version.sh`, one build at a time, the tag
   checked by regex.
8. **Audit:** every console action is recorded.
9. **Moving today's server in** (section 10): a command `rom-fleet adopt --name main --state-dir
   <dir> --port <p> --version <v>` registers the running server without copying, flagged
   default.
10. **Public listing:** `GET /s/` returns the public instances as JSON (name, title, version,
    players, phase).

## Rules

- **No root** at run time. nginx is set up once by the owner; write the exact block into
  `docs/server-fleet.md`.
- **Secrets** (admin passwords, tokens) are files of mode 0600; the registry keeps only hashes.
  None appears in answers (except once at creation or rotation), logs or URLs.
- **The shell** never sees user text except the roster, passed as one quoted argument after the
  character check.

## Crates

New `rom-fleet` (and the root `Cargo.toml` workspace list); `scripts/fleet/`; the docs. Not
`rom-net`, unless a small public helper is needed.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests.
- **Hashes:** playthrough and ascension unchanged.
- **Tests:**
  - the router proxies HTTP and WebSocket to a real local `rom serve`, with and without
    `--path` stripping;
  - a stopped instance gives 503;
  - the default instance serves `/ws`;
  - with a fake systemd: lifecycle, admission refusals, port allocation;
  - the console API without auth is refused;
  - the companion page login, and its forwarding with the token;
  - adopting a running server.
- **A local demonstration.** `rom-fleet master` with two managers. A game client joins one through
  `/s/<name>/`, a new match is set up from the companion page, and the page stays up while the
  instance restarts. Screenshots `docs/img/189-*.png`, each opened with Read.
- **The report** includes the install steps for the server: the binary, the units, the nginx
  block, adopting `main`.
