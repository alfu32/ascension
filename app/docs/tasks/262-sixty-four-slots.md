# Task 262: Up to 64 slots in a network world, measured

Owner, chat 2026-12-30 (issue #259): "we also would need more slots available, maybe even 32-64 if it is
doable".

Runs after tasks 260 and 263 (both touch `rom-net` and `rom-app`).

## Read first

- `app/docs/network.md`, `app/docs/server-fleet.md` (the VPS: 2 vCPU, 12 GB RAM), and
  `app/docs/performance.md`.
- `app/docs/tasks/260-open-world-slots.md`.
- Today's limits: `crates/rom-net/src/server/admin/options.rs` `MAX_SEATS = 8`,
  `crates/rom-app/src/launcher/simple.rs` `MAX_PLAYERS = 8`, the fleet's `choices`, and anything
  else with a hard-coded 8 (player colours, HUD lists, start placement).

## Change

1. **Measure first.** Write a headless bench, `rom bench-net` or a test under `crates/rom-net/
   tests` marked `#[ignore]`, that runs an open-world server with N slots on loopback, drops in N
   scripted clients (each runs a computer player through its connection, so orders really travel),
   and reports at N = 8, 16, 32 and 64 on the largest map style that holds them: mean and
   worst server tick time, the server's memory, the drop-in snapshot's size (compressed) and the
   time to send it, bytes per second per client, and whether every client keeps step. Record the
   results in `app/docs/performance.md`. The orchestrator re-runs it on the VPS.
2. **The limit.** Set the seat limit to 64 where the measurements allow it, otherwise to the
   largest N that keeps the server's mean tick within half its budget (25 ms at 20 ticks per
   second, speed 1) on this machine. Keep a single constant in `rom-match` used by the server,
   the admin page, the launcher and the fleet, not three copies.
3. **What breaks at many players.** Player colours: 64 colours that can be told apart (the
   palette is data if it is data today; keep the first eight as they are). HUD lists (scoreboard,
   diplomacy, chat recipients, the seat pick, the end report) scroll or page. Start placement fits
   64 planned sites on the map styles that allow that many, and the setup refuses map styles that
   cannot, naming the most the style holds. The server window and admin page list 64 seats.
4. **Cheap fixes only.** If a measurement shows a clear hot spot that scales with players (an
   O(players²) loop, say), fix it within this card. A larger performance problem gets reported
   with numbers for a follow-up card.

## Determinism

Raising the limit must not change the playthrough or ascension hashes. Add a 32-player open-world
scenario (headless, few ticks) to the double-run hash test.

## Crates

`rom-match` (the constant, setup checks), `rom-net` (bench, server), `rom-mapgen` (placement for
many slots), `rom-app` (launcher, HUD lists, colours), `rom-render` only for colours, and
`rom-fleet` (`choices`). Update `app/docs/network.md` and `app/docs/performance.md`.

## Done when

The gate is green, the bench has run at all four sizes with results in `performance.md`, and the
limit is set by them. Screenshots (game window only): a 32-player scoreboard and the seat pick
with many slots.
