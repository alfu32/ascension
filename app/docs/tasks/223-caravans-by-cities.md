# Task 223: Trade routes scale with cities, and caravans find their own route

Owner, 2026-12-06 (chat): "caravans should be proportional to the number of cities; caravans
should auto route, find the nearest available route." Owner's answer: **2 routes per own city plus
1 per Commerce level** (today: 2 plus 1 per Commerce level, `player.caravan_limit.base` and the
Commerce research's `caravan_limit` modifier; content.md "Wealth").

## Read first

- `AGENTS.md` (hard rules 1–5), `app/docs/content.md` (Wealth: merchants, caravans, route rules),
  `app/docs/database.md` (`et_trader`, `trade.*` constants, the `caravan_limit` stat),
  `crates/rom-sim/src/wealth.rs` (`trade_offer`, `validate_trade`, routes, the limit),
  space freighters' interstellar routes (same file), `crates/rom-ai` (how computer players pick
  routes), `crates/rom-app/src/selection.rs` and `effects.rs` (trade route UI and texts).

## Change

1. **Limit:** a player may run 2 routes per own complete city (a new per-city constant, data not
   code) plus 1 per Commerce level as now. Losing a city lowers the limit; routes above it finish
   their current leg and stop (say how the excess is chosen: the newest first).
2. **Automatic route:** a trader (merchant, caravan, space freighter; by the trader component,
   never by key) with no route takes one by itself when it is trained, and again when its route
   ends (partner city lost, war, limit freed): the nearest available route, from the own city
   nearest the trader to the nearest valid partner city (completed own or allied city at least
   the minimum route length away, reachable; for freighters a city on another planet, as the
   trade order allows). Ties: the partner with the fewest routes running to it, then by id.
   Deterministic, inside the simulation as automatic unit behaviour (like idle gatherers); a
   player's `trade` order still overrides it, and the player can switch it off per unit with a
   Stop/Hold.
3. **Computer players** keep working (they may rely on the automatic route; say what changed).
4. **HUD:** the effects text and the trade-route count show the new limit ("trade routes 6/10").
5. `content.md` and `computer-player.md` updated.

## Done when

- Gate green; database lint empty; `generate.py --check` fresh. Hashes change (old → new); duel
  table and fight matrix re-run.
- **Tests** (scenarios twice, equal hashes): the limit follows the city count and Commerce; a new
  caravan starts the nearest valid route by itself; a route whose partner is lost is replaced; a
  player's order overrides the automatic route; a freighter picks an interplanetary route.
- **Screenshot** (game window only): a newly trained caravan on its way with the route shown.

Issue #226. Crates rom-sim, rom-ai, rom-app, data. After task 221 (shared crates).
