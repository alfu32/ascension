# Task 184: Curfew, a weekly roster of hours without attacks

The owner, 2026-11-29, in chat (verbatim): "network games, we need to introduce a system of
curfew ( especially usefull for long games ) where attacking will be prohibited between
specified time intervals. I'd use a weekly roster to specify the curfew intervals, times given
in UTC."

## Rules (decided here; the owner may correct)

**The roster.**
- A match setup option `curfew`: a weekly roster of intervals in UTC, for example
  `mon-fri 22:00-07:00; sat,sun 00:00-10:00`.
- An interval may cross midnight. Empty means no curfew, the default.
- The launcher's setup form, the network lobby and the server controller all show and edit it.

**During curfew, no player may harm another player.**
- Attack orders against another player's units or buildings are refused, with a message.
- Units, towers and ships do not choose targets of another player.
- Projectiles already in flight do no damage to another player when they land.
- Capture, conversion, bombardment, orbital strikes and boarding are refused in the same way.
- Everything else continues: moving (into enemy land too), gathering, building, research,
  training, trade, diplomacy and claiming bodies. Hunting animals and clearing forests also
  continue.
- Computer players obey the same rules; the simulation enforces them.

**The clock.**
- The simulation never reads a clock (AGENTS.md rule 1).
- The match's leader (the host: the dedicated server, or the app in a local or hosted match)
  compares the roster with its UTC clock. When curfew starts or ends, it enters a host order
  that switches curfew on or off.
- The order goes into the journal and saves like any order, so followers, replays and loaded
  saves agree.
- The switch follows the clock even while the match is paused.
- After a load, the leader sends the current state at once.

**The HUD.**
- During curfew, a line under the top bar: "Curfew until Tue 07:00 UTC — no attacks".
- Ten minutes before a curfew starts, a notice: "Curfew starts at 22:00 UTC".
- The match setup summary and the match report list the roster.

## Where

- `rom-sim`: the curfew state, the host order, the harm checks, and its scenario test.
- `rom-match`: the leader compares the roster with the clock; parsing the roster is pure, with
  tests.
- `rom-net`: the option and the order in the protocol.
- `rom-app`: the setup form, the lobby and the HUD line (or `rom-render` if the HUD line is
  drawn there).
- `rom-cli`: `--curfew "<roster>"` for the dedicated host.
- The server controller (`~/ascension-admin`) is the orchestrator's part after release.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests.
- **Hashes:** the playthrough and ascension hashes are unchanged; there is no curfew in them.
- **Determinism:**
  - a scenario with curfew orders, run twice, gives the same state hash;
  - a journal replay gives the same hash as the live run.
- **Tests:**
  - the roster parser handles intervals across midnight and across Sunday into Monday, and
    refuses bad input with a clear message;
  - during curfew:
    - an attack order on another player is refused;
    - a tower does not fire;
    - a projectile already in flight does no damage;
    - gathering and moving continue;
  - after curfew ends, attacks work again;
  - a computer player submits no attack during curfew;
  - the leader's clock decision (given UTC instants) switches at the right minute.
- **Screenshots** `docs/img/184-*.png`, each opened with Read:
  - the setup form with a roster;
  - the HUD line during curfew.
- Report as AGENTS.md says.
