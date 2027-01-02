# Network play

The owner (2026-11-18): "I want to be able to run the game separately as client or server on
separate machines but also integrated, both on the same machine. The server should run from the
command line (an Oracle free VPS, 12 GB RAM, 2 vCPU). The server should emit unique keys that
clients will use for authorisation; one key can be used only once. On the VPS an nginx with
https certificates exposes the internal game server (standard practice), so the client should be
able to do http or https. We'll need a simpler launcher (launch standalone, standalone with
server, client, server); the current launcher is reached through 'Advanced …'."

This document is the design; tasks 85–88 build it.

## Decisions

| Question | Decision | Who, when |
| --- | --- | --- |
| How machines stay in step | **Server-clocked lockstep**: every machine runs the same deterministic simulation; the server decides which orders run at which tick and sends them to everyone | orchestrator, from rules 1 and 3 |
| A player's connection drops | A match setting, chosen at world launch or server start: **pause then computer** (default: everyone waits up to 2 minutes, then a computer player holds the seat until the person returns), **keep playing, units idle**, or **computer at once** | owner 2026-11-18 |
| Who sets up a match on the VPS | **The server command line** (phase one). Later: a web-accessible world launcher/manager, then both command line and a host key | owner 2026-11-18 |
| Pause and speed | **Anyone may pause** (everyone is told who) and anyone may resume; **the host sets the speed** (the integrated host, or the server operator) | owner 2026-11-18 |
| VPS processor | Ampere ARM (aarch64). The server builds there with cargo; no window libraries needed | owner 2026-11-18 |
| Matches per server | One per server process (phase one) | orchestrator |

### Why lockstep

The simulation is deterministic and changes only through orders (rules 1 and 3), so the
cheapest correct design sends orders, not state: a few bytes per order instead of thousands of
entities per tick, and every machine computes the same world. The cost, accepted for phase one:
every client holds the whole world, so a modified client could see through the fog of war.
A server admits people in one of three ways (`--admission`, task 263, "Open admission" below):
**key** (the default for an ordinary match: one-time keys the host hands out keep strangers
out, for games among people who invite each other), **open** (the default for an open world:
anyone may take a free slot, the server is listed, abuse is held back by limits, kicks and bans)
and **password** (like open, with a password the host tells their players).

## Roles

| Mode | Window | Simulation | Network |
| --- | --- | --- | --- |
| Standalone | game | leader, in the app (as today) | none |
| Standalone with server (integrated host) | game + lobby | leader inside the app's own server thread; the app's player is a client over loopback | server listens; remote clients join |
| Client | game + lobby | follower | connects to a server URL with a key |
| Server, command line (`rom serve`) | none | leader | listens (behind nginx on the VPS) |
| Server, from the launcher | server status window | leader | listens; no local player |

**Leader**: runs the match as today: people's orders, computer players, colony governors,
planet surfaces made on first visit, `World::step`. It records a **journal** of everything that
changed the world before each step. **Follower**: applies the leader's journal for a tick, then
`World::step`. A follower never runs computer players or governors and never changes its world
any other way; its world therefore equals the leader's tick for tick.

## Who does what: server, client, shared

Asked by the owner (2026-11-20). In a network match the **server** is the leader and the
**client** is a follower; standalone, the app is both at once (it leads, with no network). The
integrated host ("Host a game") runs a server thread and a client in one process.

### Shared: the same code, built into both

Gameplay is written once. Both ends compile these crates from the same release and refuse to
play together unless the versions and the rules fingerprint match.

| What | Crate / data |
| --- | --- |
| Every game rule: units, buildings, combat, projectiles, research, ages, economy, market, territory, colonies, space travel, jumps and inhibitors, vision and fog state, victory, ascension | `rom-sim` |
| The rules themselves (definitions, stats, modifiers, constants), embedded in the binary; their hash is the rules fingerprint | `rom-rules` + `db/` |
| Building the match from its setup: maps, universes, star selection, start placement, planet surfaces from the universe recipe | `rom-mapgen`, `rom-match` (task 85) |
| The tick routine and the journal: `lead` (server) and `follow` (client) | `rom-match` |
| The save format, used for snapshots sent to joining or out-of-step clients | `rom-save` |
| The protocol messages (both ends speak the same types) | `rom-net` (task 86) |

### Server only (the leader)

| Responsibility | Notes |
| --- | --- |
| The match clock | steps at the match speed and waits for no one |
| Deciding what happens on each tick | collects every player's orders, overwrites `command.player` with the seat's player, submits them in a fixed order; what `World::submit` refuses goes back as `Rejected` |
| Computer players and colony governors | `rom-ai`; clients never run them in a network match (they receive their orders in the journal) |
| Planet surfaces made on first visit | from a client's `Visit`; journaled as `SurfaceAdded` |
| Broadcasting the journal | one `Turn` per tick to every client |
| Checking that clients stay in step | compares their hashes every 100 ticks; sends a snapshot on a mismatch |
| Admission | one-time keys, seat tokens, rate limits, version and fingerprint check |
| The lobby | seats, races, ready, start (host) |
| Pause, resume, speed | anyone pauses and resumes; only the host or operator sets the speed |
| Dropped players | the disconnect policy: pause, then a computer player holds the seat until the person returns |
| Chat relay | to all, or to allies only (filtered by team on the server) |
| Saving | autosave every N minutes and on stop; `--resume` after a restart |
| `GET /status` | version, seats, state |

### Client only (the follower and the window)

| Responsibility | Notes |
| --- | --- |
| Drawing everything | `rom-render`: planets, space, units, projectiles in flight, the sun's light, the HUD |
| Every screen and input | `rom-app`: launcher, lobby screen, camera, selection, the order palette, hover text, chat window and log, settings |
| Turning clicks into orders | sends `Order` and `Visit` to the server; shows `Rejected` refusals on the event line |
| Following the match | applies each `Turn`, then steps its own copy of the world; keeps only the link's jitter in hand (none on a quiet link, at most three turns), catches up when behind, asks for a snapshot when far behind |
| Showing its own player's view | fog of war, known systems, notices: computed by the shared simulation, shown for this seat only |
| Reporting its hash | every 100 ticks |
| Remembering how to rejoin | the seat token per server address, in the config folder |
| Network line in the HUD | latency and order delay, "waiting for …", who paused |

A client never changes its world except through the journal, never runs computer players, and
cannot save or load a network match (the in-match menu asks the server).

### What this means for future work

