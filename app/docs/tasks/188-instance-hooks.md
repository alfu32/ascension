# Task 188: Instance hooks for the fleet (fleet phase 1)

The owner, 2026-11-30: many game servers on one host, run by a long-running companion. The
spec is `app/docs/server-fleet.md`; read it whole, especially sections 2a, 5, 7, 11 and 12.

This builds on task 187 (the admin API in `rom serve`, with token access and relative page
paths).

## What changes

1. **`GET /admin/api/process`** (token or session): process figures for the fleet:
   - resident memory and peak (`/proc/self/status`), CPU time (`/proc/self/stat`);
   - uptime;
   - the state folder's size, computed at most every 5 minutes;
   - version and rules fingerprint.
   On a system without `/proc`, the fields are null.
2. **A live curfew change.** `POST /admin/api/curfew` with a roster changes the curfew of a
   running match.
   - It goes through a journalled host order: either a new `Input::CurfewRoster(text)`, or the
     existing curfew order plus a roster entry. Followers, replays and saves must agree.
   - The new roster takes effect at once: the leader's next look decides on or off.
   - Save format: bump it if the roster can now change mid-match.
3. **Running behind a proxy.** `--path /s/x/` must work behind a proxy that strips the prefix
   and one that keeps it, for `/ws`, `/status` and `/admin/`. Test both with a small local proxy
   in the test, or explain why one form is enough. Record the rule in `docs/network.md`.
4. **A list of what applies live.** In `docs/network.md`, list the actions that apply live and
   those that set up a new match (from task 187's report).

## Crates

`rom-net`; `rom-match` and `rom-sim` only for the curfew roster order; `rom-save` if the format
changes.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests.
- **Hashes:** playthrough and ascension unchanged.
- **Determinism:** a match whose roster changes mid-way gives the same hash live, replayed
  from the journal, and after a save and load.
- **Tests:**
  - `process` answers only with a token or session;
  - the curfew change is refused without auth and with a bad roster.
- Report as AGENTS.md says.
