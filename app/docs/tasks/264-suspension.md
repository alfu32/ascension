# Task 264: Suspension, a lighter penalty than a ban

Owner, chat 2027-01-01 (issue #261): "we should possibly have a lighter penalty : suspension. the player is
suspended ( access denied, assets frozen, doesnt gather resources anymore, can enter the game and
watch )". Owner's answer (2027-01-02): a suspended player's assets are **protected both ways**.
They cannot be harmed and cannot harm anyone, like a personal curfew, so the player comes back to
the domain they left.

## Read first

- `app/docs/network.md`: "Open admission (task 263)" (kick, ban, `server.db` `net_ban`, the
  admin API, console commands, the server window, the fleet's instance page), "Open worlds
  (task 260)", "The away adviser (task 261)", and the journal entries table.
- `crates/rom-sim/src/curfew.rs` (`World::may_harm`, `spared`: the curfew already blocks harm
  between players; a suspension is the same rule for one player), `crates/rom-sim/src/victory.rs`
  (`OrdersClosed`), and the open-world entries in `crates/rom-sim/src/open_world.rs`.
- `crates/rom-net/src/server/hub.rs` (bans, seat holding, away labels, the adviser),
  `crates/rom-net/src/server/admin/`, `crates/rom-cli/src/net_cmd.rs`,
  `crates/rom-app/src/net/` (play, server window) and the HUD network line.
- `AGENTS.md` hard rules 1 and 3.

## Change

1. **Suspend from every admin place the ban is in:** the admin page (Suspend in the seats
   table, with hours and a reason; a Suspensions list with Lift), the console (`suspend N
   [hours] [reason]`, `suspensions`, `unsuspend <id|all>`), the server window (Suspend 24 h,
   Lift suspensions) and the fleet's instance page through the forwarded admin API. Without
   hours it lasts until lifted. Suspensions are kept in `server.db`, survive `--resume` and a
   new match's carry-over like bans, and end by themselves when their time is up. Any network
   match may suspend a player, not only an open world.
2. **One way in.** The server journals `Entry::Suspended { player }` when a suspension starts,
   and `Entry::Unsuspended { player }` when it is lifted or runs out. These are server entries
   applied on the next tick, as the slot entries of task 260 are. The wall-clock decision is the
   server's; every follower applies the same entries at the same tick.
3. **In the simulation, a suspended player is frozen** (a set of suspended players in the world,
   hashed and saved; bump the save format). Their status stays Playing.
   - **No orders:** every order is refused (`SimError::Suspended`, worded "this player is
     suspended"). Queued and current orders are dropped when the suspension starts, and units
     stand where they are.
   - **No economy:** no gathering, income or trade pay, and no training, research or
     construction progress. Queues and sites are kept paused, not cancelled, and no upkeep is
     charged while frozen. Everything resumes where it stood when the suspension ends.
   - **Protected both ways:** `may_harm(a, b)` is false when `a` or `b` is suspended. This covers
     every kind of harm that goes through that rule or should: weapons, capture and conversion,
     bombardment, the inhibitor's arrival strike, ascended destruction, and the capital hold.
     Check each path that takes a building or unit from a player and make it respect the rule.
     A suspended player's units do not acquire targets, and enemies do not acquire them.
   - Victory checks skip a suspended player. They are not defeated while frozen, and their land
     still counts as theirs. The away adviser (task 261) does not run for them. In an open
     world the admin cannot free a suspended seat, and time suspended does not count as away
     time.
4. **The suspended person may watch.** They connect with their seat token as usual and see the
   match live. Every order they try is refused in words. The HUD network line reads "Suspended
   until <UTC date and time>: <reason>" (or "Suspended: <reason>" with no end), and the seat
   list shows "suspended". Chat stays open to them unless the operator also kicks them.
   Everyone sees a notice when a player is suspended or the suspension is lifted, with the
   player's name and no reason.
5. **The network document** gains a "Suspension (task 264)" section, the protocol and journal
   rows, and the console commands.

## Determinism

Add a double-run scenario test: two players fighting. Player 1 is suspended mid-fight: their
income stops, their queue pauses, and neither side takes damage from the other from that tick.
Then they are unsuspended and everything resumes. Run it twice and compare state hashes, with a
follower in step. The playthrough and ascension hashes must stay 5989ce341ce8ecc4 /
00df060b52519274 (nothing changes without a suspension).

## Crates

`rom-sim` (the frozen state, entries, harm rule), `rom-match` if the entries pass through it,
`rom-net` (admin actions, storage, expiry, journal), `rom-cli` (console commands), `rom-app`
(HUD line, refused orders, server window), `rom-fleet` (instance page). Update
`app/docs/network.md` and `app/docs/database.md` (the save format).

## Done when

The gate is green, the scenario test passes, and the duel stays 20–0 with mean 37 419 (no
change when nobody is suspended). An in-process network test: the admin suspends a connected
player for 1 hour. Their orders are refused and the notice reaches everyone. Their gatherers
stop and an enemy's attack does them no harm. A `--resume` keeps the suspension. Lifting it
resumes play. An expired suspension (a short duration in the test) ends by itself. Screenshot
(game window only): the suspended player's view with the HUD line.
