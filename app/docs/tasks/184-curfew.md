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

**The HUD.** Owner, 2026-11-29 (verbatim): "curfew should also be clearly displayed on the
game screen ( maybe on the top part of the HUD ), it should display the start time and end time
of the current curfew period and maybe also the time remaiing from the curfew, when not in
curfew it should display the upcoming curfew time and the time remaining. curfew start and end
should be announced also by sound both 5 minutes before and at the start time."

- **A curfew panel in the top part of the HUD**, shown whenever the match has a roster. It is
  part of the HUD's vector artwork, in the same style (`docs/hud.md`).
  - **During curfew:** it is clearly marked as on, with the period's start and end and the time
    left, for example "CURFEW · Tue 22:00 – Wed 07:00 UTC · 3 h 12 min left".
  - **Outside curfew:** "Next curfew · Tue 22:00 – Wed 07:00 UTC · in 5 h 40 min".
  - Times are in UTC. The time left counts in hours and minutes, and in minutes and seconds
    under ten minutes.
  - It does not cover the top bar's resources or the rankings.
- **Sound.** A curfew sound plays 5 minutes before a curfew starts, at the start, 5 minutes
  before it ends and at the end, each time with a text notice:
  - "Curfew starts in 5 minutes";
  - "Curfew has started — no attacks until 07:00 UTC";
  - "Curfew ends in 5 minutes";
  - "Curfew is over".
- **Sound files.** Use the game's existing sound system (`rom-audio`, the event-sound rows).
  The start and the end have two distinct sounds, and the 5-minute warnings use the same two,
  quieter. Author new sounds, or pick existing ones that fit, under the licence rules in
  AGENTS.md.
- **The clock and the warnings.**
  - The countdown and the warnings come from the roster and the UTC clock on each player's
    machine: they are presentation, not simulation.
  - The switch itself is still the host's journalled order.
  - If the clocks differ, the HUD shows the state the match is in and the next change the
    roster predicts.
- **Elsewhere.** The match setup summary and the match report list the roster.

## Where

- `rom-sim`: the curfew state, the host order, the harm checks, and its scenario test.
- `rom-match`: the leader compares the roster with the clock; parsing the roster is pure, with
  tests.
- `rom-net`: the option and the order in the protocol.
- `rom-app` and `rom-render`: the setup form, the lobby, the HUD curfew panel. `rom-audio`
  and the sound data: the curfew sounds.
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
  - the leader's clock decision (given UTC instants) switches at the right minute;
  - the panel text and the four sound cues fire at the right instants (given UTC instants).
- **Screenshots** `docs/img/184-*.png`, each opened with Read:
  - the setup form with a roster;
  - the curfew panel during a curfew, and outside one with the countdown to the next.
- Report as AGENTS.md says.
