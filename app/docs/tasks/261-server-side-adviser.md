# Task 261: The opt-in adviser keeps an away player's domain running on the server

Owner, chat 2026-12-30 (issue #258): "when they get out of the game nothing should happen ( no automated build
or dence ) unless they do opt in for an automatic adviser for the domain."

Runs after task 260 (open worlds), which makes an away player's domain idle.

## Read first

- `app/docs/tasks/193-computer-assisted-affairs.md` and `crates/rom-ai` (`Assistant`: civilian
  and defence affairs, ordinary orders, the reserve, hand-off of what the person ordered).
- `app/docs/tasks/260-open-world-slots.md` and `app/docs/network.md` ("Open worlds").
- `crates/rom-net/src/server/` (seats, journal entries, how the server submits orders for a seat a
  computer plays) and `crates/rom-app` (the HUD's ASSISTANT panel, task 193).

## Today

The assistant runs only inside the person's own game (client-side) and issues ordinary orders. It
stops when the game closes, so in an open world (task 260) an away domain does nothing.

## Change

1. **Opt in from the HUD.** The ASSISTANT panel gets a choice "While I am away", in an open-world
   (or drop-in) network match only, with the same two affairs as today: **civilian** (economy,
   building, traders, research, new cities when ticked) and **defence** (militia, intruders in
   the territory, repairs, towers). Each is off by default. The choice goes to the server in a
   new message (`C → S AwayAdviser { civilian, defence, new_cities }`), and the server stores it
   with the seat, so it lasts across reconnects and server restarts.
2. **The server runs it.** While the seat's person is disconnected and has opted in, the server
   runs `rom_ai::Assistant` for that player with those affairs, and submits its orders as
   ordinary orders of that player through the journal (hard rule 3: one way in). It runs at the
   pace of the easiest computer player (task 182's order budget), so an away domain never plays
   better than a present one. It stops the moment the person reconnects, and the client's own
   assistant settings apply again.
3. **Nothing else plays it.** With no opt-in, task 260's rule stands: the away domain is idle.
4. **Visible.** The seat list (admin page, server window, `/status` seats) shows "away · adviser"
   or "away · idle". In the match, others see nothing special: the domain's orders look like
   anyone's.
5. **Drop-in matches** (238, not open world) keep their takeover profile. The adviser applies to
   open worlds only, unless the setup says otherwise. Keep it simple: open worlds only.

## Determinism

The assistant runs on the server, the leader, and only its orders enter the journal, so followers
replay them like any order. Add a test: an open world, one player opts in to civilian affairs and
disconnects. Over 12 000 ticks the server journals orders for that player (their gatherers keep
gathering and a building is placed), and a follower's hash matches the server's. A second player
without opt-in issues no orders. Run it twice and compare state hashes.

## Crates

`rom-net` (message, stored setting, running the assistant for away seats), `rom-ai` only if the
`Assistant` needs a constructor usable without a client, `rom-app` (HUD choice). Update
`app/docs/network.md`.

## Done when

The gate is green, the test above passes, and the existing assistant tests still pass. Screenshot
(game window only): the ASSISTANT panel with "While I am away".
