# Task 238: Drop-in network games (no lobby, the match starts at once)

Owner, chat 2026-12-10: "players should be able to drop into a network game at any moment,
waiting lobby shouldt be needed in this case, the game starts right away. good for long games."

## Today (`app/docs/network.md`, "As built (task 86)")

- A server opens a **lobby**: seats, races, ready, then a countdown or the host's start.
- **Joining late** exists in part: a key holder may take a human seat a computer is playing
  because nobody took it at the start. A seat whose person dropped goes to a computer after the
  disconnect policy, but only its own seat token can take it back.

## Change: a "drop-in" match setting

1. **The setting.** A match option *Drop-in* (off by default): `rom serve --drop-in`, the
   integrated host's setup screen ("Run a server"), the fleet's new-match options and its
   `choices` list, and the match settings sent to clients. Saved with the server's match so
   `--resume` keeps it.
2. **No lobby.** With drop-in, the match starts as soon as the server has set it up. Every human
   seat nobody holds is played by a computer player (the takeover profile) from tick 0. There is
   no ready, no countdown and no host start.
3. **Dropping in.** A person with a key connects at any moment:
   - The client shows the seats that are free to take: each one's race, age, score and its
     cities. The person picks one; with one free seat the pick is skipped.
   - The computer leaves the seat, the person gets the snapshot, and plays at once, as in
     today's late join. Every player sees a notice ("<name> joins as <race>").
   - A defeated or ascended seat is not offered. With no free seat the server refuses with
     "match full".
4. **A taken seat stays taken** (owner, chat 2026-12-10: "once a seat taken it remains taken,
   the admin however can free the place after some inactivity time that depends on the speeds of
   the game").
   - A person who leaves keeps their seat. The disconnect policy plays it as now, and their seat
     token always takes it back. It is never offered to anyone else by itself.
   - **The admin may free it** once the seat has been inactive long enough. Inactive means no
     order from that seat, connected or not. The admin is the server console (`rom serve`), the
     fleet's instance page, or the integrated host.
   - The time is counted in **game time**, so it follows the game speed: setting
     `seat_free_after` in game minutes (default 30 game minutes = 36,000 ticks; at speed 2 that
     is 15 real minutes). It is a server option (`--seat-free-after <game minutes>`) and a fleet
     match option.
   - Before then the admin's "free seat" is refused with the time still to wait. The admin's seat
     list shows each seat's inactive time.
   - A freed seat is offered to newcomers like any computer-held seat. The old seat token then no
     longer takes it; that person may drop in to another free seat.
5. **The match runs on with nobody connected.** It is not paused while no person is connected,
   and it keeps its autosave. *(Open point for the owner:* should a drop-in match end only by
   victory or by the operator, so that "no human left" does not apply? The card assumes yes:
   anyone may still drop in.*)*
6. **The client.** The launcher's join path goes straight to the seat pick, then the match, with
   no lobby screen for a drop-in server. The server list (`GET /s/`, `/status`) shows "drop-in"
   and the number of free seats.

## Crates

`rom-net` (server phase, seat hold, free-seat list, protocol additions), `rom-cli` (`rom serve`
options), `rom-app` (join path, seat pick, host setup option), `rom-match` only if the setup
carries the flag, `rom-fleet` (new-match option and `choices`). No simulation change: the
computer leaving a seat is today's takeover in reverse. Protocol changes are listed in
`docs/network.md`'s "As built" (no backward compatibility needed).

## Done when

The gate is green. An in-process network test with a drop-in server starts with no client
connected and plays 600 ticks. A client then drops in, picks a seat, and stays in step (the
hashes match). A second client takes a seat the admin freed after its inactive time; an earlier free is refused, and the seat's own token still takes it back before that. A third is refused with
"match full". The existing lobby tests still pass. Screenshots (game window only): the seat pick
and the joined match.

Owner, chat 2026-12-10; issue #238. Runs beside task 237 (no shared crate) once task 233 is
merged (233 touches `rom-net` and `rom-app`).
