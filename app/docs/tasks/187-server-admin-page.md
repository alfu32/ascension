# Task 187: `rom serve` publishes its own admin page, behind a password

The owner, 2026-11-30 (chat, verbatim): "the page that we have on the server .... we need the
server itself to publish it ... so that it is independent of the archisource runtime. the login
(access to that page) is based on password which is set with the server launch."

## What exists today

- **The controller.** A small Python controller (`~/ascension-admin/app.py` on the server) and
  a React page (`server.jsx`) hosted by a separate web runtime (ArchiSource). Copies, for
  reference only (do not commit them), are in:
  `/tmp/claude-1000/-home-alfu64-Development-rise-of-man/27c2b360-87db-40cf-bec9-ba7d69bfbe7f/scratchpad/t187/controller/`
  (`app.py`, `server.jsx`, `README.md`, `test_app.py`, `nginx-ascension.conf`).
- **The controller API (`/api/v1/…`):**
  - server status, start, stop and restart (through systemd);
  - metrics history;
  - match info, report, options and choices;
  - new match (stop, set the state folder aside, write options, start);
  - presets: list, save and delete;
  - join keys: list, issue, and withdraw unused ones (`rom keys`);
  - saves;
  - log (journalctl).
- **The page** is in the game's look: the HUD's gold-and-navy chrome, as SVG.
- **`rom serve`** (`crates/rom-net/src/server/`) already answers HTTP: `GET /status`, `/ws`.
  nginx proxies `/ws` and `/status` to it, and `/` to the public site.

## What changes

1. **The admin page.** `rom serve` serves it at `/admin/` with its API under `/admin/api/`, from
   files compiled into the binary: HTML, CSS, JS and the HUD's SVG art from `assets/hud/`.
   - It needs no other runtime, no build step at run time and nothing from a CDN.
   - Plain HTML, CSS and JS are fine; React is not needed. Keep the current page's look and
     sections.
2. **The password.**
   - **Setting it:** at launch, from `--admin-password-file <path>` or the environment variable
     `ROM_ADMIN_PASSWORD`. Not a plain command-line flag: it would show in the process list.
     Without one, `/admin/` answers 404 and the server says so once in its log.
   - **Login:** a login form; the password is compared in constant time. On success, a random
     session token in a cookie that is `HttpOnly`, `SameSite=Strict`, `Path=/admin/`, `Secure`
     when the request came over https (`X-Forwarded-Proto`), and lasts 12 hours. Add a logout.
   - **Failed logins** are limited per client address: 5 a minute, then a growing wait. Each
     one is logged without the password.
   - **Requests that change something** (POST) also need the session and the same-origin check.
3. **What the page does,** ported from the controller, in-process where the controller used
   systemd:
   - **Status:** phase, tick, speed, seats, connections, version, rules fingerprint, curfew
     state; the process's memory and CPU from `/proc/self` when available, with a short
     history.
   - **New match** with every `rom serve` match option, the same as the controller page,
     including factions, takeover and pace. The server saves the current match, sets its state
     folder aside (dated, as the controller did), and sets up the new match itself, without a
     process restart.
   - **Presets:** list, save and delete, kept in a JSON file in the state directory's parent
     (configurable). Ship the five slow presets from task 183 as defaults when the file does
     not exist yet.
   - **Join keys:** list, issue and withdraw unused ones (what `rom keys` does).
   - **Saves:** the list, and the set-aside matches.
   - **Log:** the server's own recent log lines, from a ring buffer of about 500 lines kept in
     memory.
   - **Match report:** the current report.
   - **Pause and resume, and "save now".** Start, stop and restart of the process stay with
     systemd.
   - **The curfew editor:** the same row model as task 186 (days as toggles with quick picks,
     From and To in UTC, any number of rows on the same day, a week strip). The roster is
     checked with `rom_match::curfew` through an API call, and errors are shown per row.
   - **The length estimate** and the "lean" hint from the controller page: port `gameHours` and
     `lengthText` with the task 183 measurements.
4. **Safety.**
   - No API answer contains a filesystem path, a key or the password.
   - Join keys are shown once when issued, as now.
   - Inputs are checked as the controller's `checked_options` does: lists of allowed values,
     ranges, the faction list.
   - The admin routes never block the simulation loop. They talk to it the way `/status` does.

## Crates

`rom-net` (the server and its HTTP, the admin module, its tests), `rom-cli` (the
`serve` arguments). `rom-match` only if setting up a new match in-process needs a helper there.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests.
- **Hashes:** playthrough and ascension unchanged.
- **Tests** (rom-net):
  - no password means 404;
  - a wrong password is refused and rate-limited;
  - with a session, the status answers;
  - without one, every API route answers 401;
  - a POST without the session cookie or with a foreign Origin is refused;
  - a new match through the API sets the old one aside and starts the new one with the given
    options;
  - presets round-trip;
  - the curfew check returns per-row errors;
  - keys issue and withdraw.
- **Screenshots** `docs/img/187-*.png` of the page served by a local `rom serve`, taken with a
  headless browser if one is available, otherwise described. Open each with Read:
  - login;
  - status;
  - the new match form with the curfew editor.
- **The report** includes the exact launch line and the nginx `location /admin/` block, so the
  orchestrator can switch the server over and retire the ArchiSource page.
