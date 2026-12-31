# Task 260: Open-world network games: empty slots, idle when away, defeated players ejected

Owner, chat 2026-12-30/31 (issue #257):

> "i want to be able to have an open-world style of the network game, the game starts
> immediately, only when a player takes an open slot the player will become visible/interactive
> with the world, when they get out of the game nothing should happen ( no automated build or
> dence ) unless they do opt in for an automatic adviser for the domain. [...] the world should
> stay open, when player is defeated, they get ejected and their slot becomes free to be taken by
> another player ( since they dont have any more assets )."

Owner's answers (2026-12-31): an open world **never ends**. It runs until the operator stops it:
neither "no human left" nor an ascended win ends it, and an ascended winner is announced while
the world goes on. Access is open, and the world is listed in the launcher (task 263, not this
card).

This card covers the world rules and the seats. The server-side adviser is task 261, 32–64 slots
are task 262, and open admission is task 263.

## Read first

- `app/docs/network.md`: "As built (task 86)", the "Drop-in" row of the protocol table and
  "Drop-in matches (task 238)". This card builds on 238's drop-in mode.
- `app/docs/tasks/238-drop-in-network-games.md`
- `app/docs/world-model.md` (home planets, start placement) and `AGENTS.md` hard rules 1, 3 and 9.
- Code: `crates/rom-match/src/setup.rs` (`place_start`), `crates/rom-mapgen/src/lib.rs`
  (`place_starts`) and `universe.rs` (`StartPlacement`), `crates/rom-sim/src/victory.rs`
  (`EndReason`, the end rules), `crates/rom-net/src/server/` (drop-in seats, takeover and
  disconnect policy).

## Change: an "open world" match setting

1. **The setting.** An *Open world* match option, off by default, that implies drop-in:
   `rom serve --open-world`, the integrated host's setup, the "Run a server" form, the server
   admin page's new-match options, the fleet's new-match options and `choices`, and the match
   settings sent to clients. It is saved with the match so `--resume` keeps it.
2. **Empty slots.** The match starts at once with no lobby, as in drop-in. A slot nobody has taken
   is a **dormant** player: no units, buildings, territory, score row or vision. Nobody sees it,
   and nothing plays it. No computer takes a free slot in an open world. Computer players named in
   the setup's `--ai` remain ordinary seats of their own.
3. **Start sites planned before play** (hard rule 9). When the map is made, the generator plans a
   start site for **every** slot of the setup on the slot's home (its race's home planet, or the
   shared planet), with the same spacing and fairness rules as today's starts, and saves the
   sites with the world. A dormant slot's site holds nothing.
4. **Taking a slot.** When a person drops in to a free slot, the server journals an entry
   (`Entry::SlotTaken { player, site }` or similar; it is a server entry, not a client order,
   like the takeover entries). Every follower applies it deterministically: the player becomes
   active with the starting town (`place_start`'s units and buildings, the world's starting age,
   starting resources and technology) at the first planned site of its home that is free. "Free"
   means no other player's building stands on its footprint or within the start's spacing radius.
   Sites are tried in planned order. If none is free, use the nearest free ground found by the
   start placer's own search, run on the world as it stands at that tick, deterministically. If
   there is still none, refuse with "no room for a new start on <home>". Every player sees
   "<name> enters the world as <race>".
5. **Away means idle.** In an open world, a person who disconnects keeps the slot, and *nothing*
   plays it: no takeover, no automatic build or defence. Their units only do what the simulation
   already does by itself (finish queued orders, fight back on their stance), and they can be
   attacked; the curfew (task 184) still applies. The opt-in adviser that changes this is task
   261. Task 238's inactivity rules stay: after `seat_free_after` the admin may free the slot, and
   a player may vacate it. A **freed or vacated** slot in an open world keeps its domain idle
   under nobody. Its token may reclaim it while it is still free. A newcomer who takes it
   **takes over that domain**, because it still has assets; only a defeated slot is reset (6).
6. **Defeat ejects.** When a player of an open world is defeated (the existing defeat rule), the
   server tells their client ("You were defeated. Your slot is open again."), ends the session,
   and journals `Entry::SlotReset { player }`: the player becomes dormant again (score,
   technology, age, resources and tallies cleared; leftover projectiles and corpses stay as the
   simulation leaves them), and the seat token is withdrawn. The slot is offered to newcomers at
   once. The defeated person may drop in again to any free slot.
7. **Never ends.** In an open world, `NoHumanLeft` and the other end rules do not end the match.
   An ascended win is announced to everyone ("<name> has won as <good or evil>") and recorded in
   the report. The ascended player stays and the world goes on. Only the operator stops it.
8. **Seat list and status.** The drop-in seat pick lists free slots by race and home, and says
   whether a slot is fresh or holds an abandoned domain (its age, score and cities, as in 238).
   `/status` and the server list show `open_world`, free slots and active players. Dormant players
   are left out of the HUD's scoreboard, diplomacy and chat lists, and the match report.

## Determinism and saves

New world state (dormant flag, planned sites, the two entries) is hashed and saved: bump the save
format. Add a scenario test that runs twice and compares hashes: an open world of 6 slots, 3
taken at different ticks, one defeated and reset, one taken again after the reset. The existing
playthrough and ascension hashes must stay unchanged, because nothing changes when the option is
off.

## Crates

`rom-sim` (dormant players, the two entries, end rules), `rom-mapgen` (planned sites),
`rom-match` (setup flag, applying entries, `place_start` at a site), `rom-net` (open-world seats,
no takeover, ejection, `/status`), `rom-cli` (`rom serve --open-world`), `rom-app` (seat pick
labels, defeat message, hiding dormant players, host setup option), `rom-fleet` (new-match option
and `choices`). Update `app/docs/network.md` ("Open worlds (task 260)" and the protocol table)
and the match-end paragraph of `app/docs/world-model.md` or wherever the end rule is described.

## Done when

The gate is green. An in-process network test with an open-world server starts with no client
connected and plays 600 ticks, and no player has any entity. Client A drops in, and its start
appears with matching hashes on a second client B. B takes another slot. A disconnects, and after
6 000 more ticks A's units have issued no new orders. A is defeated in a scripted fight: the
server sends the defeat message, the slot is offered again, and a third client C takes it and
gets a fresh start. The match is still running after every human leaves. The lobby and drop-in
tests still pass. Screenshots (game window only): the seat pick of an open world, and a newcomer's
start beside an older city.