| A change to … | Is made in | Ships to |
| --- | --- | --- |
| Gameplay or balance (rules, data, simulation) | shared crates and `db/`, once | server and clients together (same release) |
| Computer-player behaviour | `rom-ai`, once | the server (and standalone games) |
| Graphics, HUD, screens, controls | `rom-app`, `rom-render` | clients only; the server need not update unless the version check requires it |
| Lobby, keys, relay, disconnect handling | `rom-net`, `rom serve` | the server (and the client's side of the protocol when a message changes) |

In phase one every release bumps the version, so in practice the server and the clients are
updated together.

## The journal (what a tick carries)

For tick `T`, in the order the leader applied them before stepping to `T + 1`:

- `Order(Command)`: every command `World::submit` **accepted** on the leader between two
  steps: people's, computer players', governors', requeued ones. Rejected commands are not sent
  (the sender is told, `Rejected`). Orders a step gives itself (idle workers sent to harvest,
  automatic attacks) are not in it: every world makes them alike.
- `SurfaceAdded { body, revealed_for: Vec<PlayerId> }`: a planet's surface made on first visit
  and whose terrain is revealed to those players: the visiting player for a camera visit, the
  owners of the ships bound there for a ship's visit. Followers expand the same body from the
  same universe recipe and add it.
- `Curfew(on)` (task 184): the leader's clock switched the curfew on or off ("Curfew" below).
- `CurfewRoster(text)` (task 188): the operator put a new curfew roster in force during play
  ("Curfew" below); the switch it calls for follows as its own `Curfew(on)`.
- `SlotTaken { player, site }` (task 260): a person took a free slot of an open world; the
  player wakes with its starting town at `site` ("Open worlds" below).
- `SlotReset(player)` (task 260): a defeated slot of an open world is dormant again, as fresh as
  when the world was made.
- `Suspended { player }` (task 264): the server suspended the player (its units' orders dropped,
  its domain frozen and protected; "Suspension" below).
- `Unsuspended { player }` (task 264): the suspension was lifted or ran out; the domain goes on.

Built in task 85: `rom_match::MatchCore` (`lead`, `follow`, `apply`), `Input`, `Journal`,
`Entry`; `World::record_accepted` and `World::take_accepted` in `rom-sim`; `rom_match::core`
documents the order of a tick. `rom replay-hash --seed N --ticks T [--universe]` is the
cross-machine check, and `rom --version` prints the rules fingerprint.

A camera visit to a planet without a surface is therefore an input, not a local change: the
client sends `Visit { body }`; the leader adds the surface at its next tick and journals it; the
client may draw the planet at once from its own expansion (render only), before the surface
arrives.

## Protocol

WebSocket. Text frames carry JSON control messages (serde); binary frames carry snapshots. The
server speaks plain `ws://` and listens on `127.0.0.1:7400` by default; on the VPS nginx
terminates TLS and forwards. The client accepts `http://host[:port][/path]` (→ `ws://…/ws`) and
`https://host[/path]` (→ `wss://…/ws`, rustls with the web PKI roots). `GET /status` answers
plain JSON (version, seats, state) for checks.

| Direction | Message | Meaning |
| --- | --- | --- |
| C → S | `Hello { protocol, version, rules, name, key \| seat_token \| password?, seat? }` | join with a one-time key, rejoin with a seat token, or (task 263) join an open server with neither, a password server with its `password` |
| S → C | `Welcome { seat, seat_token, lobby }` / `Refused { reason }` | reasons: unknown key, key used, version or rules mismatch, match full, too many attempts; task 263: `banned`, `too_many_slots` ("too many slots from your address"), `name_taken`, `name_not_allowed`, `wrong_password` |
| S → C | `Lobby { settings, seats: [{seat, kind, name, faction, ready, connected}] }` | sent on every change |
| C → S | `Choose { faction }`, `Ready { ready }`, `Start` (host only: start now, empty human seats played by computers) | lobby actions |
| S → C | `Start { setup, seat_players, speed }` | everyone builds the same match from it |
| C → S | `Order { seq, command }`, `Visit { body }` | the server overwrites `command.player` with the seat's player |
| S → C | `Turn { tick, entries: [journal entries] }` | one per tick, empty ones included, sent in order |
| S → C | `Rejected { seq, reason }` | an order the leader refused |
| C → S | `Hash { tick, hash }` every 100 ticks | the server compares with its own |
| S → C | `Snapshot { tick }` + binary frame (a save) | to a joining, returning or out-of-step client |
| both | `Pause { by }`, `Resume { by }`, `Speed { pct }` (host only) | pause and speed |
| both | `Chat { channel: all \| allies, text }` | relayed; allies filtered by team on the server |
| both | `Ping`/`Pong` | latency shown in the HUD |
| S → C | `Seat { seat, state: connected \| waiting \| computer \| idle }` | disconnect handling |
| S → C | `Suspension { suspended, until?, reason? }` | task 264: this seat's suspension, when it starts, when its person comes in while it lasts, and when it ends |

The handshake compares protocol version, application version and the **rules fingerprint** (a
hash of the embedded schema, seed and model files the rules are built from): a mismatch is
refused with both versions named. Both ends must run the same release.

**Timing** (task 113). The leader steps at the match speed and **does not wait for anyone**:
the match goes as fast as the server, not as the slowest client. Every person's game, the
integrated host's included, is a follower, so a click goes to the server, waits there for its
next tick, comes back in that tick's `Turn` and takes effect when the follower applies it:

- The server leads an order at its **next** tick: its hub wakes on every message and on every
  tick time, so an order waits 0–50 ms there at 100 % (25 ms on average), never a tick more.
- The follower applies each turn at its tick's time on the server's clock as seen through the
  slowest arrival of the last 3 seconds. The **turns kept in hand follow the measured jitter**:
  none on a quiet loopback or LAN, the spread of arrivals on a jittery link, at most 3 turns.
  When the jitter calms, the allowance falls by one tick per tick (an extra turn applied each
  tick) until it is back to the measure; when it rises, the follower holds still that long.
- A turn due before it arrives is applied **the moment it arrives**: the follower waits on the
  connection, not on a clock of its own, so no due tick is lost to its clock's phase.
- Far behind (a hitch, a snapshot reloaded) every turn due is applied, 20 per loop turn; more
  than 30 s behind, the follower asks for a snapshot. Pausing, resuming, a speed change, a seat
  waited for and a snapshot start the measure afresh (the server's clock starts afresh then).
- The person's orders leave as soon as the loop turn has read the click, before its steps; the
  order marker and a research's started state show at once, so the round trip does not feel
  like a missed click.

Expected order delay at 100 % (the order leaving to its effect on the clicking machine): the
server's wait (0–50 ms) plus the trip there and back plus the jitter allowance. On this machine
(loopback) about 30 ms on average and 60 ms at most (measured: 28 and 58 ms; 0.0.108 took 220
and 250 ms, keeping four turns in hand); on a LAN about the same; over a 50 ms internet link
(25 ms each way, some 10–20 ms of jitter) about 90–100 ms. With 80 ms of jitter injected the
follower keeps one to three turns in hand and orders take 125 ms on average (0.0.108: 320 ms,
five turns). A single-player match takes an order at its next tick (0–50 ms). The HUD's network
line shows both: "Online · 7 ms · orders 49 ms" (the latency of a ping, and the mean delay of
the last ten orders).

**A slow client** (a slow machine, a poor link) only slows itself: its turns arrive late or
bunched, so it keeps up to three turns in hand and its own orders take longer; it catches up
when it can, and more than 30 s behind it reloads the server's world from a snapshot. The other
players and the server do not wait for it (strict lockstep, `wait_for_clients`, is a test mode).

The measurement: `cargo test --release -p rom-app -- --ignored --test-threads 1 order_delay`
(a one-seat match on loopback, orders at random moments, 600 ticks, with and without 80 ms of
injected jitter; it prints the turns kept in hand and the order delays).

**Desync.** If a client's hash differs from the leader's at the same tick, the server sends a
snapshot and logs the tick and both hashes; the client reloads and goes on.

## The end of a match (task 117)

The end (`docs/ascension.md`, "How a match ends") is decided by the simulation, so the leader
and every follower reach it at the same tick and the clients learn of it through the turns like
any other state; each shows the same end dialog. The humans of a network match are the seats
people took when it started; a seat a computer took over later stays human.

Once the leader's world has ended, the server

- writes **`report.json`** beside `server.db` in its state folder (the same data as the report
  screen: the facts, every player's counters, standing and ranks, and the charts' points), saves
  the match (`autosave.rom`) and tells everyone "The match has ended";
- goes to the **finished** phase: `GET /status` shows `"phase": "finished"`, `end_tick`,
  `end_reason` (`no_human_left` or `last_standing`) and `ranking` (player, name, nation, human,
  standing, score and overall rank). It keeps serving `/status` and lets people reconnect with
  their seat tokens to see the report (`Lobby.phase` is `finished` too; clients join it as a
  match under way);
- **stops stepping** when no human is left; when humans are left it steps on while one of them
  chose **Keep playing** (`ClientMessage::KeepPlaying`, refused for anyone else) and is
  connected;
- **does not exit and does not reset itself**: the systemd service would restart it with
  `--resume` anyway (a resumed finished match is finished again), and a reset would throw the
  report away before people read it. A new match is started from the management page, which
  archives the state folder with the finished match and its report.

`rom report /var/lib/ascension/server.db` prints the ranking and the facts of the folder's match
(its latest save, with the seats' names).

## Keys and seats

- A **key** is 20 random bytes from the operating system, shown as 32 base32 characters in four
  groups, `XXXXXXXX-XXXXXXXX-XXXXXXXX-XXXXXXXX` (case, dashes and spaces are ignored when typed). The server stores only its SHA-256. One key admits one person once: the first
  successful `Hello` with it consumes it. It does not reserve a seat.
- On admission the client gets a **seat token** (random, stored hashed on the server, kept by
  the client in its config folder per server URL). The token, not the key, is used to rejoin
  that seat after a drop or a server restart.
- `rom keys add N` prints N new keys and stores their hashes in the server's state database;
  the running server reads it at every `Hello`, so keys can be added while a match runs (also
  under systemd, with no console). `rom keys list` shows unused and used counts, never keys.
- Failed `Hello`s are limited per address (behind nginx, `X-Real-IP` when the peer is
  127.0.0.1). Control messages are limited in size and rate.

## Server state

`--state-dir` (default `./rom-server`): `server.db` (SQLite: key hashes, seat tokens, seats,
the match settings, the current save's name) and `saves/`. The leader autosaves every N minutes
(default 5) and on `stop`. `rom serve --state-dir … --resume` continues the last match with the
same seats; returning players rejoin with their seat tokens.

## Sizes and costs

A `Turn` with no orders is about 30 bytes; at 20 ticks a second a client receives under 1 kB/s
when nothing happens. A snapshot is a save file (a few MB) sent once per join. The VPS runs the
leader (one simulation, the computer players) on one core.

## Deployment (VPS)

- Build on the VPS: `cargo build --release --locked -p rom-cli` (no window libraries). The
  binary is `target/release/rom`.
- Run: `rom serve --state-dir /var/lib/ascension --humans 2 --ai balanced:moderate --seed 7
  --universe …` (the match options of the advanced launcher), as a systemd service.
- nginx, inside the existing `server { … }` with the certificates:

```nginx
location /ascension/ {
    proxy_pass http://127.0.0.1:7400/;
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_read_timeout 3600s;
}
```

  Players then join `https://<your domain>/ascension/` with a key.
- Cross-machine check: `rom replay-hash --seed N --ticks T` prints the final hash of a leader
  run replayed by a follower; it must print the same on the VPS and on a player's machine.

## As built (task 86)

`rom-net` holds the protocol types, the server and the client side; `rom serve`, `rom keys` and
`rom client` are in `rom-cli`. Where the build differs from or adds to the design above:

| Item | As built |
| --- | --- |
| Messages | JSON objects tagged by `"type"`, one per text frame (`rom_net::protocol`). Journal entries are `{"order": {…}}`, `{"surface": {"body", "revealed_for"}}` `{"curfew": {"on": true}}` (task 184) and `{"curfew_roster": {"roster": "…"}}` (task 188); an empty `Turn` is about 40 bytes |
| Added, C → S | `Done { tick }` (strict lockstep only, below); `NeedSnapshot` (a follower out of step or far behind); `Save { name? }` (host); `Pong` (answer to a server `Ping`); `Visit` carries an optional `seq` so a refusal can name it |
| Added, S → C | `Denied { action, reason }` (speed, start or save by a non-host; lobby actions after the start); `Notice { text }`; `Bye { reason }` (the server stops, or the seat was joined from another connection) |
| Fields added | `Welcome.host`; `Refused.detail` (words, naming both versions); `Start.wait_for_clients` and `Start.snapshot` (a snapshot follows: the world is the snapshot's, not the one built from the setup); `Snapshot.bytes`; `Chat.from` and `Chat.seat` from the server; `Seat.wait_seconds` while waiting; `Lobby.phase`, `countdown`, `speed`; `SeatInfo.player`, `state`, `host` |
| Seat states | `open` (a human seat nobody has taken) besides `connected`, `waiting`, `computer`, `idle` |
| Host | a key added as a host key (`ServerHandle::add_keys(n, true)`: the integrated host's own seat) makes its seat the host. `rom serve` issues no host keys: the operator is the console |
| Joining late | a key holder may take a human seat a computer is playing because nobody took it at the start; the computer leaves it |
| Allies chat | delivered to the seats whose player is on the sender's team (every player is on its own team today, so only the sender sees it) |
| Strict lockstep | `ServerConfig::wait_for_clients` (tests only, not a `rom serve` option): the leader steps a tick only when every connected person's client has sent `Done` for it, so a match of client-side computer players repeats exactly. Real matches wait for no one |
| Snapshots | a `rom_save` file of the leader's world, built on the follower from the setup's universe recipe plus the save (`rom_net::Follower::load_snapshot`) |
| Silence | a connection that sends nothing for 30 s is dropped; clients ping every 5 s |
| Limits | 3 failed `Hello`s per address, then a wait of 2 s doubling to 5 min; messages of at most 64 KiB, 200 a second (bursts of 2,000); 64 connections |
| TLS | `rustls` (ring) with the operating system's root certificates (`rustls-native-certs`, already in the app's lock file), behind `rom-net`'s `tls` feature. `rom-cli` builds without it unless `--features tls` |
| `--resume` | continues the folder's match (in the lobby or under way) with its seats; a folder without one gets a new match, so a systemd unit can always pass it. Without `--resume` the folder's match is replaced (keys stay) |
| Drop-in (task 238) | `MatchSetup.drop_in` (absent is the lobby); `Hello.seat` (the free seat a key takes); S → C `Seats { seats: [{seat, player, faction, race, age, age_ordinal, score, cities}] }` (the free seats to pick from, the key not yet used); C → S `Vacate` (leave the seat at once; answered by `Bye` "you left your seat …") and `FreeSeat { seat }` (host only: the integrated host frees an away person's seat; `Notice` or `Denied`); `RefuseReason::SeatTaken` (a token whose freed seat someone else has taken); `SeatInfo.away_ticks` (game ticks its person has been disconnected) and `SeatInfo.free`; `/status` `drop_in`, `free_seats`, `seat_free_after` (ticks); a client without a seat may `Ping` while it picks. "Drop-in matches" below |
| Away adviser (task 261) | C → S `AwayAdviser { civilian, defence, new_cities }` (an open world's person sets what the server's adviser runs while they are away; `Denied` elsewhere); S → C `AwayAdviser { … }` (what the server keeps, sent on coming into the match and after each change); `SeatInfo.away_label` ("away · adviser", "away · idle"); `net_seat.adviser_civilian`, `adviser_defence`, `adviser_cities`. "The away adviser" below |
| Open world (task 260) | `MatchSetup.open_world` (absent is off; implies `drop_in`); journal entries `{"slot_taken": {"player", "site"}}` and `{"slot_reset": {"player"}}`; `Seats` entries add `fresh` (a dormant slot: a fresh start) and `home` (the slot's home planet; open worlds only); `RefuseReason::NoRoom` (no room for a new start on the slot's home); `Bye` "You were defeated. Your slot is open again."; seat state `idle` for an away person's or a freed slot; `/status` and `GET /s/` `open_world`, `active_players`. "Open worlds" below |

`server.db` is the server's own bookkeeping (`net_key`, `net_seat`, `net_match`), not the game
database: no rules or simulation state live in it, and the game schema is unchanged.

## Operating a server

Build on the VPS (aarch64; no window libraries, no TLS needed behind nginx):

```sh
cargo build --release --locked -p rom-cli     # target/release/rom
rom --version                                 # the version and the rules fingerprint
```

Run it once by hand to see the address and the first keys, then as a service:

```sh
rom serve --state-dir /var/lib/ascension --humans 2 --ai balanced:moderate --seed 7 --style Cluster
```

Options: `--bind` (127.0.0.1), `--port` (7400), `--path` (`/`), `--state-dir` (`./rom-server`),
`--resume`, `--keys N` (default one per human seat; none on `--resume`), and the match:
`--seed`, `--style` (Planet, Solar, Cluster, Sector, Quadrant, Galaxy or a style key; Cluster by
default), `--home-size`, `--start-placement separate|together`, `--city-area on|off` (task 158;
on by default), `--gather-rate <pct>` and `--research-speed <pct>` (tasks 159, 166 and 183: 100 by default, 1 the slowest), `--curfew "<roster>"` (task 184: weekly UTC hours without attacks, `"mon-fri 22:00-07:00; sat,sun 00:00-10:00"`; none by default), `--age`, `--humans N`,
`--ai profile:difficulty,…|none`, `--factions key,…`, `--speed P`, `--on-disconnect
pause-then-computer|idle|computer`, `--wait-seconds` (120), `--takeover profile:difficulty`,
`--autosave-minutes` (5; 0 for none), `--countdown-seconds` (5), `--drop-in`,
`--open-world` (task 260, "Open worlds") and `--seat-free-after <game minutes>` (30; task 238,
"Drop-in matches"), and who comes in (task 263, "Open admission"): `--admission key|open|password`
(keys by default, open for an open world; no keys are printed at the start of an open or password
server), `--password-file <file>` (the join password, 6–256 characters; else `ROM_JOIN_PASSWORD`),
`--slots-per-address N` (2; 0 for no limit) and `--trust-proxy` (believe `X-Real-IP` and
`X-Forwarded-For` from any peer, not only from 127.0.0.1). It prints one line per event
(joins, drops, saves, desyncs). On a terminal it reads `status`, `keys N`, `start`, `pause`,
`resume`, `speed P`, `save [name]`, `free <seat>` (task 238), `kick <seat>`, `ban <seat> [hours]
[reason]`, `bans`, `unban <id>|all` (task 263), `suspend <seat> [hours] [reason]`, `suspensions`,
`unsuspend <id>|all` (task 264), `stop`. SIGTERM and Ctrl-C save and stop.

A systemd unit (`/etc/systemd/system/ascension.service`):

```ini
[Unit]
Description=Ascension game server
After=network-online.target

[Service]
User=ascension
WorkingDirectory=/var/lib/ascension
ExecStart=/opt/ascension/rom serve --resume --state-dir /var/lib/ascension --humans 2 --ai balanced:moderate --seed 7
Restart=on-failure
KillSignal=SIGTERM
TimeoutStopSec=60

[Install]
WantedBy=multi-user.target
```

With `--resume` in the unit, a restart continues the match and its seats; to set up a new match,
stop the service and run `rom serve` once without `--resume` (or empty the folder's match).
Logs: `journalctl -u ascension -f`. The nginx block is the one above (`location /ascension/`).

Keys while it runs (also under systemd, without a console):

```sh
rom keys add 2 --state-dir /var/lib/ascension   # prints two keys; hand one to each person
rom keys list --state-dir /var/lib/ascension    # unused and used counts, never the keys
curl -s https://<your domain>/ascension/status  # version, seats, tick, keys, desyncs
```

Smoke test from a player's machine (a build with TLS):

```sh
cargo build --release --locked -p rom-cli --features tls
target/release/rom client https://<your domain>/ascension/ --key <key> --name Test --bot --ticks 2000
```

It joins, plays its seat with a computer player, follows the match, reports its hash every 100
ticks, and prints `client seat=… tick=… hash=… desyncs=…` when it leaves. It prints its seat
token: `rom client <url> --token <token>` rejoins the seat.

## The admin page (task 187)

`rom serve` publishes its operator's page at `<path>admin/`, with its API under
`<path>admin/api/`. It replaces the separate controller and its page: the HTML, CSS, script and
the game's own SVG chrome, icons and map pictures are compiled into the binary
(`crates/rom-net/src/server/admin/`); nothing is fetched from elsewhere and nothing else runs.

**The password** is set at launch, from `--admin-password-file <file>` (one line, at least 8
characters; the server warns when others may read the file) or the environment variable
`ROM_ADMIN_PASSWORD`, never from a command-line value. The server keeps only its SHA-256 digest
and compares in constant time.

**The token** is for a local service such as the fleet companion (`docs/server-fleet.md`), which
hosts the page itself and forwards its calls: `--admin-token-file <file>` or `ROM_ADMIN_TOKEN`
(at least 16 characters). It is sent as `Authorization: Bearer <token>` on any API route; with
it a POST needs no session cookie and no `Origin` (the caller is not a browser). A wrong token
answers 401 and counts as a failed sign-in.

Either secret alone turns the page on. With a token and no password only the API answers: the
page, its files and the sign-in answer 404. With neither, `<path>admin/` answers 404 and the
server says so once at start. A secret given as a file is read again whenever the file's
modified time or length changes (checked on each request), so it can be rotated without a
restart; a file that cannot be read, or reads too short, keeps the last good one.

**Security.**

- A sign-in gives a session: 32 random bytes from the operating system, in the cookie
  `rom_admin` (`HttpOnly`, `SameSite=Strict`, `Path=<path>admin/`, `Max-Age` 12 h, `Secure`
  when nginx says the request came over https). Only the token's digest is kept; at most 32
  sessions; signing out ends one.
- Failed sign-ins are limited per address (nginx's `X-Real-IP`, believed only from this
  machine): 5 a minute, then a wait of 30 s that doubles up to an hour; even the right password
  is refused while it lasts. Each failure is logged with the address, never what was typed.
- Every API route but the sign-in answers 401 without a session. Every POST also needs an
  `Origin` (or `Referer`) equal to the page's own origin, else 403.
- Bodies over 64 KiB are refused (413). Answers carry a strict `Content-Security-Policy`,
  `X-Frame-Options: DENY` and `nosniff`.
- No answer names a folder or file path; the log the page shows has the state folder and the
  other folders replaced by names, any other absolute path by `[path]`, and anything shaped like
  a key masked. New keys are shown once, to whoever made them.

**What the page does.** It reads the published status and sends events to the hub, as
`GET /status` and the console do, so it never holds up the match's ticks.

| Tab | What |
| --- | --- |
| Overview | phase, tick, speed, seats, connections, version, rules fingerprint, curfew state; the process's memory and processor use from `/proc/self` with an hour of samples (one every 15 s) against the machine's; Pause, Resume, Save now (`manual-<UTC date>.rom`) |
| New match | every `rom serve` match option (map, seed, home planet size, placement, people, computers, factions by seat, starting age, speed, gathering rate, research speed, curfew (rows, and the week strip as an editor: click or drag across hours, the rows rebuilt in their simplest form, task 194), city area, what a drop does, the wait, the takeover, autosave, countdown), the length estimate and the "lean" hint (task 183's measurements), presets |
| Match & seats | the seats, and after the end the ranking and the match report (JSON) |
| Keys | counts; issue 1 to 8 keys (shown once); withdraw every unused key |
| Saves | the saves of the match and the matches set aside |
| Log | the server's last 500 log lines, UTC |

**The API**, under `<path>admin/api/`. Every answer is JSON; errors are `{"error": "…"}` with
the status code. POST bodies are JSON objects of at most 64 KiB.

| Route | Body | Answer | Takes effect |
| --- | --- | --- | --- |
| `POST login` | `{"password"}` | `{"ok"}` and the cookie (404 without a password) | |
| `POST logout` | — | `{"ok"}`, cookie cleared | |
| `GET session` | — | `{"ok"}` or 401 | |
| `GET status` | — | `{status, match: {name, created}?, process: {memoryBytes, cpuPercent, uptimeSeconds}, host: {memoryTotalBytes, memoryUsedBytes, load1, cpus}}`; `status` is `GET /status`'s | |
| `GET process` | — | `{pid, version, rules, protocol, uptimeSeconds, memoryBytes, memoryPeakBytes, cpuSeconds, cpuPercent, threads, stateBytes, stateMeasured}` (task 188, "Instance hooks" below) | |
| `GET metrics` | — | `{points: [{at, memoryBytes, cpuPercent, systemMemoryBytes, systemCpuPercent}], pollSeconds}` | |
| `GET match/options` | — | `{current, running: {name, options, created}?, choices, archived: [{name}], presets}` | |
| `POST match/new` | `{"confirm": true, "name"?, "options"}` | `{kept}` (the name the old folder is kept under) | in-process new match |
| `POST match/pause` | — | `{"ok"}` | live |
| `POST match/resume` | — | `{"ok"}` | live |
| `POST match/save` | — | `{"ok", "name"}` (`manual-<UTC>.rom`) | live |
| `POST match/free-seat` | `{"seat"}` | `{"ok", "text"}`; refused (409) with the reason, before the time is up with the time still to wait (task 238) | live |
| `POST match/kick` | `{"seat"}` | `{"ok"}`: the seat's session ends, the seat stays theirs (task 263) | live |
| `POST match/ban` | `{"seat", "hours"?, "reason"?}` | `{"ok", "id"}`: token and address refused, the seat freed; `hours` 0 or absent is for good, at most 8784 (task 263) | live |
| `GET bans` | — | `{bans: [{id, name, reason, created, until, hoursLeft}]}`; never a digest (task 263) | |
| `POST bans/remove` | `{"id"}` or `{"all": true}` | `{"ok", "removed"}` (task 263) | live |
| `POST match/suspend` | `{"seat", "hours"?, "reason"?}` | `{"ok", "text"}`: the seat's person is suspended from the next tick; `hours` 0 or absent lasts until lifted, at most 8784 (task 264) | live |
| `GET suspensions` | — | `{suspensions: [{id, name, reason, created, until, hoursLeft}]}`; never a digest (task 264) | |
| `POST suspensions/remove` | `{"id"}` or `{"all": true}` | `{"ok", "text"}`: lifted from the next tick; 404 for no such suspension (task 264) | live |
| `POST admission/password` | `{"password"}` | `{"ok"}`: the join password of a password server, 6–256 characters, kept as a salted digest (task 263) | live |
| `GET match/report` | — | the report JSON, or 404 before the end | |
| `GET presets` | — | `{presets: [{name, options, saved}]}` | |
| `POST presets` | `{"name", "options"}` | `{presets}` | |
| `POST presets/delete` | `{"name"}` | `{presets}` | |
| `GET keys` | — | `{unused, used}` | |
| `POST keys` | `{"count": 1…8}` | `{keys: [...], counts}` (shown this once) | live |
| `POST keys/withdraw-unused` | `{"confirm": true}` | `{withdrawn, counts}` | live |
| `GET saves` | — | `{saves: [{name, sizeBytes, modified}], archived: [{name}]}` | |
| `GET log` | — | `{lines: [...]}` | |
| `POST curfew` | `{"rows": [{days: [7 × bool], from, to}]}` or `{"text"}` | `{roster, rows, errors, error, strip}` | (a check only) |
| `POST curfew` | `{"roster"}`, or `"apply": true` beside `rows` or `text` | `{applied, roster, rows, curfewOn}`; a roster that does not read: 400 with `error` (and the rows' errors) | live (task 188) |

`options` has the old controller's keys: `style`, `seed`, `humans`, `computers` (`[{profile,
difficulty}]`), `age`, `speed`, `start_placement`, `on_disconnect`, `wait_seconds`,
`autosave_minutes`, `countdown_seconds`, `curfew`, `home_size` (null for the map's own),
`city_area`, `gather_rate`, `research_speed`, `factions` (by seat, blank for the default),
`takeover` (`{profile, difficulty}`), `drop_in` (false), `open_world` (false; task 260, implies
`drop_in`) and `seat_free_after` (game minutes, 30; task 238). A key left out takes its default.

**A new match** is set up in the running process: the current match is saved, everyone is told
and disconnected, the state folder is moved into the folder of earlier matches under its UTC
date (`2026-11-30_210509`), and a fresh state folder gets the new match's lobby with no keys. A
`match-info.json` in the state folder names the match and keeps its options; a restart with
`--resume` takes back its server settings (what a drop does, the wait, the takeover, autosave,
countdown). Start, stop and restart of the process stay with systemd.

**Presets** are kept in `ascension-presets.json` beside the state folder (`--admin-presets
<file>` to move it); while it does not exist the page offers task 183's five slow games. Earlier
matches go to `ascension-matches/` beside the state folder (`--admin-archive-dir <dir>`). These
are the old controller's names, so its presets and kept matches carry over.

**The curfew editor** uses the launcher's row model (task 186): each row is a set of days
(toggles with every day, weekdays and weekend picks) and From and To in UTC in 15-minute steps;
To not later than From runs past midnight; any number of rows may share a day. The page sends
the rows to `admin/api/curfew`, which checks each row and then the whole roster with
`rom_match::curfew` and answers the roster text, an error per row, and the week's quarter hours
for the strip under the rows. A stored roster loads back into rows.

A unit and nginx block for it (add `--admin-token-file <file>` for a fleet companion):

```ini
ExecStart=/opt/ascension/rom serve --resume --state-dir /var/lib/ascension --admin-password-file /etc/ascension/admin-password
```

The page addresses everything relative to where it was loaded (`api/…`, `art/…`), so a companion
can serve the same files at `/s/<name>/admin/` and pass `api/` on to the instance; under
`--path /s/x/` the server itself answers at `/s/x/admin/`.

```nginx
location /admin/ {
    proxy_pass http://127.0.0.1:7400;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    client_max_body_size 64k;
    proxy_read_timeout 200s;
}
```

Pictures: `img/187-login.png`, `img/187-status.png`, `img/187-new-match.png` (with three curfew
rows, two on Monday, and the week strip), `img/187-curfew-error.png` (a row without a day).

## Instance hooks (task 188)

Phase 1 of the server fleet (`docs/server-fleet.md`): what a companion needs from one `rom
serve` to measure it, change its curfew and reach it behind a router. Every route takes the
session or the token, as task 187's do, and none names a folder or a secret.

**`GET admin/api/process`**, the process's figures:

| Field | What | From |
| --- | --- | --- |
| `pid` | the process id | the operating system |
| `version`, `rules`, `protocol` | the application version, the rules fingerprint, the protocol | the build |
| `uptimeSeconds` | seconds since the process started | `/proc/self/stat` (field 22) against `/proc/uptime`; without `/proc`, since the page started |
| `memoryBytes`, `memoryPeakBytes` | resident memory now and its peak | `VmRSS`, `VmHWM` in `/proc/self/status` |
| `cpuSeconds` | processor time used, user and system | `/proc/self/stat` (fields 14 and 15, at 100 a second) |
| `cpuPercent` | over the last 15 s, in percent of one processor | the page's own sampling |
| `threads` | threads | `Threads` in `/proc/self/status` |
| `stateBytes`, `stateMeasured` | the size of the files in the state folder (links not followed) and when it was measured (UTC) | measured on a request at most every 5 minutes, else the last measure |

Without `/proc` the process's figures are `null`. The fleet still reads CPU and memory of the
whole instance from its unit's cgroup (`docs/server-fleet.md`, section 7); these are the game
server's own.

**A live curfew change.** `POST admin/api/curfew` with `{"roster": "<text>"}` (the companion's
call; `""` for none), or the editor's `rows` (or `text`) with `"apply": true`, puts the roster in
force in the running match:

- The roster is read by `rom_match::curfew` first; a roster that does not read, a row that is
  wrong, a roster covering the whole week or text over 2,000 bytes is refused (400) and nothing
  changes.
- **In the lobby** it becomes the setup's roster (stored with the match; the lobby shows it).
- **During play** it is a journalled host order, `Input::CurfewRoster(text)` → `Entry::CurfewRoster`
  in the next turn ("Curfew" below), and the leader looks at its clock again at once: the answer's
  `curfewOn` is the state under the new roster, before the next tick.
- `GET /status` and the page show the roster in force; the match's options
  (`match-info.json`) keep it, so the next "new match" form starts from it. The log says
  `tick T: the curfew roster is now … UTC`.
- On the page, the curfew editor of the New match tab has **Apply to the running match**, which
  sends the editor's roster this way (after a confirmation) and changes nothing else.

**Behind a proxy.** `--path` is the public prefix, the address the browser and the game see
(`--path /s/main/`). The server answers both forms of every address:

| A proxy that | nginx | The server receives |
| --- | --- | --- |
| keeps the prefix | `location /s/main/ { proxy_pass http://127.0.0.1:7401; }` (no URI part), or the fleet's router passing the path on | `/s/main/ws`, `/s/main/status`, `/s/main/admin/…` |
| takes it off | `location /s/main/ { proxy_pass http://127.0.0.1:7401/; }` | `/ws`, `/status`, `/admin/…` |

The rule: **set `--path` to the public prefix in both cases.** The admin page's cookie
(`Path=<path>admin/`) and its redirect (`<path>admin`) name it, and the page addresses everything
relative to where it was loaded. A stripped server started with `--path /` would still serve
`/ws` and `/status`, but its cookie would say `Path=/admin/`, which the browser never sends to
`/s/main/admin/`, so signing in would not stick. The proxy passes `Host` as the browser sent it
(a POST's `Origin` is compared with it), `X-Forwarded-Proto` (the `Secure` cookie) and the
WebSocket upgrade. An address under another prefix (`/s/other/…`) answers 404. Tested with a
small proxy of each kind in `crates/rom-net/tests/admin.rs`: `/status` and
`rom_net::server::fetch_status`, the page and its redirect, the sign-in's cookie, the API with the
session and with the token, and a player joining over `/ws`.

**What applies live, and what sets up a new match.**

| Live: the running match, nothing restarts | A new match (`POST match/new`: set up in the process, task 187) | Neither: reading or files only |
| --- | --- | --- |
| pause, resume (`match/pause`, `match/resume`); save now (`match/save`); issue keys, withdraw unused keys (`keys`, `keys/withdraw-unused`); the curfew roster (`curfew` with a roster, task 188) | map style, seed, home planet size, start placement; seats: people, computers, factions; starting age; speed; gathering rate, research speed; city area; curfew (the new match's); what a drop does, the wait, the takeover; autosave interval; countdown | status, process figures, metrics, match options, the report, saves, the log; presets (`ascension-presets.json`); the curfew check |

Not yet live through the API: the speed (the console's `speed P` and a host player change it
during play), the autosave interval, what a drop does and the wait; each is set with a new match.
A new version, a crash or a change of the process's own options (`--path`, `--port`, the secrets'
files) needs a restart: systemd, or the fleet's manager (phase 2).

## As built (task 88): network play in the app

`rom-app` plays a network match as a follower of a `rom-net` server; standalone matches play as
before (the playthrough, duel and app-journal tests are unchanged).

| Piece | As built |
| --- | --- |
| The person's player | a session value: player one standalone, the seat's player in a network match. `selection::PLAYER` is only the standalone default (the `Controller`, notices, chat log, ascension view, fog, snapshots, camera limits, scripts and save names take the session's player) |
| One order sink | `selection::OrderSink`: `Lead(&mut World)` standalone (submitted at once; the match core journals what is accepted), `Follow { world, outbox }` in a network match (the world is read only; orders and camera visits wait in the `Outbox` and go to the server as `Order` and `Visit`). Reading the world goes through `Deref`, so nothing else can change it. The selection, `after_step` requeues and helpers, the HUD palette, script picks and `ascend`, and the `SimLink::submit` inbox all go through it |
| Follower thread | `sim_thread::Game::{Lead(MatchCore), Follow(Box<NetPlay>)}`. `net::play::NetPlay` owns the `rom_net::Follower` and the connection: it reads turns, snapshots and messages each loop turn (`pump`), applies turns as they come, paced by their arrival, keeping only the link's jitter in hand and catching up 20 a loop turn when behind, all of them while the server stands still (`due`, `step`; "Timing", task 113), reports the hash every 100 ticks, asks for a snapshot on a turn that does not apply or when more than 30 s behind, and rejoins with the seat token every 3 s after a drop or a server restart (the server's `Bye` "the server stopped" included). Only a refusal, or a `Bye` saying another connection took the seat, ends that: the protocol has no reason code, so the client reads those words |
| Refusals | `Rejected` from the server shows on the event line in the simulation's words (a network client cannot check an order locally without a trial world) |
| Chat | All and Allies go to the server and come back to everyone, the sender included (`ServerMessage::Chat` → `AscensionView::hear`); the celestial channel stays the application's |
| Pause, speed | the HUD's pause button sends `Pause`/`Resume` (anyone; the event line says who); `+`/`-` send `Speed` from the host, and others read "Only the host sets the speed"; the in-match menu does not hold a network match |
| In-match menu | Save asks the server to save (host; the server answers with a notice), others read that the server saves every few minutes; Load is off; Quit is "Leave the match" |
| HUD network line | the first line of the banner at the top: "Online · 3 ms · orders 36 ms", "Waiting for Ada · 1:52", "Ada paused the match", "Catching up with the server …", "Connection lost · rejoining …", "Disconnected · …" |
| Lobby | a GPUI window before the match window (`net::lobby`): seats (name, race or nation, ready, connection), the seat's race or nation and Ready, chat, and for the host the keys with Copy, Add a key and Start now. Server refusals in plain words, naming both versions on a mismatch. When the server starts, the session thread (`net::session`) builds the match, shows the seat's home planet, waits for the terrain and starts the follower; the match window opens and the lobby closes. A drop-in server (task 238) shows the seat pick instead and then only "Dropping in …"; `ROM_NET_SEAT=N` picks seat N in scripted runs, after `ROM_NET_PICK_SECONDS` |
| Integrated host (`--host PORT`) | starts `rom_net::Server` in the process (listening on `--bind`, `0.0.0.0` from the launcher's Host form; state in `<data>/ascension/host`), takes a host key for its own seat, prints the others' keys (`key: …`) and the address they join, and joins over loopback. Closing the match window saves and stops the server |
| Server window (`--serve`) | no game and no render thread: a GPUI window with the address, keys (Copy, Add a key), the seats and their states, tick, speed, hash checks, the log, and Start now, Pause, Resume, Speed, Save, Stop (state in `<data>/ascension/server`). Closing it saves and stops the server |
| Seat tokens | written to `launcher.json` `tokens` under the address as typed when joining with a key; the open launcher picks them up for the Join form's **Rejoin** |
| TLS | `rom-app` builds `rom-net` with `tls`, so `https://` addresses work (the operating system's root certificates) |
| Test hooks (environment) | `ROM_NET_READY=1` says Ready on joining; `ROM_NET_START=S` makes the host press Start now after S seconds; `ROM_NET_KEYS=FILE` writes the keys to hand out; `ROM_NET_PAUSE_AT=T` pauses the match once the world reaches tick T; `ROM_NET_LOBBY_SECONDS=S` ends the lobby after S seconds; `ROM_NET_QUIT_AFTER=S` ends the server window after S seconds |

## Playing over the network

**Host a game on this computer** (you play; others join): in the launcher choose **Host a
game**, set the remote players and the port (7400), press **Host**. The lobby shows a key for
each remote player and the address they join (`http://<this computer>:7400/`); press **Copy**
and send each person one key. When everyone is ready the match starts after five seconds, or
press **Start now** (empty seats are played by computers). From the command line:
`rise-of-man --universe --style map.many_worlds --players 3 --ai balanced:moderate --host 7400
--remote-players 1 --bind 0.0.0.0`. Others on the internet need the port forwarded to this
computer, or a server on the VPS.

**Join from another computer**: choose **Join a game**, type the address the host gave
(`http://host:7400/`, or `https://your.domain/ascension/` for the VPS), the key and your name,
press **Join**. In the lobby pick your race or nation and press **Ready**. After a drop the game
rejoins by itself; after closing it, the Join form shows **Rejoin** for that address (the seat
token). Command line: `rise-of-man --connect http://host:7400/ --key XXXXXXXX-… --name Ada`.

**Run the server on the VPS**: build and run `rom serve` as in "Operating a server" (systemd,
nginx with https at `/ascension/`); add keys with `rom keys add N`; players join
`https://<your domain>/ascension/` with a key. The **Run a server** form starts the same
server on a desktop, with a status window instead of a console.

## Curfew (task 184)

Owner, 2026-11-29: "network games, we need to introduce a system of curfew ( especially usefull
for long games ) where attacking will be prohibited between specified time intervals. I'd use a
weekly roster to specify the curfew intervals, times given in UTC."

**The roster** is a match setup option, `curfew`: entries separated by `;`, each `<days>
<start>-<end>` in UTC. Days are `mon` … `sun` (or the whole names, any case), lists `sat,sun`,
ranges `mon-fri` (they may wrap: `fri-mon`) or `daily`; times `HH:MM` from `00:00` to `24:00`.
An interval starts on each named day; when its end is not later than its start it crosses
midnight (Sunday into Monday too). Overlapping or touching intervals make one curfew period.
Empty is no curfew, the default. A bad entry is refused with the entry and the reason
(`curfew roster, "funday 10:00-11:00": "funday" is not a day: …`); a roster covering the whole
week is refused. `rom_match::curfew` reads it (`Roster::parse`, pure, unit-tested); the text is
kept in `MatchSettings::curfew`, `MatchSetup.curfew` on the wire, `MatchPlan::curfew`, the world's
match options and saves (`match.curfew`).

| Where | How it is set |
| --- | --- |
| The launcher | Play, Host and Run a server: **Curfew, UTC**, an editor of intervals with a week strip under the side column (task 186, `docs/launcher.md`); advanced Game group `curfew` as text |
| The app | `rise-of-man --curfew "<roster>"` (standalone, `--host`, `--serve`) |
| The dedicated server | `rom serve --curfew "<roster>"` |
| The lobby | shows it ("Curfew: mon-fri 22:00-07:00 UTC · no attacks between players in these hours") |
| The match report | lists it (app, `rom report`, `report.json`), the server's "new match" line too |

**During a curfew no player may harm another** (`World::may_harm`; the neutral player's animals
excepted):

- `attack` on another player's unit or building, `ability` aimed at one and every
  `attack_ground` are refused (`SimError::Curfew`, "no attacks between players during the
  curfew"); an attack under way ends, an attack move or patrol walks on without a target;
- units, towers, ships and drones choose no target of another player and do not answer a blow;
- a hit, a splash, a mine or a jump inhibitor's blow on a ship jumping in does another
  player no harm, projectiles already in the air included (an inhibitor still holds ships);
- no city changes hands, a siege's and a taken capital's hold wait (their start moves on with
  every tick of the curfew);
- moving (into enemy land too), gathering, building, research, training, trade, diplomacy and
  claiming bodies go on. Computer players obey the same rules through the simulation, and their
  brains order no attack, ground attack, attack move or patrol while a curfew is in force.

**The clock.** The simulation never reads one. The match's leader (`rom serve`, the integrated
host's server thread, or the app in a standalone match) compares the roster with its UTC clock
every loop turn, paused or not (`MatchCore::curfew_due(now)`), and applies `Input::Curfew(on)`
when they differ; the switch goes into the next turn's journal (`Entry::Curfew`) and saves with
the world (`match.curfew_on`), so followers, replays and loads agree. After a load or a restart
the first look switches it at once. A follower applying a switch it already has (a snapshot taken
between the switch and its turn) is not out of step. `GET /status` shows `curfew` (the roster)
and `curfew_on`; the console's `status` line says "curfew" while one is in force; the server log
has a line at each switch.

**Changing the roster during play (task 188).** The operator may put another roster in force
(`POST admin/api/curfew`, "Instance hooks" above). The leader applies `Input::CurfewRoster(text)`
between two ticks: `MatchCore::apply` reads it (a roster that does not read is refused), and a
roster different from the one in force replaces the world's (`World::change_curfew_roster`) and
goes into the next turn's journal as `Entry::CurfewRoster(text)`, spelled as the game spells it,
before the switch it calls for. Followers and replays apply the same entry (a follower given a
roster that does not read is out of step); the roster counts in the state hash, as before, so a
world that missed it is out of step too. Saves keep the roster in force in `match.curfew` (save
format 31: the layout of format 30, which reads the same), so a load or a restart continues
under it. The setup (`MatchSetup`, the `Start` message) stays the one the world was built from; a
follower joining later gets the roster from its snapshot or the journal. A test runs a match
whose roster changes twice, live, from the journal and from a save made between the changes, and
compares the hashes (`crates/rom-match/tests/curfew.rs`).

On every machine the HUD's panel and the four cues follow the roster in force in the world, read
every loop turn (`curfew_view::CurfewWatch::cues`): a new roster replaces the cue schedule from
the look that sees it, with no cue for a moment already past under the old roster or the new
one; a match that started without a roster gets cues once one arrives, and an emptied roster
takes the panel down at once.

**Each machine's own clock** draws the HUD's curfew panel and plays the four cues (`docs/hud.md`,
"Curfew"): presentation only. When the clocks differ the panel shows the state the match is in
and the next change the roster predicts ("… · ending", "… · starting").

## Cooperative building (task 192)

Owner, GitHub issue #195: a player's builders may build in an ally's territory, from their own
player's stock, and what they build belongs to the territory's owner. An ally is a player of the
same team (the game has no alliances beyond teams yet); an enemy's or the neutral player's land
stays closed. The rule is in `rom-sim` and in every build (`docs/database.md`, "Cooperative
building"). Every edition offers it since the owner made the gameplay features free
(`docs/editions.md`; task 195 dropped the refusal of the build without the feature then named `hd`, now `assist`).

| Where | How it is set or shown |
| --- | --- |
| The launcher | Play, Host and Run a server: **Cooperative building** under City area; the advanced Game group's `cooperative-building` |
| The app | `rise-of-man --cooperative-building on` (standalone, `--host`) |
| The wire | `MatchSetup.cooperative_building` (absent is off), from `MatchPlan::cooperative_building`; the admin page's new match has it off |
| The lobby | shows it when on ("Cooperative building: allies may build in each other's territory, …") |
| The match report | lists it (app, `rom report` when on, `report.json`'s `cooperative_building`) |

Computer players do not use it: they choose their sites with `World::check_placement`, which
looks at their own land only, and leave out any site `World::construction_owner` would give an
ally (task 195: a wall or other building with no border rule could otherwise stand on an ally's
land and become the ally's).

## Teams (task 195)

Owner, 2026-11-30: "team chosen at start for regular, teams switchable mid-game in HD edition."
Every edition chooses teams at setup; switching during a match is task 196 (below).

**The choice.** A team per seat, in player order: none (a team of one, the default) or a team
from 1 to 4 (`rom_match::MAX_TEAMS`). When nobody chooses, every player keeps the team setup gives
it (its own id) and the match is the match of before, hashes included. Otherwise the
simulation's team of a player is its chosen number, and a player without one gets
`MAX_TEAMS + id`, a team of its own no choice can name (`rom_match::team_values`, applied before
the first tick by `World::set_team_for_setup`; a script's `team <owner> <team>` lines apply
after it).

**What a team means** (`World::allied`, `World::enemies`, `World::may_harm`: one team, one side):

| Rule | Between teammates |
| --- | --- |
| Targets | no target acquisition, no shot, no splash or mine damage; an `attack` order on a teammate's unit or building is refused (`InvalidAttackTarget`) |
| Vision | shared: every tile a teammate sees, and the units and buildings on it |
| Borders | borders never blocked movement and wear nobody down (no attrition since task 227); a teammate's gates open |
| Building | only in one's own territory, unless the setup's cooperative building is on (task 192) |
| Victory | conquest and territory count teams: the team wins together, every member `won` |
| Chat | the allies channel reaches the sender's team |
| Computers | never order an attack on a teammate (the brain's enemies are other teams); build on their own land only; the home guard answers armed enemies inside a teammate's borders within 40 tiles of one of its cities when none trouble its own (`rom-ai` `army::ally_intruders`) |

**Where it travels.**

| Where | How it is set or shown |
| --- | --- |
| The launcher | Play, Host and Run a server: **Teams**, a row per seat (You, remote players, computers), None or Team 1–4; the advanced Game group's `teams` |
| The app | `rise-of-man --teams 1,2,-,2` (`-` or `0` for none; kept with a save's match arguments) |
| The wire | `MatchSetup.teams` (absent or empty: none), from `MatchPlan::teams`; checked against the players (`rom_match::check_teams`) |
| The lobby | the seats grouped by team in colour bands (cyan, red, green, amber; "On their own" last), a Team column; each person picks a team for their seat (`ClientMessage::Team { team }`) until the start; the host may lock and unlock the teams (`ClientMessage::LockTeams { locked }`, `Lobby.teams_locked`; a locked team change is refused "the host locked the teams"); `SeatInfo.team` |
| `rom serve` admin page | New match: a team for every seat (people and computers) beside its nation (`MatchOptions.teams`); the Seats table and the finished match's ranking have a Team column; `/status` seats carry `team`, the ranking `shared_team` |
| The save | `player.team` (as before: no new column, no format change) |
| The match report | `ReportPlayer::team`; teams of more than one player are named ("Team 2"): the text report's `teams:` line and team column, the app's facts and its ranking grouped by team, the end dialog's "Teams: …" line and "Team 2 (…) won by …"; `report.json`'s `shared_team` |
| The HUD | the rankings panel groups teammates under their team's heading and colour band, teams in the order of their best player, then the players on their own |

## Switching teams during a match (task 196)

Owner, 2026-11-30: teams switchable mid-game; later the same day, free for everyone: every edition
shows the controls (`docs/editions.md`). The rule is in `rom-sim` (`docs/database.md`, "Switching
teams during a match").

**The orders.** Four ordinary orders without an executor (`executor` 0), journalled, replayed and
saved like any other; the server sends them in the player's name as it does every order.

| Order | Text | Effect |
| --- | --- | --- |
| `request_team` | the team asked, a number | a request to join that team; one per player, a new one replaces it; refused for the player's own team (`AlreadyInTeam`) or a team no playing member is in (`NoSuchTeam`) |
| `accept_team` | the asking player's id | a member of the team asked brings the player in at once; the first acceptance does it, the request is gone |
| `decline_team` | the asking player's id | that member no longer sees the request; once every member able to answer has declined it, it is gone |
| `leave_team` | none | the player leaves at once and is a team of one: `MAX_TEAMS + id`, as at setup, or the first number above every team in use if another player holds that one; refused for a player alone already (`TeamOfOne`) |

A request expires after `team.request_ticks` (2 400 ticks, 2 minutes). A switch makes the new
teammates allies at once: every attack, hit and splash asks `World::may_harm`, so attacks in
progress between them stop. The player and its former teammates may not harm each other for
`team.grace_ticks` (1 200 ticks, 60 s), and are enemies after it; they are not allies meanwhile
(no shared vision, no cooperative building). The defeated and the ascended give none of these
orders. The setup may forbid them all: **fixed teams**, refused `TeamsFixed`.

**Computer players** answer every request to their team at their next thought, at no cost to
their order budget: they accept a player they are not at war with and decline one they are. War
is a blow between the two of them, either way, within `team.computer_peace_ticks` (6 000 ticks,
5 minutes), as `World::last_fight` remembers it (`rom-ai/src/diplomacy.rs`). A computer's decline
leaves the request to its human teammates. Computers never ask or leave on their own.

**Where it travels.**

| Where | How it is set or shown |
| --- | --- |
| The launcher | Play, Host and Run a server: **Team switching**, *Allowed* (the default) or *Teams fixed*; the advanced Game group's `team-switching` |
| The app | `rise-of-man --team-switching on|off` (kept with a save's match arguments) |
| The wire | `MatchSetup.fixed_teams` (absent is switching allowed), from `MatchPlan::fixed_teams` |
| The lobby | says so when the host fixed the teams |
| `rom serve` admin page | New match, Rules: **Team switching**, *Allowed* or *Teams fixed* (`MatchOptions.team_switching`: `allowed` or `forbidden`); the preset summary says "no team switching" |
| The save | `match.fixed_teams`, `team_request`, `team_request_declined`, `team_grace`, `player_fight` (format 33) |
| The match report | "Team switching: allowed" or "forbidden" (app), "· fixed teams" (`rom report`), `report.json`'s `fixed_teams` |
| The HUD | the DIPLOMACY button beside the clock opens the diplomacy panel where the rankings stand (`docs/hud.md`, "Diplomacy panel") |

## Drop-in matches (task 238)

Owner, 2026-12-10: "players should be able to drop into a network game at any moment, waiting
lobby shouldn't be needed in this case, the game starts right away. good for long games."

**The setting.** *Drop-in*, off by default: `rom serve --drop-in`, the launcher's Host and Run a
server forms (**Joining: Lobby | Drop-in**; `--drop-in` and `--seat-free-after` in the advanced
Network group), the admin page's and the fleet's new-match options (`drop_in`,
`seat_free_after`; the admin page's `choices` list both). It travels in `MatchSetup.drop_in`, so
the server's stored setup keeps it and `--resume` continues a drop-in match as one. It changes
nothing the world is built from.

**No lobby.** A drop-in server builds and starts the match as soon as it has set it up: every
human seat nobody holds is played by a computer (the takeover profile) from tick 0. There is no
ready, no countdown and no host start. The match runs on with nobody connected (it is never
paused for want of people) and keeps its autosave.

**Dropping in.** A person with a key connects at any moment. The server answers a `Hello`
without a seat with `Seats`: the seats free to take, each with its race or nation, age, score
and cities. The person picks one and says `Hello` again naming it (with one free seat the pick
is skipped; a seat taken meanwhile brings the list again). The computer leaves the seat, the
person gets the snapshot and plays at once, and everyone reads "<name> joins as <race>". A
defeated or ascended seat is not offered; with no free seat the server refuses with "match
full". The key is used only once a seat is taken.

**A taken seat stays taken** (owner, 2026-12-10):

- A person who leaves keeps the seat: the disconnect policy plays it as before, their seat token
  takes it back, and it is never offered to anyone else by itself.
- *Inactive* is a person disconnected for more than `seat_free_after`: 30 minutes of game time by
  default (36,000 ticks), so it follows the speed (15 real minutes at speed 200 %). The leader
  counts it from the tick the connection dropped (`net_seat.away_since`, kept across restarts).
- **The admin may free an inactive seat**: the console's `free <seat>`, the admin page's Match &
  seats tab (also the fleet's instance page), the app's server window (**Free**), or the
  integrated host (`FreeSeat`). Before the time is up it is refused with the time still to wait.
  The admin's seat lists show how long each person has been away.
- **A player may vacate their seat**, at once: **Leave the seat…** in the in-match menu, with a
  confirmation (`Vacate`). A computer plays the seat from then on, and it is free to take.
- **A free seat can be reclaimed**: whether the admin freed it or the player left it, the
  player's own seat token takes it back as long as nobody else has taken it
  (`net_seat.former_digest`). Once someone has, the token is refused with `seat_taken`; the
  earlier player may drop in with a key to another free seat.

**The client.** The launcher's Join path goes from the connection straight to the seat pick
(a GPUI window: race or nation, age, score, cities, **Take this seat**), then to the match; a
drop-in server shows no lobby. The integrated host takes its own first seat. The public server
list (`GET /s/`, task 190) and `/status` show `drop_in` and `free_seats`; the launcher's list
reads "drop-in · 2 free seats".

**The end of a drop-in match (open point).** The end rule is today's (task 117): the humans of a
network match are the seats people held when it started (`MatchSetup.humans`, set in the hub's
`begin`). A drop-in match starts with none, so "no human left" never ends it; it ends by an
ascended victory, or the operator starts a new match. Whether a drop-in match should end by
"no human left" waits for the owner. A switch would go in the hub's `begin` (or in the world's
victory record) and would need the leader to journal who joined, since the world's humans are
fixed when it is built.

Tests: `crates/rom-net/tests/net.rs`, `a_drop_in_match_starts_at_once_and_people_take_free_seats`
(a match that plays 600 ticks with nobody connected, a pick, the hashes compared, a free refused
then allowed, a vacated seat reclaimed and then refused once taken, "match full", a resume).

## Open worlds (task 260)

Owner, 2026-12-31: "i want to be able to have an open-world style of the network game, the game
starts immediately, only when a player takes an open slot the player will become
visible/interactive …". An open world **never ends**; access is open and it is listed in the
launcher (task 263; this task still admits people with keys).

**The setting.** *Open world*, off by default, and it implies drop-in: `rom serve --open-world`,
the launcher's Host and Run a server forms (**Joining: Lobby | Drop-in | Open world**;
`--open-world` in the advanced Network group), the admin page's and the fleet's new-match
options (`open_world`; the admin page's `choices` list it). It travels in
`MatchSetup.open_world` and is kept in the world (`match.open_world` in the save), so `--resume`
continues an open world as one. Off, nothing changes: the world and its hashes are those of
before.

**Free slots are dormant.** The human seats of an open world are its slots. A slot nobody has
taken is a *dormant* player (`PlayerStatus::Dormant`): no units, buildings, territory, score,
tallies or vision, and it gives no orders. No computer plays a slot, before or after someone
held it. Computer players named with `--ai` are ordinary players from tick 0.

**Start sites are planned with the map.** Map generation plans a start site for every slot (the
universe's starts, one per player) and the world keeps them (`open_world_site` in the save), with
each slot's fresh record (team, faction, age, resources, technologies; `open_world_slot*`) to
reset to.

**Taking a slot.** The seat pick lists the free slots with their race or nation and home planet,
and says whether each is **a fresh start** or **an abandoned domain** (its age, score and
cities as its last player left them). Taking a fresh slot: the server journals
`SlotTaken { player, site }` as its own input of the next tick, and every machine applies it
alike: the player wakes (`World::wake_slot`) and gets its starting town at `site`, which is the
first planned site on its home planet that is *free* (no other player's building within the
city spacing), else the nearest open ground around the planned sites (rings a city spacing
apart), else the server refuses the pick with `no_room` ("no room for a new start on <home>").
Everyone reads "<name> enters the world as <race>". Taking an abandoned slot takes over its
domain as it stands; nothing is journalled.

**Away means idle.** A person who disconnects keeps the slot and *nothing* plays it: no takeover,
no automatic play (the seat shows *Idle*), whatever the disconnect policy says, unless they opted
in to the away adviser (task 261, below). Their seat token
takes it back. The admin may free it after `seat_free_after` and the player may vacate it, as in
a drop-in match; a freed or vacated slot keeps its domain idle until its token takes it back or
someone takes it over.

**Defeat ejects.** When a slot's player is defeated (the ordinary defeat rule), the server tells
its client "You were defeated. Your slot is open again." (`Bye`), ends the session, withdraws
the seat token (it is refused as unknown from then on) and journals `SlotReset(player)`: the
player is dormant again, its entities are gone, its score, technologies, age, resources and
tallies are those of a fresh slot. The slot is offered again as a fresh start; everyone reads
"<race> is free to take again: a fresh start".

**Never ends.** No human left, last standing, conquest and territory end nothing in an open
world. An ascended victory is announced ("<name> has won as good or evil. The world goes on."),
recorded in the world (`open_world_win`) and in the match report (`ascended_wins`), and the
world goes on. It runs until the operator stops it or starts a new match.

**What the others see.** Dormant players are left out of the HUD's rankings, the diplomacy panel,
the chat's recipients and the match report. `/status` adds `open_world` and `active_players`
(players neither dormant nor defeated) beside `free_seats`; the public server list (`GET /s/`)
carries both, and the launcher's list reads "open world · 3 free slots · 2 active".

Tests: `crates/rom-match/tests/open_world.rs` (six slots, three taken at different ticks, one
defeated and reset, one taken again, run twice with the hashes compared; a follower kept in step;
a save of the end loads the same world), `crates/rom-net/tests/net.rs`,
`an_open_world_wakes_slots_idles_the_away_and_ejects_the_defeated` (600 ticks with nobody and
nothing in the slots; a drop-in seen in step by another client; 6000 ticks with no orders for
the away player; a defeat in a scripted fight, the message, the slot offered again and taken
fresh; the world goes on with nobody connected).

Pictures: `docs/img/260-seat-pick.png` (the seat pick of an open world) and
`docs/img/260-newcomer-start.png` (a newcomer's town beside the computer's older city), made by
`docs/tasks/260-open-world-script.txt`. The app builds the match before the snapshot with the
newcomer's town comes, so a free slot's camera starts at its planned site (`shell::own_start`).

## The away adviser (task 261)

Owner, 2026-12-30 (issue #258): "when they get out of the game nothing should happen ( no
automated build or dence ) unless they do opt in for an automatic adviser for the domain."

**Opting in.** In an open world the HUD's ASSISTANT panel has a third row, **While I am away**
(`docs/hud.md`), with the two affairs of the person's own assistant (task 193): **civilian**
(economy, buildings, traders, research and the ages; **new cities** when ticked) and **defence**
(militia, intruders in the territory, repairs, towers). Each is off by default. A press sends
`AwayAdviser { civilian, defence, new_cities }`; the server keeps it with the seat's person
(`net_seat.adviser_*` in `server.db`, so it lasts across reconnects and `--resume`) and answers
with the same message, which it also sends whenever the person comes into the match. Outside an
open world the message is `Denied`. A new person in the seat starts with every affair off; a
person who vacates or is freed and takes the seat back with their token keeps their choice while
the server runs.

**The server runs it.** While a seat's person who opted in is disconnected, the leader runs
`rom_ai::Assistant` for that player (`rom_net::AwayAdvisers`, `crates/rom-net/src/adviser.rs`)
with those affairs (research goes with civilian affairs), the profile of a default computer
player and the pace of the **easiest** difficulty (lowest `ai_difficulty.rank`: its thought
interval and order budget, task 182), with no reserve and no control groups. Its orders go through
`World::submit` as that player's own before the tick's other inputs, so the journal carries them
like anyone's and followers replay them (hard rules 1 and 3); nobody else needs anything. It
stops the moment the person reconnects: from then on the assistant only hears their orders (what
they ordered in the last game minute is left alone once they go again), and their own game's
assistant settings apply. The assistant's memory lives on the leader only and starts afresh after
a restart.

**Nothing else plays it.** Without an opt-in an away domain stays idle (task 260). Drop-in matches
that are not open worlds keep their takeover profile.

**Visible.** The seat lists (the admin page's seats table, the app's server window, `/status`
`seats[].away_label`, `rom serve`'s console line) show an open world's away person as **away ·
adviser** or **away · idle**. In the match others see nothing special: the seat state is *Idle*
either way, and the domain's orders look like anyone's.

Tests: `crates/rom-net/tests/adviser.rs` (an open world of two slots; one opts in to civilian
affairs and leaves, the other does not; over 12,000 ticks the leader journals orders for the first
(constructions placed, buildings 1 → 11, gathering going on) and none for the second, a follower's
hash matches at every 500 ticks, and two runs end alike), `crates/rom-net/tests/net.rs`,
`the_away_adviser_runs_an_opted_in_domain_on_the_server` (the message confirmed, the labels, a
watching client sees orders for the advised player and none for the other with no desync, the
choice survives `--resume` and is told back on rejoining), unit tests in `state.rs` and the app's
`assist_view.rs`. Picture: `docs/img/261-away-adviser-panel.png`
(`docs/tasks/261-away-adviser-script.txt`).

## Open admission (task 263)

An open world must let strangers in without keys the host hands out one by one. The server's
**admission** (`--admission`, the admin page's and the fleet's new-match option `admission`, the
launcher's Host and Run a server forms, kept with the match in `net_match.admission`; an
explicit `--admission` overrides the stored one on `--resume`) is one of:

| Mode | Who comes in |
| --- | --- |
| `key` | a one-time key, or a seat token to come back; a `Hello` with neither is refused `bad_hello` ("a key or a seat token is needed …"). The default for an ordinary match |
| `open` | anyone: a `Hello` without key or token takes a free slot (the seat pick of task 238 follows) and gets a seat token. The default for an open world |
| `password` | like open, with `Hello.password`. The password comes from `--password-file` or `ROM_JOIN_PASSWORD` at the start (the launcher passes it there, never on the command line) or from the admin page's Keys tab (`POST admin/api/admission/password`); `server.db` keeps only its salted SHA-256 (`net_setting`), compared in constant time; failures count like the admin page's (5 in a minute block the address for 30 s, doubling to an hour) |

Keys and seat tokens admit in every mode. A keyless admission obeys the limits below; a keyed
one (the integrated host's "Host" seat among them) does not.

**Limits.** At most `--slots-per-address` (2) held slots from one network address: a third is
refused `too_many_slots` with the count. The address is the TCP peer, or `X-Real-IP` (else the
last `X-Forwarded-For` entry) when the peer is a trusted proxy: 127.0.0.1 or `::1`, or any peer
with `--trust-proxy`. A name is trimmed, 1–24 printable characters, not another active player's
(`name_taken`) and not "server", "admin" or "host" (`name_not_allowed`), case ignored. The
existing failed-`Hello` limit stands.

**Kick and ban.** The admin page's seats table (Kick, Ban; the bans listed under it with Lift),
the console (`kick`, `ban`, `bans`, `unban`), the server window (Kick, Ban, Lift every ban) and,
through the admin page, the fleet's instance page. A kick ends the session ("the admin ended
your session; your seat stays yours"); the seat stays the person's and is played as away, and
the app does not rejoin at once. A ban (optional hours and reason) withdraws the seat token,
says goodbye ("You were banned from this server: <reason>"), refuses that token and that
address (`banned`, with the reason and the hours left) and frees the seat as if vacated: an open
world's slot goes dormant and is offered again, a played seat is taken over, a lobby seat
opens. Bans live in `server.db` (`net_ban`), survive `--resume` and a new match from the admin
page, and expired ones are deleted.

**Privacy.** Addresses are kept only as salted SHA-256 digests (`ip.to_canonical()`; a random
32-byte salt in `server.db`, `net_setting`): on a held seat (`net_seat.address_digest`, for the
per-address count, cleared when the seat is given up) and on a ban (for as long as it lasts).
The privacy policy (`packaging/microsoft-store-kit/documentation/PRIVACY.md`, the site's
privacy page) says so.

**Listing.** `/status` adds `admission`, `slots_per_address` and `bans` beside `open_world`,
`free_seats` and `active_players`; the fleet's public list (`GET /s/`) carries `admission` and
puts the servers that need no key first, open worlds first among them; so does the launcher's
Join list, where each of them has a **Join** button: an open server is joined at once (the seat
pick follows), a password server asks for its password in the form's password box. A chosen
listed server that needs no key hides the Key field; an address typed by hand shows Key and
Password, both optional.

Tests: `crates/rom-net/tests/net.rs`, `open_admission_limits_names_bans_and_passwords` (an open
world admits keyless people and their token brings them back; reserved, taken and too long names
refused; a third slot from one address refused with the reason; a kick; a ban refuses the token,
the address and a fresh keyless join, and survives `--resume`; a lifted ban; a password server
refuses a missing and a wrong password and admits the right one, blocks after five failures,
and its `server.db` holds no password; a key server refuses a keyless `Hello`); unit tests in
`keys.rs`, `state.rs`, `server/mod.rs`, the fleet's `options.rs` and the launcher's
`servers.rs`, `simple.rs` and `args.rs`.

Pictures: `docs/img/263-join-list-open-world.png` (the Join list: an open world and a password
world first, each with Join, the keyed lobby last) and `docs/img/263-join-password.png` (the
password world chosen: no Key field, the password box), taken from the launcher's own window
against a stand-in `/s/` list.

## Many slots (task 262)

Owner, 2026-12-30 (issue #259): "we also would need more slots available, maybe even 32-64 if it is
doable". A match, network or not, has **at most 64 players**, people and computers together:
`rom_match::MAX_SEATS`, the one number the server's admin page (`choices.seats`, keys issued at
once), the launcher (the simple forms' steppers, `--remote-players`, the teams field), and the
fleet (its new-match options and its console page, which reads `choices.seats`) check against.
The limit was set from measurements: `docs/performance.md`, "Many slots (task 262)".

**What changed with many players.**

- *Colours*: 64 owner colours (`rom_render::OWNER_PALETTE`); the first eight are those of before,
  the other 56 were chosen one by one as far as possible, in the Oklab colour space, from every
  colour before them (any two at least 0.08 apart; a unit test checks it).
- *Rankings and diplomacy* (the in-match HUD) page when their lines do not fit: **UP** and
  **DOWN** in the panel's head show the page before or after (`HudRegionKind::RankingsPage`,
  `DiplomacyPage`; scripts `hud rankings-page <line>`, `hud diplomacy-page <line>`). Until the
  person pages them, the rankings keep the own row in view. The diplomacy tab of the data view
  leaves out an open world's free slots. The chat picks a channel (everyone, the team, the
  ascended), not players one by one, so it has no list to page; the seat pick, the end report,
  the lobby, the server window and the admin page already list every seat in panes that scroll.
- *Start placement*: every map style plans 64 starts with its default home size (open worlds
  plan a site for every slot). A style that has no room for the players asked (a small home size,
  say) is refused when the match is built, naming the most it holds, found by halving
  between what fits and what does not (Planet with home size 64: "the Planet map holds at most
  61 players; this match has 64").
- *Connections*: a server accepts `2 × 64 + 16` connections at once (every seat, as many again
  joining or being refused, and the status page).
- *Contacts*: the world worked out every player's view of every surface each tick to see who
  meets whom; it now looks only at the surfaces where an unmet player has something (the same
  contacts, so the same hashes). On a Galaxy of 64 players this was most of the tick.
- *Hashing*: the server hashes its world every 100 ticks only while someone follows the match. On
  a Galaxy a hash takes about a second (`docs/performance.md`).

**Measuring.** `/status` has `perf`: ticks led, the time spent leading them (with and without the
hashing), the mean and longest tick of the last game minute, the hub's busy time and the latest
snapshot's size and the time to make it. `rom bench-net` starts `rom serve` (a new flag,
`--wait-for-clients`, steps it in strict lockstep), drops clients into an open world of N slots
and reports; `docs/performance.md` gives the command and the results.

## Suspension (task 264)

Owner, 2027-01-01 (issue #261): "we should possibly have a lighter penalty : suspension. the player
is suspended ( access denied, assets frozen, doesnt gather resources anymore, can enter the game
and watch )"; 2027-01-02: a suspended player's assets are **protected both ways**, like a personal
curfew, so the player comes back to the domain they left.

**Where.** Every admin place that bans: the admin page (**Suspend** in the seats table, asking for
hours and a reason; a **Suspensions** list with **Lift**; `POST api/match/suspend`, `GET
api/suspensions`, `POST api/suspensions/remove`), the console (`suspend N [hours] [reason]`,
`suspensions`, `unsuspend <id|all>`), the app's server window (**Suspend 24 h** on a held seat,
**Lift suspensions** while any stands) and the fleet's instance page (the forwarded admin page).
Without hours a suspension lasts until lifted. Any network match may suspend a player, in the
lobby too (it holds from the first tick).

**Kept.** Suspensions live in `server.db` (`net_suspension`: the seat token's and the address's
salted digests, the name, the reason, when made and until when), survive `--resume`, and are
carried into a new match's folder like bans; there the first person admitted from the same address
whose old seat token nobody holds takes the suspension over. A suspension that has run out is
deleted and ends by itself: the server reads them every second. `/status` counts them
(`suspensions`) and marks a suspended seat (`seats[].suspended`).

**One way in.** The server journals `Suspended { player }` when a suspension starts and
`Unsuspended { player }` when it is lifted or runs out: its own entries, applied before the next
tick's orders (`rom_match::Input::Suspend` / `Unsuspend` through `MatchCore::apply`, as the
curfew's switch). The wall-clock decision is the server's alone; every follower, replay and save
applies the same entry at the same tick. The world holds the suspended players (hashed only while
there are any; `player_suspended` in the save, format 46).

**Frozen.** A suspended player's status stays Playing, and in the world:

- *No orders.* Every order is refused with `SimError::Suspended` ("this player is suspended"),
  and the server tells the person so (`Rejected`). When it starts, the orders of its units and its
  orders waiting for the next tick are dropped (a dropped order's payment is given back) and the
  units stand where they are; a capital move under way is dropped too. Its computer (a takeover)
  thinks nothing.
- *No economy.* Nothing it owns works: no gathering (workers leave their slots and take no idle
  work), no income or trade pay (a partner's share included), no training, research or
  construction progress. Queues and sites are kept paused, not cancelled; no upkeep is charged
  (what a field emitter or a producer had paid for, and an orbiter's life, stand still).
  Everything goes on where it stood when the suspension ends; idle workers find work again.
- *Protected both ways.* `World::may_harm(a, b)` is false when `a` or `b` is suspended (the
  neutral player's animals included). That rule decides weapons and their acquisition (nothing it
  owns picks a target, nothing picks one of its things), turrets and towers, splash and shots at
  the ground, projectiles already in flight, mines, drone clouds, bombardment's hold over a
  neutralised city, the inhibitor's arrival strike, taking a city and its siege (which waits), and
  the hold of a taken capital (which waits). Attacks and abilities aimed at its things are refused
  (`SimError::SuspendedTarget`, "that player is suspended: their domain cannot be harmed"), and the
  evil's destruction of its city, or of a planet or system where it has anything, is refused the
  same way. A hit that reaches its things any other way does nothing. A resource body it claims
  stays claimed while its ship is there, and it contests no claim.
- *Victory.* It is not defeated while frozen (the capital hold waits); its land stays its own but
  counts toward no territory victory; it still counts as alive against a conquest victory. The away
  adviser (task 261) does not run for it. In an open world the admin cannot free a suspended seat,
  its person cannot vacate it, and time suspended does not count as away time (the away clock
  starts afresh when it ends).

**Watching.** The suspended person connects with their seat token as usual and sees the match
live. The server tells them (`Suspension { suspended, until, reason }`) as it starts, whenever they
come into the match while it lasts, and when it ends. The HUD's network line reads "Suspended until
<UTC date and time>: <reason>" (or "Suspended: <reason>" with no end), and every order they try is
refused in words. The seat lists (admin page, server window, console) show **suspended**. Chat
stays open to them unless the operator also kicks them. Everyone reads "<name> was suspended by the
admin" and "<name> is no longer suspended", with no reason.

Tests: `crates/rom-sim/tests/suspension.rs` (no harm either way, towers and a stone in flight
included, and the fight going on after; no income, training or idle work while frozen and all of
it after; no defeat while frozen; hashed and kept by a snapshot), `crates/rom-match/tests/
suspension.rs` (two players fighting, player 1 suspended mid-fight and lifted, a follower in step,
a save that keeps the suspension, run twice to the same hashes), `crates/rom-net/tests/net.rs`,
`a_suspended_player_watches_is_refused_and_protected_until_lifted` (the admin suspends a connected
player for an hour: their orders refused, the notice reaches everyone, their gatherers stop and an
enemy's attack does them no harm, `--resume` keeps it, lifting resumes play, a short suspension
ends by itself), unit tests in `state.rs` and the console's words. Picture:
`docs/img/264-suspended-view.png`.

## Later (not in tasks 85–88)

- A web-accessible world launcher/manager; then match setup from both the command line and a
  host key (owner 2026-11-18).
- Several matches per server; spectators; fog-of-war-safe server-side vision.
