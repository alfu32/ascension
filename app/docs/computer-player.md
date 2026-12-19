# The computer player

How `rom-ai` plays. The design is in `research/05-computer-opponents.md`; this
is what is built. Part 1 (task 60) runs a civilisation: perception, opening
book, economy, construction, research, production and the difficulty limits.
Part 2 (task 61) fights and flies: armies, scouting, siege, formations, the
space manager and the duel harness. The application wiring is task 64.

## Interface

```rust
let mut brain = rom_ai::Brain::new(rules, PlayerId(2), "balanced", "moderate", match_seed)?;
// every tick, before World::step
let orders = brain.think(&world, world.tick());   // empty unless it is a think tick
for order in orders {
    match world.submit(order.clone()) {
        Ok(_) => brain.accepted(),
        Err(error) => brain.rejected(&order, &error, world.tick()),
    }
}
// or simply: brain.step(&mut world);
```

- A brain reads `&World` through its public queries and returns `Command`s.
  It never holds a `&mut World`; `step` is only the loop above.
- It is told about refused orders, as a person is by the interface. A refused
  subject is left alone for a minute.
- `Brain::save()` gives the columns of `player_ai_state` (profile, difficulty,
  random-generator state, opening position, versioned bytes);
  `Brain::restore` continues exactly as the saved brain would have.
- `rom_ai::handicap_tech(rules, difficulty)` names the technology a host
  grants at setup for a difficulty's income bonus (see "Income bonus").
- Integers only, its own `SimRng` seeded from the match seed and the player
  id, ordered maps everywhere, no clock, no threads.

## One thought

A brain thinks every `ai_difficulty.think_interval_ticks`; players think on
different ticks. One thought:

1. **Perception.** Own entities, queues, population, cities and their radii,
   prices, income rates. Of others only what `World::visible_entities`
   shows (everything with `sees_all`); each sighting is remembered with its
   tick, units fade after two minutes, buildings last as long as the
   simulation's own fog memory. A threat map sums remembered enemy strength
   per 8×8-tile cell. A city that lost hit points or has an armed enemy
   inside its borders raises the alarm; after `reaction_ticks` the opening
   book is abandoned and military wishes move to the front.
2. **Wishes.** Every manager puts forward scored purchases: train a unit,
   research a technology, construct a building.
3. **Serving.** Wishes are served from the highest score down while money and
   the order budget last. A construction or research it can pay is ordered only after the
   difficulty's decision time (task 182); meanwhile its price is kept. A wish worth saving for (the opening's blocking
   step, the way to the next age, the first site of a resource) keeps its
   price aside so cheaper wishes cannot starve it; one such reservation at a
   time. What could not be paid becomes *demand* per resource.
4. **Hands.** Unfinished buildings without a builder get one, idle workers go
   to the resource that lacks hands most, at most one worker per five
   seconds changes resource, idle traders take a route by themselves (task 223), idle military units
   walk to the rally point beside the capital.

Scores (higher first):

| Score | Wish |
| --- | --- |
| 2000 | current opening step |
| 1100 | a gather site for a resource with fewer than half the slots its workers need, paid in that resource (task 78) |
| 950 | the building the next age waits for (a library when there is none) |
| 900 / 860 | worker for a free slot (first eight / later) |
| 880 | first gather site of a resource |
| 880 | military unit while a city is under attack |
| 850 | another city while a resource has no room for another site around the cities (task 78) |
| 760–810 | further gather sites; unattended sites while the cap has room |
| 560 + 2 × `tech.age_priority` | technologies on the way to the next age |
| 300 + 4 × `econ.expand_eagerness` | another city |
| 440 + `mil.army_share_pct` + deficit | military unit |
| 430 + 2 × `mil.army_share_pct` | first military producer of a kind |
| 560–580 | trader, and the building that trains it, once two cities can trade |
| 880 | a site that earns energy by itself while the plans spend more energy than comes in (task 152) |
| 600 | such a site while a city has none (task 152) |
| 700 | a building that launches satellites whose bonuses count (`et_orbiter.bonus_cap`), once the player earns the resource of its upkeep; saved for (task 215) |
| 650 / 450 | the first / each further such satellite up to its `bonus_cap`, from a producer whose upkeep the player earns; the first is saved for (task 215) |
| 300–550 | other technologies, by what they improve |
| 220–520 | other buildings, by what they produce, research or unlock |
| 260 + `mil.defense_share_pct` | towers and forts, `defense_share / 25` per city |
| as above, at least 300 | a lost building put back; a lost producer as the best wish for what it makes (task 152) |

## Managers

- **Opening book** — the profile's `ai_opening_step` rows in order. A step
  holds when the player *has* the count, queued work included. A blocking
  step waits for resources; a step that is impossible for another reason (no
  producer yet, a missing prerequisite, no site) is waited for one minute and
  then skipped. `assign_workers` sets a floor for a resource; `scout` is
  passed over until part 2. The planner runs beside the book with what the
  book leaves.
- **Economy** — the worker target is `econ.worker_share_pct` of the
  population cap. It is handed out one worker at a time to the resource with
  the highest weight per worker: every resource starts equal, unpaid demand
  raises its weight, a full store lowers it. A resource never gets more
  workers than its commerce cap can use, or than its sites hold when no
  further site fits. Sites are built until the slots match; workers are
  trained while free slots (and a spare builder) lack hands. Part of the
  target is held back for worker types whose resource nobody gathers yet
  (scholars before the first university), so the population cap is not full
  of the wrong hands when their time comes — units cannot be disbanded.
- **Construction** — sites come from a spiral of tiles around each city,
  filtered by what the player knows (explored, buildable, required terrain,
  own territory, no known building or its one-tile lane, per-city limits)
  and confirmed with `World::check_placement`. Gather sites that take slots
  from a node terrain go where most of it is in reach. A new city goes
  inside the borders at least the city spacing away, where resources and
  open ground are richest (or further apart where the host asks for it,
  `Brain::set_city_spacing`, task 241). A failed search is not repeated until a city is
  finished, three more buildings stand, the age advances or a minute passes.
- **Research** — the next age's technology and, through prerequisites,
  everything it waits for come first; one other technology is offered, the
  best by its modifiers (income, population cap when crowded, city limit by
  eagerness, commerce cap when capped), the types it upgrades and what it
  unlocks.
- **Production** — while the army is below `mil.army_share_pct` of the
  population cap, the unit with the best damage per second (damage matrix ×
  armour of the enemy types remembered, or every armour class alike when
  none is known) times staying power per resource is trained; ramping prices
  spread the choice over types. Only units that can walk on the capital's
  ground are trained. Traders are trained up to the route limit once two own
  cities stand a route apart.
- **Difficulty** — think interval; an order budget (`orders_per_minute`,
  at most five seconds of it in reserve, at least one order; one per click, see "A human pace
  (task 182)"); reaction time; decision time (`decision_ticks`); `mistake_pct` (the
  runner-up technology, unit or wish is taken, and the main army may set off
  for a city before it can take it); `retreats`; `uses_formations`;
  `sees_all`.
- **First gather sites** (changed in part 2) — while the player has no site
  for a base resource, the price of the cheapest site it can build is kept
  back from every other purchase (unless a search for it has just failed),
  and the spot the site would take is kept free of other buildings in the
  same thought. Node sites are searched only at spots near tiles of their
  node terrain, found once per city. Without these a start could spend its
  last timber, give its only camp spot to a farm, or — once it had several
  cities — spend its lookup budget far from any mountain and never build a
  mine.

## Armies (part 2)

Every own fighter (armed, moving, neither worker, builder, trader, carrier,
ship nor orbital craft) belongs to one army; the role is chosen when it is
first seen: the fastest become **scouts** (`scout.units`), then the **home
guard** gets `mil.defense_share_pct` of the fighters, the **raiders**
`mil.raid_share_pct` once ten stand, and the rest is the **main army**. Each
army has a phase — gather, advance, retreat, respond — and remembers its
target, goal, the tick of the last change and its strength when it set off
(all in the saved bytes, layout version 2; version 1 still reads).

- **Strength** is hit points × damage per second of a type, scaled by the
  unit's health; a remembered building counts a quarter (it stands still).
- **Gather.** Idle members walk to the rally point. The main army waits for
  half its share of the army target (at least six, at most sixteen units),
  then needs `mil.attack_ratio_pct` of the known enemy army plus the defence
  around the target, and a target it **can take**: its damage against the
  target's armour (damage matrix) must destroy it before the defence there —
  the target, buildings and units seen lately — has cost it half its hit
  points. Targets are cities, capitals first, valued by price over danger
  and distance; while an enemy territory timer runs, every building that
  holds land is a target and the ratio is waived. With nothing known and no
  scout out, a large main army goes looking itself.
- **Advance.** Attack-move to the target, in formation when the difficulty
  `uses_formations`: every member is sent to the one point naming a formation
  chosen by its row, and the simulation lays the group out (since task 153; see
  "Armies and fleets in formation" below). Members already near the goal fight
  there; reinforcements stream out. A target
  gone, taken or forgotten gives the next one, or home; an advance that has
  not come within reach after four minutes, or not reached its target after
  six, marks it unreachable for a while. At a neutralised city the army goes
  for whatever enemy still stands in its radius (a worker inside a gather site
  keeps a city from being taken), and sweeps the radius when nothing is known.
- **Focus fire.** Members in a fight turn on the weakest armed enemy seen
  within their reach. Every such order comes out of the order budget, so a
  difficulty with few orders a minute leaves its units to pick their own.
- **Retreat** (when the difficulty `retreats`): half the army lost against a
  local enemy stronger than `mil.retreat_ratio_pct`, or the target no longer
  within its means; back to the rally point, then gather; the target is left
  alone for two minutes.
- **Mistakes.** `mistake_pct` of the thoughts in a minute of ticks send the
  main army at a city before it can take it (on top of the runner-up choices
  of part 1).
- **Respond.** Armed enemies seen lately inside own territory or a city's
  radius, for longer than the difficulty's `reaction_ticks`: the home guard attack-moves to the one nearest a city; armies at
  home join when the guard is weaker than the intruders; against more than
  twice everything at home they hold at the city instead. The alarm that
  ends the opening book and moves military wishes to the front now needs a
  hurt city or intruders stronger than the fighters at home.
- **Raiders** go after workers, traders and gather sites whose defence is
  less than half their strength.
- **Scouts** walk to the cell (8 × 8 tiles) nobody has stood in for longest,
  nearest first, on ground they can walk and away from known danger. Every
  own unit marks its cell, fighters the cells around it too.
- **Siege.** A quarter of the main army is trained of the type with the most
  damage per resource against the armour of the city it is after (or the
  most valuable one it knows).
- Memory of enemy units forgets a unit whose last place is in sight and
  empty.

## Space (part 2)

From the first age whose map scale rank is above 0 and in a world with star
systems:

- a building that trains spacecraft is wished for when the player has none;
- **ships** that can claim a presence body (its claim tag) go to the free
  resource bodies in reach (own system; every system on a route once the
  rank allows travel), by income over distance; `space.claim_eagerness`
  decides how many free bodies are worth a ship;
- **warships** (the escort, in the brain's armies) contest enemy-held
  bodies, guard own claims and, three or more, strike the orbit of a planet
  where enemy buildings are known, firing on what is seen below;
  the warship trained is the class (task 92) that gives the best exchange
  for its price against the enemy ships and craft seen, or, before any is
  seen, against one of every armed ship and craft the player could train;
- a **transport** loads a builder and some of the main army's troops at an
  own spaceport, flies (and travels) to a habitable planet without an own
  city — free planets first — lands on open ground, founds a city with the
  builder (troops ashore attack the nearest known enemy building), lifts off
  and takes the next planet (since task 173 never one where an enemy city is
  known: that one is invaded, see "Other worlds");
- a **scout ship** looks over the other worlds, and transports carry
  **invasions** to the enemy worlds it finds (task 173, "Other worlds");
- **orbital craft** (task 58: movement with `climb_ticks`) climb to their
  planet's orbit and defend it; a **launching carrier** (`et_container.launches`)
  waits at home while craft there board it, then joins the escort and
  launches them over its target; craft are trained to fill the carriers.
  Ground batteries are ordinary defensive buildings, and more than that on a
  planet the player sees bombarded (task 75, below).

Headless hosts generate a planet when a ship is first ordered into its orbit,
as the application does (`ai_match_cmd::generate_visited`).

Nothing above names a definition: types are found by component rows
(harvester, gather site, builder, producer, trader, territory, weapons),
technologies by their effects, modifiers and prerequisites.

## At sea (task 97)

Warships are the units that fight and move on water and on no ground (`Catalogue::sea_units`);
they are never enlisted in an army on land, never count as intruders for the home guard, and
the producers that train only them get no rally point on land. The naval manager (`navy.rs`)
leads them as the army `Navy`.

- **When.** The difficulty's rank is at least `sea.min_difficulty_rank` (default 1: the
  easiest level stays ashore) and the player has water near its capital (beside a dock, or
  within the capital's border), and an enemy can be reached from it by water: enemy warships
  remembered on the same sea, or an enemy building with water the navy can sail to within a
  warship's reach of it (a shore target) whose defences a warship the player can train
  outranges at the ground (task 153: before, a shore target alone called for a navy whose
  ships could not shell it, and they waited at the harbour all match). The dock itself is the construction manager's: it
  wishes for every building that trains fighters when the player has none.
- **How many.** `sea.navy_share_pct` (default 20) of the military target, or the enemy fleet
  seen times `mil.attack_ratio_pct` when that is more (at most twice the share: an arms race
  at sea leaves no army to win on land). The land army's target is the rest.
- **Which class.** The warship with the best exchange against what it has seen: the enemy
  warships and the aircraft that strike ships (before any is seen, one of every warship it
  could train), and once the enemy fleet is beaten (a squadron of three, stronger than the
  fleet seen by the attack ratio) the shore targets. The exchange is the production manager's
  (damage dealt times staying power over damage suffered, at the water layer), divided by the
  price twice: ships fight at range in numbers, where a fleet's strength grows with the square
  of its count. A building a ship outranges cannot hurt it. Against line ships this picks the
  escort, against a coast with towers and forts the line ship.
- **Missions.** Enemy warships off the own coast (within a city's border and eight tiles) are
  met by every sound ship. A squadron of three stronger than the enemy fleet by the attack
  ratio hunts it. With the enemy fleet beaten, the ships that outrange the defences around the
  nearest shore target (towers, forts and cities that fire at ships first, then cities, then
  any building) sail to water within their reach of it and shell it, at least two of them;
  the others keep the harbour. Nothing is hunted or shelled during the difficulty's grace
  period. A navy that has lost strength below `mil.retreat_ratio_pct` of its strength when it
  set off pulls back home for a minute (where the difficulty `retreats`).
- **Repair.** A ship below 40 % of its hit points goes home to the harbour. When the player
  can train a unit that heals ships and reaches them on the water (the repair drone), one is
  kept and mends the most damaged ship at home; a ship there stays until 85 %. Before such a
  unit, nothing mends a ship: a damaged ship keeps the harbour. Only such a unit is sent to
  mend: supply carts, which mend vehicles since task 140, cannot reach ships and are left with
  the army.

### Measured (task 97)

The duel map (`rom duel` without `--universe`: the fair one-world map, 160 tiles) is one
continent ringed by sea, so both starts are on the coast in most seeds; no new option was
needed. `sea_duel_report` plays seeds 1–10 of it with two `balanced:moderate` players and
conquest on (player one always the first side; the map is not redrawn for fairness as
`rom duel` does): 183 and 177 warships trained, 83 and 118 sunk, 26 and 19 enemy buildings
shelled from the sea, of which 22 and 12 fell; 7–2, one draw.

| Duel, 100 seeds | Before (0.0.87) | With the navy |
| --- | --- | --- |
| `balanced:moderate` vs `balanced:easiest` | 97–0, 3 draws, mean tick 46910 | 95–0, 5 draws, mean tick 52532 |
| `balanced:moderate` mirror | 51–42, 7 draws, mean tick 64178 | 50–41, 9 draws, mean tick 67173 |

The easiest level stays ashore, so against it the moderate player's navy is land army it
does not have: its wins come about five game minutes later on average.

## Bounded cost

A thought costs about 1–2 ms of processor time on the i7-6700HQ; the worst
measured in the match tables is 17 ms. Three limits keep it there: at most
four placement previews per thought (each scanned every entity until task 64), at most
60 000 tile lookups in site searches, and no second site search in a thought
once one came back empty-handed. Prices are computed from the rules and the
brain's own counts instead of `World::price`, which also scans every entity.

## Income bonus

`ai_difficulty.income_bonus_pct` is an ordinary modifier carried by a
technology of kind `handicap` that the difficulty names in `handicap_tech_id`
(the seed: `tech.handicap.income_25` on "toughest"). The host grants it at setup
with `World::grant_handicap` before the first tick; the validator keeps the
handicap's `income.*` modifiers equal to the bonus (`docs/database.md`,
"Handicaps"). `rom_ai::handicap_tech` still finds the same technology by its
modifiers, so `rom ai-match` grants it as before.

## In the application (task 64)

Every player other than the person (player one) and nature is played by a
brain (`crates/rom-app/src/computer.rs`). `--ai profile:difficulty,…` chooses
per computer slot (players 2, 3, … in order; a missing slot plays
`balanced:moderate`), `--ai none` leaves them idle; the launcher has the same
choice per slot ("Choose per slot…" beside `--ai`). The brains live on the
simulation thread: before every `World::step` each brain is asked for orders
(it thinks only on its own ticks) and they go through `World::submit` like the
person's, the brain hearing which were refused. With `--demo`, the demo driver
only moves the person's units. Think time shows in the `--stats` overlay and in
`--bench` output (`bench-detail computers=… think_ms_avg=… think_ms_max=…`).

Saves: `computer::save_match` / `load_match` put `Brain::save()` into
`player_ai_state` through `rom_save::save(…, ai_states)` and restore the brains
on load; a loaded match continues with the same orders and hashes (test
`a_save_with_brains_loads_and_continues_alike`).

### Simulation queries a brain can use now

- `World::price`, `World::check_placement`, `World::owned_types`,
  `World::population_used` no longer scan every entity: entities are indexed by
  owner and type, queued constructions live only in the pending orders, and
  overlap uses the per-tile building index. `World::type_counts(player)` gives
  what a player has of each type (sites and ships in transit included).
- `World::city_count`, `city_limit`, `city_covering`, `is_city_type`,
  `active_sources`, `pending_orders` (submitted, applied at the next step) and
  `rally(producer)` are public.
- Orders: `set_rally` (producer, point or entity; its own entity clears it) and
  `disband` (any unit without passengers aboard).

Task 65 adopted these in `rom-ai`: military producers get one `set_rally` each
to the rally point; idle workers with nothing to do are disbanded while the
population is full and the workers exceed their target. Counting still uses the
brain's own view (it already includes queued work).

## Headless matches

```sh
rom ai-match --db target/rules.db --seed 1 --players balanced:moderate,builder:tough \
    --ticks 72000 [--universe] [--trace 6000]
```

Players are `profile[:difficulty]` (`moderate` when left out). Without
`--universe` everyone shares one generated map; with it each race starts on
its home planet in a generated universe, as in the application. Every player
gets a city, five builders and 500 of each base resource. Victory rules are
off. Output: one line per player (age, cities, buildings, units, workers,
military, technologies, resources gathered, orders, rejected orders and the
longest run of them, the tick of each age), the rejection reasons, the state
hash; processor time of thinking goes to standard error. `--trace N` prints
every player's economy each N ticks.

## Strength and difficulty (task 65)

What changed in the brain, and why (each found in traced duels):

- **First mines.** Most stalls were a player with no metal income for the
  whole match: the only spot beside its rock had been built over before mines
  were known. While a node resource (metal, timber) has no gather site yet,
  other buildings keep four tiles off its node terrain around each city
  (`Ground::margin`). A site search cut short by the lookup allowance is tried
  again later instead of being given up for the situation.
- **Mistakes never spend savings.** The runner-up slip is not applied to a
  wish that reserves money; before, a careless mind spent the food it saved for
  the next age thought after thought and never left the first age.
- **The way to the next age gains priority** after four minutes in an age (20
  a minute, at most 400), so a long war cannot keep a player in one age.
- **Unit choice.** Counters are chosen against enemy *units* (buildings made
  every army a siege train that could not clear a city), and prices are
  weighed by how scarce each resource is to the player (`production::dearness`):
  a metal-starved player trains what it can pay for.
- **Cities** are wished for at 450 + 4 × `econ.expand_eagerness` (saved for
  from eagerness 50), and `city_limit` technologies count three times when every
  allowed city stands: food comes from farms, and farms from cities.
- **Difficulty in the economy**, from the existing `ai_difficulty` columns:
  demand and worker moves are paced at twice `reaction_ticks` (at least 100
  ticks); a thought that slips (`mistake_pct`) notices only resources without
  any gather site; workers are `worker_share × (200 − mistake_pct) / 200` and
  soldiers `army_share × (100 + 2 × mistake_pct) / 100` of the profile's shares
  (a careless mind over-arms: soldiers that fall in skirmishes instead of the
  growth and research that win wars — measured, an under-armed easiest beat
  moderate). Thinking speed, order budget and mistakes in research and wishes
  stay as before.
- **Struck-down cities.** The army's focus fire picks only targets its units
  can hit; workers leave sites of an own city that was struck down.

Measured on the i7-6700HQ (`rom duel`, 100 seeds, 8 jobs, 108 000-tick limit):

| Duel | Wins | Draws | Player 1 / 2 wins | Run time |
| --- | --- | --- | --- | --- |
| task 61: moderate – easiest | 27 – 16 | 57 | 36 / 7 | 34.6 min (4 jobs) |
| task 65: moderate – easiest | 13 – 7 | 80 | 9 / 11 | 35.6 min |
| task 65: moderate – moderate | 7 – 7 | 86 | 9 / 5 | 33.3 min |

**The target (90 wins, no draws) is not met.** The starts are now even (98 of
100 maps fair at the first draw; the first player no longer wins 36 of 43), the
stalls the traces showed are gone (no metal, siege-only armies, untouchable
wading citizens, a careless mind spending its age savings), and moderate beats
easiest, but most matches end in a stand-off: with even land both economies run
into the same commerce caps and farm limits, armies stay at 20–60 units, and an
attack on a capital meets the city's guns, towers and dozens of armed citizens
inside its radius; nobody can clear it to capture it. What would end them is
for task 66: an army that grows past the defence before it marches (it is
capped by `mil.army_share_pct` and food), a capture rule that unarmed-for-war
citizens do not hold, or a bigger skill gap between the difficulties than the
existing `ai_difficulty` columns give.

Solo (`rom ai-match --seed 1 --players balanced:<difficulty> --ticks 72000`):

| Difficulty | Age at 72 000 | Cities | Workers | Techs | Gathered |
| --- | --- | --- | --- | --- | --- |
| easiest | 4 | 6 | 83 | 43 | 56 884 |
| moderate | 4 | 6 | 94 | 45 | 74 469 |
| toughest | 6 | 6 | 101 | 66 | 93 192 |

Memory layout version 3 adds the age clock (age and the tick it began);
versions 1 and 2 still read.

## Capture that can be won, and armies that win it (task 67)

The capture rule changed (`docs/database.md`, "Capture and difficulty"): workers no
longer hold a struck-down city, and a city held at 0 hit points by attackers for
`city.capture_hold_ticks` falls even with defenders left. Traced duels then showed why
armies still did not finish a match, one cause after another:

- **Attrition.** Enemy land takes 60 hit points a period from every unit (down to 1)
  except beside its own supply. A siege of a few minutes left the whole wave at 1 hit
  point and any arrow killed it. The main army now takes **supply units**
  (`et_supply`, by component row): one per eight members is wished for at 720 (ahead of
  more soldiers), a gathered army waits up to three minutes for three of them at the
  rally point, and while it advances they walk beside members spread along the body of
  the army (two orders a thought at most). Task 227 removed attrition; the supply units
  stay with the army as they were, for the vehicles they repair (task 140).
- **Waves that never left.** A unit sent to a point inside a building has no path; the
  army now aims at the edge of the target's footprint on its own side. A rally point
  in the middle of the town got boxed in by buildings: it now lies just beyond the
  capital's economic radius inside own borders, a 7 × 7 square around it is kept free
  of buildings, and when six units fail to find a path from one place within a minute
  the nearest own building other than a city there is pulled down (`raze`) and, if the
  place is the rally point, the rally point moves to the next direction (never a gather
  site is pulled down: an early version razed a start's only woodcutter's camp). An
  advance with no target (a search for the enemy) is given up after four minutes.
- **Waves that trickled.** Units that join after a wave set off wait at the rally point
  for the next one (during the first minute every member belongs to the wave), and the
  armies take their orders before the wishes while one is on the march (two thirds of
  the order budget), so a wave is not sent off a few units a thought.
- **Decisive waves.** A wave sets off only when it exceeds `mil.attack_ratio_pct` of
  the defence measured at its target: the strongest defence seen around that city
  (units seen lately, every remembered building, armed ones at full strength), and the
  strength of every wave that lost half of itself there; a measure counts half after
  20 game minutes. After 40 minutes of a match the ratio a wave needs falls by two
  points a minute, to 80 % at least: equal armies would otherwise wait for each other
  until the end. A wave keeps fighting while it has two thirds of its strength, and a
  city it holds at 0 hit points is held, not given up. A blunder (`mistake_pct`) lowers
  the ratio to 100 % instead of ignoring it. A captured enemy capital is held by the
  main army until its owner falls; an own city struck down calls every army home.
- **Knowing where to go.** With no enemy city known the main army goes looking even
  when a scout is out; scouts judge danger by enemy units only (walls and towers can be
  walked around), and a place no path leads to counts as looked at. Targets are judged
  reachable when most of the army's kinds can walk there.
- **Spending surplus.** Two technologies besides the way to the next age are wished
  for each thought, more when every earned resource has 1000 or more in store;
  upgrades of fielded military types are valued by how many are fielded; a research
  queues behind training at a busy producer (the building that trains a line also
  researches its upgrades, and never stood idle). With a surplus the army target grows
  to the room the population cap leaves. An army below half its target is wished for
  at 700. A resource with fewer than half the slots its workers need saves for its next
  site.
- **Difficulty that decides.** New `ai_difficulty` columns (`grace_ticks`,
  `first_wave_max`, `wave_growth_per_hour`, `army_vs_enemy_pct`, `economy_pct`; values
  in `database.md`). `easiest` leaves an opponent's town alone for thirty minutes, sends at
  most five units in its first wave (ten more per hour), keeps its army within 40 % of
  the largest enemy army it has seen and keeps half its profile's workers; `easy`
  ten minutes, eight units, 80 %, 80 %. Scouts hold their fire during the grace period:
  they look, and strike no town. The brain does not know which player is a
  person, so this holds against every opponent.
- **Fair duel starts** (`rom duel`): besides land, the best gather site each start can
  place on each node terrain must work at least 60 % of the node tiles of the other's
  (a start whose only woodcutter's camp reached one tree stalled for half an hour).

Measured on the i7-6700HQ (`rom duel`, 100 seeds, 8 jobs, 108 000-tick limit):

| Duel | Wins | Draws | Player 1 / 2 wins | Run time |
| --- | --- | --- | --- | --- |
| 0.0.63: moderate – easiest | 29 – 9 | 62 | 22 / 16 | 26.1 min (4 jobs) |
| task 67: moderate – easiest | 85 – 3 | 12 | 44 / 44 | 4.6 min |
| task 67: moderate – moderate | 37 – 36 | 27 | 33 / 40 | 6.8 min |

**The targets (90 wins and at most 5 draws; at most 10 draws in the mirror) are not
met.** What is left: armies of equal strength cannot break a defended city (cities,
towers and forts fire, citizens fight, the hold takes two minutes), so mirrors end
level; some starts still stall in their first age; a few armies get boxed in faster
than they are freed.

Task 68 adopted in `rom-ai`: warships over an enemy world with nothing in sight move
within the orbit to the nearest enemy building remembered there (ships hold still in
orbit); warships with nothing to do patrol the home orbit (a great circle through the
capital); no orbital strike during the grace period. The colony transport keeps task
68's stop-gaps deliberately: it lands near a home city before troops board (boarding is
refused in orbit) and lifts off once loaded; a builder busy constructing may be taken
when no idle one is near. Traders that fly (the space freighter: a spacecraft with
`et_trader.runs_routes`) are trained when own cities stand on two planets of one star
system, up to half the route limit, and run a route to an own city on another planet
of their system; walking traders keep routes on one planet (before, the best trader by
income was taken for every route, so a freighter would have been trained for a route
it cannot run). A satellite (the ship that sees farthest and neither claims, carries nor
trades, unarmed or bound to its orbit: armed since task 134, it is still the watcher and never
a warship or an army unit) is wished for over every planet with a spaceport. Cities, towers and
forts that fire count at full strength in the measured defence.

## Every strength has an answer; armies that break a city (task 71)

### The owner's rule and `rom fight-matrix`

> "Even if one unit outranges and outbeats the direct target type (like cannons vs
> buildings), its countermeasure should either be effective or be one upgrade away of being
> effective." (owner, 2026-11-16)

```sh
rom fight-matrix --db target/rules.db [--ages 0..13] [--seeds 3] [--jobs 4] [--all]
rom fight-matrix --db target/rules.db --ages 1 --fight unit.catapult,bld.city   # one pairing
```

Everything is read from the rules (`crates/rom-cli/src/fight_matrix_cmd.rs`):

- **The fighters of an age**: armed types the faction can make whose first age is that one
  or earlier, the newest of each upgrade line; units that only fight (no worker, builder,
  trader or carrier) and buildings with a weapon; only what stands on plain ground or flies
  (ships and orbital craft are left out: their fights need water or an orbit).
- **Outranges**: the reach of A's weapons at B's layer, plus B's half footprint (weapons
  measure to a building's edge), is more than B's reach at A's layer plus A's; a B with no
  weapon for A's layer is outranged by any A that can hit it.
- **A fight**: both sides spend three times the dearer side's price (a type's `cost`, or for
  a building upgraded in place the price of what it is made from), at most 24 of a type,
  on a 112 × 64 plain map, the sides 6 tiles beyond both reaches apart; every unit
  attack-moves to the other side's middle (sent on again when idle, as a player would),
  buildings fire on their own; both sides see the whole field (an unarmed observer of the
  farthest-seeing type stands far off each side: a real army brings scouts, and siege sees
  little by itself); no victory rules. It ends when one side has nothing armed left, or
  after five game minutes. Each side's result is the share of its starting value it still
  holds (price × hit points left; a captured city is lost).
- **The measure (fixed)**: a side wins a seed when it holds a larger share than the other;
  it wins the pairing when it wins most of three seeds.
- **A strength**: A outranges B and wins the pairing against B. **Its answer**: a mobile
  fighter C of the same age (a sally) that wins the pairing against A, with no research
  beyond the age's units; failing that, with one research of the age (a technology whose
  age requirement is met, not an age advance, project or handicap, with an owner modifier
  on attack, range, hit points, armour or speed that applies to C).
- The command prints one row per strength and the roster of each age, and fails when a
  strength has no answer; the test `every_strength_has_an_answer` runs the whole matrix.
- **At sea and between ships (task 92).** Sea rows (`sea_matrix.rs`): warships (units that
  cross open water and not the shore, the newest of each class) fight on a field whose halves
  are each side's ground, water beside the plain shore; a row is a strength a warship takes
  part in, answered by any mobile type of the age or, for a warship, a building ashore. Ship
  against ship rows (`orbit_matrix::measure_space_age`): the armed ships and craft of an age in
  one orbit. Tests `every_sea_strength_has_an_answer` and
  `every_ship_against_ship_strength_has_an_answer`; `--no-sea`, `--sea-fight a,b`.

### The matrix (task 71 rules, 3 seeds)

| Age | Strength | Outranges and beats | Answer | Research | Answer's fights (won, value left) |
| --- | --- | --- | --- | --- | --- |
| age.ancient | city | slinger | spearman | - | 3/3 (61‰ left vs 0‰) |
| age.ancient | slinger | scout | spearman | - | 3/3 (488‰ left vs 0‰) |
| age.classical | city | archer | catapult | - | 3/3 (683‰ left vs 0‰) |
| age.classical | tower | hoplite | catapult | - | 3/3 (1000‰ left vs 0‰) |
| age.classical | archer | scout | catapult | - | 3/3 (890‰ left vs 0‰) |
| age.classical | catapult | city | scout | - | 3/3 (536‰ left vs 0‰) |
| age.medieval | city | crossbowman | trebuchet | - | 3/3 (679‰ left vs 0‰) |
| age.medieval | tower | pikeman | trebuchet | - | 3/3 (1000‰ left vs 0‰) |
| age.medieval | fort | pikeman | trebuchet | - | 3/3 (865‰ left vs 0‰) |
| age.medieval | crossbowman | scout | trebuchet | - | 3/3 (777‰ left vs 0‰) |
| age.medieval | trebuchet | city | scout | - | 3/3 (547‰ left vs 0‰) |
| age.gunpowder | city | scout | bombard | - | 3/3 (718‰ left vs 0‰) |
| age.gunpowder | tower | musketeer | bombard | - | 3/3 (1000‰ left vs 0‰) |
| age.gunpowder | fort | musketeer | bombard | - | 3/3 (940‰ left vs 0‰) |
| age.gunpowder | musketeer | scout | bombard | - | 3/3 (915‰ left vs 0‰) |
| age.gunpowder | arquebusier | scout | bombard | - | 3/3 (946‰ left vs 0‰) |
| age.gunpowder | bombard | city | scout | - | 3/3 (544‰ left vs 0‰) |
| age.enlightenment | city | ranger | cannon | - | 3/3 (776‰ left vs 0‰) |
| age.enlightenment | bastion | fusilier | cannon | - | 3/3 (1000‰ left vs 0‰) |
| age.enlightenment | star_fort | fusilier | cannon | - | 3/3 (958‰ left vs 0‰) |
| age.enlightenment | fusilier | ranger | cannon | - | 3/3 (942‰ left vs 0‰) |
| age.enlightenment | light_infantry | ranger | cannon | - | 3/3 (967‰ left vs 0‰) |
| age.enlightenment | cannon | city | ranger | - | 3/3 (596‰ left vs 0‰) |
| age.industrial | city | ranger | field_gun | - | 3/3 (790‰ left vs 0‰) |
| age.industrial | bastion | rifleman | field_gun | - | 3/3 (1000‰ left vs 0‰) |
| age.industrial | star_fort | rifleman | field_gun | - | 3/3 (1000‰ left vs 0‰) |
| age.industrial | rifleman | ranger | field_gun | - | 3/3 (940‰ left vs 0‰) |
| age.industrial | machine_gunner | ranger | field_gun | - | 3/3 (970‰ left vs 0‰) |
| age.industrial | anti_tank_rifleman | machine_gunner | field_gun | - | 3/3 (883‰ left vs 0‰) |
| age.industrial | armoured_car | ranger | field_gun | - | 3/3 (859‰ left vs 0‰) |
| age.industrial | light_tank | ranger | field_gun | - | 3/3 (859‰ left vs 0‰) |
| age.industrial | field_gun | city | ranger | - | 3/3 (513‰ left vs 0‰) |
| age.modern | city | ranger | howitzer | - | 3/3 (811‰ left vs 0‰) |
| age.modern | bunker | infantry | howitzer | - | 3/3 (1000‰ left vs 0‰) |
| age.modern | fortress | infantry | howitzer | - | 3/3 (1000‰ left vs 0‰) |
| age.modern | infantry | ranger | bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.modern | heavy_machine_gunner | ranger | bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.modern | bazooka_team | heavy_machine_gunner | bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.modern | ranger | flak_gun | bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.modern | scout_car | ranger | bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.modern | tank | ranger | bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.modern | howitzer | city | bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.modern | flak_gun | fighter | infantry | - | 3/3 (1000‰ left vs 0‰) |
| age.modern | fighter | bomber | flak_gun | - | 3/3 (1000‰ left vs 0‰) |
| age.modern | bomber | city | fighter | - | 3/3 (1000‰ left vs 0‰) |
| age.information | city | recon_drone | rocket_artillery | - | 3/3 (826‰ left vs 0‰) |
| age.information | bunker | assault_infantry | rocket_artillery | - | 3/3 (1000‰ left vs 0‰) |
| age.information | fortress | assault_infantry | rocket_artillery | - | 3/3 (1000‰ left vs 0‰) |
| age.information | assault_infantry | recon_drone | strategic_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.information | gun_drone | recon_drone | strategic_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.information | missile_team | recon_drone | strategic_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.information | recon_drone | missile_launcher | strategic_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.information | scout_car | recon_drone | strategic_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.information | main_battle_tank | recon_drone | strategic_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.information | rocket_artillery | city | strategic_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.information | missile_launcher | jet_fighter | assault_infantry | - | 3/3 (1000‰ left vs 0‰) |
| age.information | jet_fighter | strategic_bomber | missile_launcher | - | 3/3 (1000‰ left vs 0‰) |
| age.information | strategic_bomber | city | jet_fighter | - | 3/3 (1000‰ left vs 0‰) |
| age.automation | city | recon_drone | rocket_artillery | - | 3/3 (826‰ left vs 0‰) |
| age.automation | defence_turret | combat_robot | rocket_artillery | - | 3/3 (1000‰ left vs 0‰) |
| age.automation | fortress | combat_robot | rocket_artillery | - | 3/3 (1000‰ left vs 0‰) |
| age.automation | combat_robot | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.automation | gun_drone | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.automation | missile_team | combat_robot | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.automation | recon_drone | missile_launcher | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.automation | hovercraft | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.automation | robot_tank | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.automation | rocket_artillery | city | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.automation | missile_launcher | drone_fighter | combat_robot | - | 3/3 (1000‰ left vs 0‰) |
| age.automation | drone_fighter | drone_bomber | missile_launcher | - | 3/3 (1000‰ left vs 0‰) |
| age.automation | drone_bomber | city | drone_fighter | - | 3/3 (1000‰ left vs 0‰) |
| age.fusion | city | recon_drone | railgun_battery | - | 3/3 (855‰ left vs 0‰) |
| age.fusion | defence_turret | exo_trooper | railgun_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.fusion | citadel | exo_trooper | railgun_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.fusion | exo_trooper | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.fusion | pulse_gunner | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.fusion | railgun_team | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.fusion | recon_drone | laser_battery | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.fusion | hovercraft | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.fusion | fusion_tank | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.fusion | railgun_battery | city | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.fusion | laser_battery | interceptor | exo_trooper | - | 3/3 (1000‰ left vs 0‰) |
| age.fusion | interceptor | drone_bomber | laser_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.fusion | drone_bomber | city | interceptor | - | 3/3 (1000‰ left vs 0‰) |
| age.starfaring | city | recon_drone | railgun_battery | - | 3/3 (855‰ left vs 0‰) |
| age.starfaring | defence_turret | marine | railgun_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.starfaring | citadel | marine | railgun_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.starfaring | marine | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.starfaring | pulse_gunner | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.starfaring | railgun_team | marine | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.starfaring | recon_drone | laser_battery | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.starfaring | grav_skimmer | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.starfaring | fusion_tank | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.starfaring | railgun_battery | city | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.starfaring | laser_battery | interceptor | marine | - | 3/3 (1000‰ left vs 0‰) |
| age.starfaring | interceptor | drone_bomber | laser_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.starfaring | drone_bomber | city | interceptor | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | city | recon_drone | railgun_battery | - | 3/3 (855‰ left vs 0‰) |
| age.expansion | defence_turret | marine | railgun_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | citadel | marine | railgun_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | marine | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | beam_trooper | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | railgun_team | marine | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | recon_drone | laser_battery | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | grav_skimmer | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | grav_tank | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | railgun_battery | city | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | laser_battery | interceptor | marine | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | interceptor | drone_bomber | laser_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | drone_bomber | city | interceptor | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | city | recon_drone | railgun_battery | - | 3/3 (855‰ left vs 0‰) |
| age.abundance | defence_turret | shock_marine | railgun_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | citadel | shock_marine | railgun_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | shock_marine | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | beam_trooper | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | railgun_team | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | recon_drone | laser_battery | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | grav_skimmer | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | grav_tank | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | railgun_battery | city | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | laser_battery | interceptor | shock_marine | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | interceptor | drone_bomber | laser_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | drone_bomber | city | interceptor | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | city | recon_drone | railgun_battery | - | 3/3 (855‰ left vs 0‰) |
| age.galactic | defence_turret | shock_marine | railgun_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | citadel | shock_marine | railgun_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | shock_marine | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | beam_trooper | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | railgun_team | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | recon_drone | laser_battery | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | grav_skimmer | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | grav_tank | recon_drone | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | railgun_battery | city | drone_bomber | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | laser_battery | interceptor | shock_marine | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | interceptor | drone_bomber | laser_battery | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | drone_bomber | city | interceptor | - | 3/3 (1000‰ left vs 0‰) |

The fighters of each age:

- age.ancient: city, spearman, slinger, scout
- age.classical: city, tower, hoplite, archer, scout, horseman, cataphract, catapult
- age.medieval: city, tower, fort, pikeman, crossbowman, scout, light_cavalry, knight, trebuchet
- age.gunpowder: city, tower, fort, musketeer, arquebusier, scout, hussar, cuirassier, bombard
- age.enlightenment: city, bastion, star_fort, fusilier, light_infantry, ranger, dragoon, lancer, cannon
- age.industrial: city, bastion, star_fort, rifleman, machine_gunner, anti_tank_rifleman, ranger, armoured_car, light_tank, field_gun, biplane
- age.modern: city, bunker, fortress, infantry, heavy_machine_gunner, bazooka_team, ranger, scout_car, tank, howitzer, flak_gun, fighter, bomber
- age.information: city, bunker, fortress, assault_infantry, gun_drone, missile_team, recon_drone, scout_car, main_battle_tank, rocket_artillery, missile_launcher, jet_fighter, strategic_bomber
- age.automation: city, defence_turret, fortress, combat_robot, gun_drone, missile_team, recon_drone, hovercraft, robot_tank, rocket_artillery, missile_launcher, drone_fighter, drone_bomber
- age.fusion: city, defence_turret, citadel, exo_trooper, pulse_gunner, railgun_team, recon_drone, hovercraft, fusion_tank, railgun_battery, laser_battery, interceptor, drone_bomber
- age.starfaring: city, defence_turret, citadel, marine, pulse_gunner, railgun_team, recon_drone, grav_skimmer, fusion_tank, railgun_battery, laser_battery, interceptor, drone_bomber
- age.expansion: city, defence_turret, citadel, marine, beam_trooper, railgun_team, recon_drone, grav_skimmer, grav_tank, railgun_battery, laser_battery, interceptor, drone_bomber
- age.abundance: city, defence_turret, citadel, shock_marine, beam_trooper, railgun_team, recon_drone, grav_skimmer, grav_tank, railgun_battery, laser_battery, interceptor, drone_bomber
- age.galactic: city, defence_turret, citadel, shock_marine, beam_trooper, railgun_team, recon_drone, grav_skimmer, grav_tank, railgun_battery, laser_battery, interceptor, drone_bomber

Without an answer on the 0.0.67 rules (same command):

| Age | Strength | Outranges and beats | Best try | Research | Its fights |
| --- | --- | --- | --- | --- | --- |
| age.ancient | city | spearman | spearman | - | 0/3 (0‰ left vs 924‰) NO ANSWER |
| age.ancient | tower | spearman | spearman | - | 0/3 (0‰ left vs 981‰) NO ANSWER |
| age.classical | catapult | city | horseman | - | 0/3 (0‰ left vs 946‰) NO ANSWER |
| age.medieval | trebuchet | city | light_cavalry | - | 0/3 (0‰ left vs 952‰) NO ANSWER |
| age.gunpowder | bombard | city | musketeer | - | 0/3 (0‰ left vs 754‰) NO ANSWER |
| age.enlightenment | cannon | city | fusilier | - | 0/3 (0‰ left vs 777‰) NO ANSWER |
| age.industrial | field_gun | city | biplane | - | 0/3 (1000‰ left vs 1000‰) NO ANSWER |

### What changed in the data (details in `docs/database.md`, "Counters and siege")

Siege is a `vehicle` with a 3-tile dead zone (`range_min`), melee does 150 % to
structures, attrition is 30 hit points a period, the tower comes in the classical age, and
woodcutter's camps and mines draw from 7 tiles. Before (0.0.67 rules) the matrix found 137
strengths and 7 without an answer: the city and the tower of the first age (nothing of that
age beat them at equal cost) and siege from the classical to the industrial age (it
outranged and beat every unit of its age, cavalry included; in the industrial age only the
biplane, which cannot hit the ground, was left to try). After: 136 strengths, none without
an answer.

### What changed in the computer players

- **Siege goes with an escort.** A type with a dead zone (`range_min` > 0, read from the
  weapon row) is never chosen as the bulk of an army; it comes only from the siege wish (a
  quarter of the main army, the type with most damage per resource against the target's
  armour), always joins the main army, and a gathered wave waits up to three minutes for
  one siege engine per six units when its target is a building that siege serves best.
  Formations put it behind the line.
- **Defenders answer siege.** Focus fire takes enemy siege first among armed enemies in
  reach; unit choice weighs each candidate by the exchange a fight would give against the
  enemies seen: damage dealt × staying power ÷ damage suffered, where an enemy weapon that
  cannot hit the candidate's layer, or whose dead zone is beyond the candidate's reach,
  deals nothing (so fast melee is valued against siege, as the matrix measures).
- **Lanes, not razing.** Buildings other than mines and woodcutter's camps (whose spot the
  deposit decides) are placed only with a free tile around them; with no such spot they
  wait. Razing to free boxed-in units stays as the last resort.
- **First-age stalls.** Traced: a capital ringed by rock had no spot left for its library
  and farms because the ground kept free near rock for a later mine took it all; the brain
  then issued no order for the whole match (seeds 91 and 92 of the moderate–easiest duel).
  That ground is now a preference: a second search ignores it. A town whose rock lay at the
  edge of its radius never placed a mine (no metal all match: seeds 15, 38, 73, 77): node
  sites draw from 7 tiles instead of 6, and new cities favour node terrain of a resource
  the player has no site for.
- **A defence during the grace period stays a defence.** Answering intruders before the
  difficulty's `grace_ticks`, the responding units guard the own city nearest them instead
  of following them to the other town (an easiest player's home guard chased a person's
  sentries into their town and struck a building at 28:55, inside its 30-minute grace).
- **Patience.** From 30 game minutes (was 40) the ratio a wave needs falls three points a
  minute (was two), to 60 % (was 80 %): siege now breaks walls that are measured at full
  strength.

### Measured (task 71)

On the i7-6700HQ, `rom duel`, 100 seeds, 8 jobs, 108 000-tick limit (the machine was
shared with another task's builds, so run times are rough):

| Duel | Wins | Draws | Player 1 / 2 wins | Run time |
| --- | --- | --- | --- | --- |
| 0.0.67: moderate – easiest | 85 – 3 | 12 | 44 / 44 | 6.2 min |
| 0.0.67: moderate – moderate | 37 – 36 | 27 | 33 / 40 | 20.0 min (shared) |
| task 71: moderate – easiest | 93 – 1 | 6 | 46 / 48 | 3.9 min |
| task 71: moderate – moderate | 48 – 39 | 13 | 46 / 41 | 7.0 min |

Draws of moderate – easiest (seeds 14, 15, 21, 23, 38, 90), traced: in 21 and 90 the
moderate player had one woodcutter's camp of four slots all match (timber +40 a period, one
or two cities, ages 2–3 against the easiest player's 4–6) while metal piled up past 10 000;
in 23 it reached the automation age with 72 units and seven cities, but the easiest
player's single town had no path in (46 `attack_move` orders failed `no_path`; the raiders
stood 48–64 tiles off); in 14 it had the larger economy but lost its waves at the easiest
player's walls, ending an age behind with 3 units; 15 and 38 were metal-starved in earlier
traces of nearly the same code (no mine placed).
Seed 8 is the one
easiest win (moderate ended in the medieval age). The mirror draws all end in the
enlightenment age with both capitals untouched: armies of 2–20 units trade raiders and
responses all match and no wave masses (traced seeds 16, 42, 61).

**The targets are not all met.** Moderate wins 93 (target 90) but draws 6 (target 5); the
mirror has 13 draws (target 10). The runs during the task show how much the result moves
with one change: with woodcutter's camps and mines drawing from 8 tiles instead of 7 the
moderate – easiest duel was 96 – 0 with 4 draws but the mirror had 11–12; with 6 tiles the
mirror had 7 draws but moderate – easiest 7–8. A half-way table and the traced causes are
in the task report; what is left is economy (food and timber cap every army while metal and
knowledge pile up in the thousands) rather than combat.

First attack on a person (`rom first-attack --seeds 1..8`):

| Difficulty | First wave 0.0.67 | First wave task 71 | First building hit 0.0.67 | First building hit task 71 |
| --- | --- | --- | --- | --- |
| easiest | 36:46 / 46:41, 7 units | 42:01 / 45:04, 7 units | 38:22 / 45:29 | 31:34 / 45:15 |
| easy | 44:34 / 45:13, 16 units | 18:40 / 19:44, 10 units | 31:58 / 44:53 | 17:43 / 30:29 |
| moderate | 22:07 / 23:46, 16 units | 21:07 / 23:42, 15 units | 23:37 / 25:50 | 5:05 / 23:37 |
| tough | 22:16 / 25:02, 13 units | 21:25 / 23:44, 14 units | 23:10 / 25:29 | 5:21 / 22:07 |
| tougher | 22:22 / 23:56, 15 units | 20:26 / 22:07, 13 units | 22:36 / 25:01 | 21:13 / 24:40 |
| toughest | 20:39 / 22:14, 16 units | 19:49 / 20:35, 15 units | 20:40 / 23:27 | 16:40 / 22:08 |

(earliest / mean). The hard levels are no gentler. At easiest the mean first hit is the
same (45:15, was 45:29) and every hit now comes after its 30-minute grace; the earliest is
earlier than before (31:34, was 38:22) and one seed in eight saw no attack (was two).

## Economies that do not stall; a gentle easy level (task 78)

Task 71's remaining draws traced to the economy, not to combat. Traced again on 0.0.69 with
the gather sites now printed by `rom duel` (`sites=` in the result line and the trace):

- **One small woodcutter's camp all match** (seeds 21, 90): the start's wood lay hard by the
  town centre and the shore. The opening placed its camp at tick 1 where it reached four trees
  of nine (with a free tile kept round every building, the spot beside the centre was never
  tried), and no second camp ever fitted. Timber stayed at +40 a period; the city that would
  have reached other wood costs 300 timber and was never saved for, because the way to the
  next age and the soldiers held the one reservation, so the town stayed alone until minute
  65–75 with metal past 10 000.
- **No mine all match** (seeds 15, 38): the only rock lay beside the capital and a farm or the
  second woodcutter's camp took the one spot a mine could have had, minutes before mines were
  known (the ground near rock was kept free only as a preference, and node sites ignored it).
- **A camp of one slot** (seed 50 during this task): the opening camp was placed where it
  reached one tree; the next camp, paid in timber, waited behind the way to the next age, which
  held the savings, and timber came in at +10 a period for the whole match.
- **No path into a town** (seed 23): the attack-moves failed 50 tiles out with nothing near
  the units (terrain, not a wall); with the economy fixed the duel is won before that.

What changed in `rom-ai`:

- **Room for every node site.** In each thought that builds, the spot the first site of every
  node resource would take is kept free (`Hold::First`), also for a resource whose age has not
  come (`Hold::Coming`: rock before mines are known), and for a resource whose sites hold fewer
  workers than twice the commerce cap pays for, the spot of its next site (`Hold::Next`). Other
  buildings give up the next-site spots first, then the coming ones, and never the first site's
  spot of a resource the player can build (`Keep` passes in `sites::find_site`; a town on a small
  island still gets its farms). A node site never takes the spot kept for another type, and
  the spots are kept also while a node site is being placed (else the next woodcutter's camp
  took the only spot beside the rock while a mine was looked for). The firmest are kept
  first. Spots are judged on what the player knows, without a placement preview
  (`sites::node_spot`).
- **Camps where the wood is.** A node site may stand hard by another building when that spot
  reaches clearly more of the deposit (three slots or half as many again), unless it would cut a
  way: the free tiles round it must still reach each other within ten tiles, or all but one of
  the regions they lead to must be small closed pockets (`sites::cuts_a_way`; an early version
  without the test shut a town's workers in, one without the pockets left a mine beside a
  five-tile rock unbuilt).
- **Starved sites first.** A site for a resource with fewer than half the slots its workers need,
  paid in that very resource, is wished for at 1100, above the way to the next age at its most
  urgent; it reserves its price.
- **A city where the resource is.** A resource is *stuck* when the last search for its site came
  back empty with as many cities and in the same age as now, its sites are full, the commerce
  cap would pay for more hands and the plans lack it. Then another city is wished for at 850 with
  its price reserved (ahead of soldiers and the next age), the city limit technology is valued as
  by the most eager profile, and the new city goes where the node terrain of the stuck resource
  is (as already for a resource with no site).
- **Breaking a way in.** When members of an advancing army failed with `no_path` three times in a
  minute (the simulation's order failures), every member that can hit it strikes the remembered
  enemy building nearest the army's front within eight tiles of the straight way to the goal; one
  that cannot be reached either fails too and is left alone, and the next is tried (`army::breach`).
  The march itself already strikes buildings in its way (`attack_move`); in the traced duels the
  remaining `no_path` failures were terrain.
- **Market trade** of surplus is not possible: the rules have no order that sells a resource
  (trade routes bring wealth only). Surplus goes into research and the army as before.

Easy is gentle again (data only, `docs/database.md`): `grace_ticks` 54000 (45 minutes) for easy
and 57600 (48 minutes) for easiest: with economies that no longer stall the low levels' armies
are ready sooner (easiest's first wave came at 36 minutes with its old 30-minute grace).

### Measured (task 78)

On the i7-6700HQ, `rom duel`, 100 seeds, 8 jobs, 108 000-tick limit. The machine was shared
with other tasks' builds and tests (load 15–25), so run times are rough.

| Duel | Wins | Draws | Player 1 / 2 wins | Run time |
| --- | --- | --- | --- | --- |
| 0.0.69: moderate – easiest | 93 – 1 | 6 | 46 / 48 | 6.8 min (6 jobs) |
| 0.0.69: moderate – moderate | 48 – 39 | 13 | 46 / 41 | 9.3 min (6 jobs) |
| task 78: moderate – easiest | 96 – 0 | 4 | 48 / 48 | 7.3 min |
| task 78: moderate – moderate | 53 – 42 | 5 | 46 / 49 (read from which side kept its sites) | 14.0 min |

Single gather sites at the end (`sites=`; 0.0.69 did not print them): the moderate player ended
7 of the 100 moderate – easiest matches with one woodcutter's camp or one mine (seeds 4, 5, 27,
29, 31, 90, 91; in 4, 5, 27 and 31 it won anyway, with a site of 5–10 slots), and 2 of the
mirror's winners with one mine (41, 77). Each is a start whose only wood or rock in reach
holds one site. The card's measure (no single site of a spent resource) is therefore not met on
those maps. Draws of moderate – easiest, traced (`--trace 12000`):

- **seed 14**: the moderate player leads (age 5 against 4, 51 soldiers, 10 000 timber and
  13 000 metal in store) but food is its cap (four cities, twenty farms, +180 a period) and its
  armies spend the last half hour answering the easiest player's raiders inside its borders.
- **seed 29**: the only rock in its land is five tiles beside the capital, in a pocket closed by
  the town centre; a mine there would shut in what the town trains, so none is built and metal
  stays at 9. An army of 85 without metal units answers raids and kills 18.
- **seed 90**: the start's only wood is seven tiles beside the capital (one camp of seven
  slots, timber +87); 18 attack-moves failed with `no_path` (terrain: the army stands with no
  building in its way).
- **seed 91**: an island capital with no rock in reach (metal +0), so three soldiers at the end.

Of the causes task 71 traced, the single small camp of a town whose wood lay beside its centre
(21), the missing mine (15, 38) and the stalled first ages no longer draw; seed 90 still has
room for only one camp. Determinism: the four draws traced again (other jobs, stepped in trace
chunks) and seeds 1–3 of the mirror run alone gave the hashes of the 100-seed runs.

First attack on a person (`rom first-attack --seeds 1..8`, earliest / mean):

| Difficulty | First wave 0.0.69 | First wave task 78 | First building hit 0.0.69 | First building hit task 78 |
| --- | --- | --- | --- | --- |
| easiest | 42:01 / 45:04, 7 units | 48:01 / 51:29, 5 units | 31:34 / 45:15 | 48:27 / 52:05 |
| easy | 18:40 / 19:44, 10 units | 45:01 / 45:38, 8 units | 17:43 / 30:29 | 45:11 / 46:05 |
| moderate | 21:07 / 23:42, 15 units | 17:51 / 22:27, 15 units | 5:05 / 23:37 | 18:03 / 23:18 |
| tough | 21:25 / 23:44, 14 units | 21:26 / 23:52, 13 units | 5:21 / 22:07 | 23:08 / 26:29 |
| tougher | 20:26 / 22:07, 13 units | 14:34 / 21:31, 14 units | 21:13 / 24:40 | 22:18 / 23:55 |
| toughest | 19:49 / 20:35, 15 units | 18:54 / 21:39, 15 units | 16:40 / 22:08 | 18:25 / 22:23 |

Easy is back where 0.0.67 had it (44:34 / 45:13) and easiest comes last. The hard levels are
within a minute of 0.0.69: their first waves are as early or earlier except toughest's mean
(a minute later) and tough's (eight seconds); their first building hit comes later where 0.0.69
had a raider strike a building in the first six minutes.

`rom fight-matrix` (the owner's counter rule, unchanged data): 136 strengths, none without an
answer (2.8 min, 2 jobs).

## Automated colonies and their governors (task 73)

An automated colony (abundance age, `docs/database.md` "Automated colonies") keeps the sites its
type lists in `et_colony_site` standing in its area. The keeping is done by **the governor**,
`rom_ai::governor`, which is not part of a brain:

- **Every owner, people included.** Hosts call `rom_ai::run_governors(&mut world)` before every
  `World::step` (the application's simulation thread, `rom ai-match`, `rom duel` and
  `rom first-attack`); every `GOVERNOR_INTERVAL` ticks (40, two seconds) it asks each player's
  colonies, in id order, for at most one order each and submits them. Refused orders are tried
  again on a later round. It keeps no memory, so nothing of it is saved; what it reads is the
  world (the colony's buildings, its queue, pending orders, prices, stores, the switch).
- **Orders only, in the owner's name.** The colony is a builder that does not move: the governor
  orders it to `construct` a site (`queue` off, one at a time) or to `repair` an unfinished one
  nobody builds. The colony pays at submission like anyone; it builds at `build_pct` 200.
- **Which site next.** The kinds below their caps, furthest below as a share of the cap first
  (ties in the colony type's order): the first one the owner can build now (unlocked, paid for)
  and that finds room is placed. So farms, camps and labs come up in turn, and a kind that
  cannot be paid for does not hold up the others.
- **Where.** Every tile of the colony's economic radius, nearest first, snapped as the
  simulation snaps it; a spot must pass `World::check_placement`, be served by the colony itself
  (`city_covering`, so a nearer city's area is left to that city) and keep a free tile round the
  footprint. A site that draws from a node terrain (a woodcutter's camp, forest) goes to the spot
  with the most of it within its `node_radius`, weighed over up to 48 spots spread over the area;
  any other takes the nearest spot.
- **Rebuilds.** Counts are of the line in the colony's area (unfinished included), so a site
  destroyed is simply missing on the next round and placed again.
- **The switch and the panel.** `rom_ai::colony_status(world, colony)` gives each kind's count
  against its cap and what the governor waits for (`Waiting`: paused, the colony itself
  unfinished or struck down, building a site, a kind locked, the resources the most needed kind
  lacks, placing). The application shows it in the colony's card ("Farm 5/5 · Camp 3/5 · Lab
  4/5", "Governor on: building Camp" or "needs 200 Metal") and its Order tab has **Pause
  governor** / **Resume governor** (orders `pause_governor`, `resume_governor`).

**Brains.** A brain treats a colony type (an `et_colony` row) apart from cities: it wishes
colonies (score 520, not reserved, so only when it pays) up to its difficulty's share of its
towns, at a site of their own (`find_colony_site`: beyond its towns, with room in the colony's
area for the sites it keeps, else among the towns; task 219, "Computer players found automated
colonies"); colonies are not
among the brain's towns (`View::cities`), so its own farms and workers stay out of their areas;
builders without movement are never sent to build; and in every thought it resumes any of its
colonies whose governor is paused. Nothing names a definition: colonies are found by the
component, their sites by their rows.

### Measured (task 73)

`rom duel`, 100 seeds, 8 jobs, 108 000-tick limit, on the i7-6700HQ (other sessions' builds ran
alongside, so run times are rough). No duel reaches the abundance age, so colonies play no part;
what could change them is the survey ship's own line (the corvette no longer needs "Upgrade to
Corvettes") and the definition ids after it moving down by one.

| Duel | Wins | Draws | Draw seeds | Run time |
| --- | --- | --- | --- | --- |
| task 78 (0.0.72): moderate – easiest | 96 – 0 | 4 | 14, 29, 90, 91 | 7.3 min |
| task 73: moderate – easiest | 96 – 0 | 4 | 14, 29, 90, 91 (the causes traced in task 78) | 6.5 min; 4.8 min with the sites' prices |
| task 78 (0.0.72): moderate – moderate | 53 – 42 | 5 | | 14.0 min |
| task 73: moderate – moderate | 53 – 42 | 5 | 36, 41, 43, 55, 68 | 6.8 min; 6.0 min with the sites' prices |

Seeds 1–3 of the mirror run again alone gave the same hashes. The automated sites' prices (added
after the owner's review) changed neither table: no duel reaches the automation age. `rom fight-matrix`: 136 strengths,
`unanswered=0` (27 s).

## Bombardment and batteries (task 75)

**Using bombardment.** The strike fleet (the escort, three warships or more) goes for the orbit
of a planet in reach where enemy buildings are known. Over it a ship fires on the batteries seen
there first (a type with a weapon at the `orbit` layer that is not itself orbital), then the
cities (a territory row with `is_city`), then what is nearest; a ship that fired by itself at
something less important is turned to the better mark, and a ship that only holds its orbit
counts as free to fire. With the frigate's area volleys this levels the cities of other
planets, which the computer players cannot reach on the ground. **Escorting it:** the strike sets
off only with two more warships for every enemy battery known on that planet, and the escort
asks for that many (at most twelve), so a planet defended by batteries is held off until the
fleet can take them; the carrier still launches its craft over the target.

**Answering it.** A planet is bombarded for a player when it sees an enemy with a weapon that
strikes the ground from orbit (`orbit_only`) holding the orbit over it, or a blast of an
enemy's area weapon on its ground (`World::blasts()`), and has a city there. The construction
manager then wishes for two ground batteries (by the weapon's layer, not by name) per city on
such a planet, at score 780 and reserved: above soldiers and most buildings, below the age path.
The battery is placed like other buildings, around the player's cities in order.

Nothing names a definition: the rank comes from weapons and territory rows.

### Measured (task 75)

`rom fight-matrix` across the orbit (`crates/rom-cli/src/orbit_matrix.rs`; fights on a planet of
plain ground in a star system of its own, at equal cost as on the ground, 3 seeds, the ships
entering the orbit beyond both reaches and ordered at the nearest enemy they can aim at; the
volleys of one ship against a town as in `database.md`, "Orbital bombardment"):

| Age | Across the orbit | Outranges and beats | Answer | Research | Answer's fights (won, value left) |
| --- | --- | --- | --- | --- | --- |
| age.starfaring | corvette | city | ground_battery | - | 3/3 (999‰ left vs 0‰) |
| age.starfaring | orbital_bomber | city | ground_battery | - | 3/3 (966‰ left vs 0‰) |
| age.starfaring | laser_battery | orbital_fighter | marine | - | 3/3 (1000‰ left vs 0‰) |
| age.starfaring | ground_battery | corvette | marine | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | space_frigate | city | ground_battery | - | 3/3 (703‰ left vs 0‰) |
| age.expansion | orbital_bomber | city | ground_battery | - | 3/3 (966‰ left vs 0‰) |
| age.expansion | laser_battery | orbital_fighter | marine | - | 3/3 (1000‰ left vs 0‰) |
| age.expansion | ground_battery | space_frigate | marine | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | space_cruiser | city | ground_battery | - | 3/3 (373‰ left vs 0‰) |
| age.abundance | orbital_bomber | city | ground_battery | - | 3/3 (966‰ left vs 0‰) |
| age.abundance | laser_battery | orbital_fighter | shock_marine | - | 3/3 (1000‰ left vs 0‰) |
| age.abundance | ground_battery | space_cruiser | shock_marine | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | battleship | city | ground_battery | - | 3/3 (192‰ left vs 0‰) |
| age.galactic | orbital_bomber | city | ground_battery | - | 3/3 (966‰ left vs 0‰) |
| age.galactic | laser_battery | orbital_fighter | shock_marine | - | 3/3 (1000‰ left vs 0‰) |
| age.galactic | ground_battery | battleship | shock_marine | - | 3/3 (1000‰ left vs 0‰) |

Every ship that bombards beats the city of its age at equal cost and is answered by the ground
battery without research; the battery outranges and beats the ships of its age and is answered
by the age's infantry, which it cannot fire at (troops landed out of its reach). The test
`every_orbit_strength_has_an_answer` fails when one of these has no answer, and
`a_frigate_or_cruiser_levels_a_town_in_three_to_five_volleys` holds the owner's target.

`rom duel`, 100 seeds, 4 jobs, 108 000-tick limit (a test suite and the other duel ran alongside,
so run times are rough). No duel leaves its planet, so neither bombardment nor batteries play a
part; the duels are the same match for match as 0.0.75 (seeds 1–3 of the mirror run again alone
gave the same hashes). A first version gave the battery an armour class of its own and moved
the first duel to 94–0 with 6 draws: computer players weigh units against enemies not yet seen
by an average over every armour class, so the battery now wears an existing one (`hull`).

| Duel | Wins | Draws | Draw seeds | Run time |
| --- | --- | --- | --- | --- |
| 0.0.75: moderate – easiest | 96 – 0 | 4 | 14, 29, 90, 91 | |
| task 75: moderate – easiest | 96 – 0 | 4 | 14, 29, 90, 91 | 11.9 min |
| 0.0.75: moderate – moderate | 53 – 42 | 5 | 36, 41, 43, 55, 68 | |
| task 75: moderate – moderate | 53 – 42 | 5 | 36, 41, 43, 55, 68 | 19.5 min |

`rom fight-matrix`: 152 strengths (136 on the ground, the same rows as 0.0.75, and 16 across the
orbit), `unanswered=0` (46 s).

## At the market (task 107)

Once its wishes are served, a brain with a complete market and the research that enables trading
(`World::can_trade`) trades through the ordinary `buy` and `sell` orders, at the prices any player
sees (`World::market_quote`); nothing in it names a resource (`crates/rom-ai/src/market.rs`):

- **Selling surplus.** Each tradeable resource (id order) its plans did not lack this thought is
  sold, one lot, while more than `market.sell_above` (1500) would remain and a lot still pays at
  least `market.sell_min_pct` (70) of the base price.
- **Buying shortfalls.** Then the resources this thought's wishes lacked, largest shortfall first:
  one lot each while it costs at most `market.buy_max_pct` (140) of the base price and the
  currency left stays above `market.wealth_reserve` (300) plus what the wishes lacked of it.
- At most `market.lots_per_thought` (1) lots a thought and one per resource; the purse of the
  thought follows each trade. The weights are `ai_weight_key` rows, so a profile may override
  them.

### Measured (task 107)

`rom duel --seeds 1..100 --jobs 2` (conquest, flat two-player maps), before and after trading:

| Profiles | 0.0.100 | Task 107 |
| --- | --- | --- |
| `balanced:moderate,balanced:easiest` | 94–1, 5 draws, mean tick 56 192 | 97–0, 3 draws, mean tick 53 258 |
| `balanced:moderate,balanced:moderate` | 48–42, 10 draws, mean tick 70 179 | 48–47, 5 draws, mean tick 60 390 |

Selling surplus pays for research and units sooner: matches end earlier and fewer are drawn.
The playthrough does not trade, so its hashes stay; `rom fight-matrix` is unchanged
(`strengths=255 unanswered=0`).

## Drone operators (task 120)

The drone operator (information age, `docs/database.md` "Drone operators") outranges every foot
soldier and vehicle of its age through its cloud (8 tiles against 4 to 6) and beats them:
`rom fight-matrix --ages 7 --fight unit.drone_operator,<b>` (3 seeds, value left in ‰):

| Against | Operators | The other side |
| --- | --- | --- |
| assault infantry | 1000, 1000, 1000 | 0, 0, 0 |
| main battle tank | 868, 824, 824 | 0, 0, 0 |
| missile launcher (anti-air) | 1000, 1000, 1000 | 0, 0, 0 |
| rocket artillery | 0, 0, 0 | 723, 815, 861 |
| strategic bomber | 0, 0, 0 | 1000, 1000, 1000 |

Its answers are what reaches the operator itself: artillery from beyond its reach (rocket
artillery, 13 tiles) and aircraft, which its drones cannot strike (strategic bomber in its age,
drone bomber after). Anti-air thins the cloud (a missile launcher's hit brings down three
drones) but cannot touch the operator, and its own crew falls to one drone each, so it holds the
cloud off without winning. The matrix gains seven rows, one per age from the information age on
(`drone_operator | city | strategic_bomber` or `drone_bomber`): `strengths=270 unanswered=0`
(263 before).

Computer players choose it through the ordinary army choice. `rom-ai` weighs a cloud weapon at
the pace its operator issues drones (`et_drone_cloud.rebuild_ticks`, 120, when longer than the
weapon's 10-tick reload) in `production::value`, `dps_against` and `view::strength`: a burst of
sixteen drones is not a sustained rate. `rom duel --profiles balanced:moderate,balanced:easiest --seeds 1..20 --jobs 2`: 20–0, mean
tick 54 449, as before: no duel reaches the information age.

## The drone grid (task 128)

Task 128 put the drones in a 4 × 4 grid (`docs/database.md`, "The drone grid"): one drone per
enemy, a drone sent every 5 ticks instead of 10 (four a second, one or two in the air at once,
a 16-drone grid spent in four seconds), every drone a target of its own that one anti-air hit
brings down (a missile launcher's hit brought down three of task 120's drones), the operator a
target for everything that hits the ground. One drone still kills assault infantry and ten the
main battle tank (counted in `rom-sim`'s `drone_cloud` tests). `rom fight-matrix --ages 7
--fight unit.drone_operator,<b>` (3 seeds, value left in ‰):

| Against | Operators | The other side |
| --- | --- | --- |
| assault infantry | 1000, 1000, 957 | 0, 0, 0 |
| main battle tank | 912, 912, 912 | 0, 0, 0 |
| missile launcher (anti-air) | 1000, 1000, 1000 | 0, 0, 0 |
| rocket artillery | 0, 0, 0 | 677, 769, 815 |
| strategic bomber | 0, 0, 0 | 1000, 1000, 1000 |
| gunship helicopter | 0, 0, 0 | 1000, 1000, 1000 |

The answers are unchanged: artillery from beyond the operator's reach and aircraft, which its
drones cannot strike. The counter rule holds with no re-tuning beyond the strike pace:
`rom fight-matrix` `strengths=270 unanswered=0`, the same seven `drone_operator` rows.
`rom duel --profiles balanced:moderate,balanced:easiest --seeds 1..20 --jobs 2`: 20–0, mean tick
54 449, as before: no duel reaches the information age.

## Capitals revealed by research (task 130)

Nothing in `rom-ai` changed. The research manager offers the new technologies (Orbital Survey,
Deep Space Survey, Long-range Imaging, Total Network) as side research by their worth, like
every technology without modifiers; the construction manager builds the spaceport from the
information age and the Deep Space Tracking Station as other buildings that research something;
the Orbital Survey waits for a satellite, which the space manager trains from the starfaring age
(its wishes start there). Space probes are not trained. The army already doubles the value of
an enemy capital it knows by sight or by the survey (`World::capital` on a remembered city);
`World::known_capitals` is there for a brain that wants a capital known only by research as a
goal (its planet or system to head for), which is left for later: it would send armies and
fleets across systems toward a city nobody has seen.

## Militia (task 141)

Task 141 changed nothing in `rom-ai`; task 152 (below) calls up militia as sketched here. It could, with
the orders a person has (`call_up`, `stand_down`), but doing it well is more than a few lines:

- *When*: the alarm (`attacked`) already says a city is hurt or intruders outnumber the army at
  home; the call-up would take the workers inside that city's borders, after the difficulty's
  reaction time.
- *Who leads them*: a militia is a fighter by its data (armed, neither builds nor gathers), so
  `production::is_military` and `army::fighters` already count it and the army manager would
  take it into its armies and march it away; it must instead be held at the city it defends,
  where it can stand down (a stand-down is refused outside the borders).
- *Afterwards*: once the alarm is over every militia inside the borders stands down; the
  economy manager must not train workers to replace the called-up ones meanwhile (they are
  not workers while they are militia), or it overshoots when they come back.

Until then the computer player owns no militia, so its armies, economy and the duel are as
before; the rules change only shifts later definition ids. A person's militia it meets are
soldiers to it: it sees their weapons and strength like any unit's.
Measured with the militia in the rules: `rom fight-matrix` `strengths=270 unanswered=0` (the
militia has no production row, so it is not in the rosters); `rom duel --profiles
balanced:moderate,balanced:easiest --seeds 1..20 --jobs 2`: 20–0, mean tick 53 613, as before.

## Rebuilding, energy and militia (task 152)

Three gaps found while merging tasks 140, 141 and 146 (`rebuild.rs`, `economy.rs`, `militia.rs`).

**Rebuilding what was lost.** Every thought the brain compares its finished buildings with those
of the thought before (memory: `standing`, by entity id, type and place). One missing now was
destroyed or taken (one it pulled down itself, `unbox`, is forgotten first); its line (the first
type of its upgrade line) is remembered with how many the line held before the loss and where the
lost one stood (`lost`). Cities and automated colonies are left to their own wishes. While the
line holds fewer than that (unfinished ones count; at most what its per-city or per-player limit
allows):

- the line is wished for, after every other manager has wished, at the construction manager's
  score for one more of it (`construction::score`), or 300 when that manager would want no more;
  a producer whose products are wished for now (the product itself, or for a building that
  trains military units another military unit of the same element, for one that trains
  spacecraft another spacecraft) ranks as the best of those wishes. A line the construction
  manager wishes for already keeps that one wish, raised the same way; gather sites are left to
  the economy, which places them by the slots and income it lacks.
- Any building of the line, whoever wishes for it, goes first where a lost one stood, when that
  ground is still free (`sites::at_spot`: no known building in the way, room in the city's
  per-city limit, the simulation's placement preview), else to the nearest legal place as
  always. The spots are kept for the line as loosely as the next site of a resource
  (`Hold::Next`): other buildings take them only when nothing else fits.

The spaceport of the task 140 test is rebuilt by the space manager's and the construction
manager's existing wishes; what was missing was the place. In `the_warship_class_follows_the_enemy_ships_seen` the
loosening of task 140 is reverted: it counts finished warships again, and that holds (it held on
main at the start of this task too: the bombardment no longer wrecks the spaceport before the
first cruiser in that scenario).

**Energy.** A base resource that no unit gathers but that sites needing no workers earn
(`et_gather_site` with `slots_max` 0 and a `self_income`: the nuclear reactor from the Automation
age, the fusion plant it becomes in the Fusion age) now counts in the economy, with no workers
given to it. Once every manager has wished, the economy wants income of it proportional to what
the plans spend of it: the price in it of this thought's wishes plus what earlier wishes lacked
(the smoothed demand), brought in over 10 income periods (`SPEND_PERIODS`, five game minutes); the
sites wanted are the working ones plus enough for the shortfall at the type's own income, and at
least one per city, as far as the type's limit allows (one per city for the reactor). While the
plans spend more than comes in the site is wished for at 880 and saved for (as the first site of
a resource); otherwise, while a city lacks one, at 600 (with the technologies, below the gather
sites that feed the workers). The upgrade to the fusion plant is the simulation's; the line counts
as one. Before this, the price of the first reactor was kept back from every purchase from the
Automation age on (`Plan::with_first_sites`) and never spent.

**Militia.** A city is *raided* while armed enemy units seen lately stand in its town (its
economic radius and four tiles beyond, where its workers and sites are) or it lost hit points
since the last thought (`raids`: when it began, when the last sign was). Not its whole border: a
city's border reaches 40 tiles, and a first version that called up against intruders anywhere
inside it sent workers after raiders far from their town and lost them (duel seed 9: workers
fell from 38 to 24, and the match was drawn). After the difficulty's `reaction_ticks` from the first sign,
while intruders are there, workers that can be called up (`World::militia_change`) inside the
city's economic radius are called up, nearest to the intruders first, until the defence of the
town (the fighters in it, its militia, and its armed buildings, the city's own guns included,
that have an intruder within their reach) is 150 % of the intruders' strength (`CALL_UP_PCT`),
but never more than half of the workers inside that radius (`MAX_SHARE_PCT`, militia already out
included): the rest keep the economy going. Each militia is the city's (`militia`, by entity id): never enlisted in an
army (`army::fighters` and the army's population leave militia out), it attack-moves to the
intruder nearest the city while the raid lasts, and walks back to the city when it strayed. When
no sign of an attack has been seen for 600 ticks (`STAND_DOWN_TICKS`, half a game minute) it
stands down where it is inside the own territory (one outside walks home first), and the economy
sends the worker back to work. Workers called up count as workers for the economy (`eco.militia`
in the worker total and in the hands of the worker types that can be called up), so none is
trained to replace them. The sim's under-attack alerts (task 118) are not read: they are neither
saved nor hashed, so a brain restored from a save would not see them.

Memory layout version 5 adds the buildings standing and lost, the militia and the raids; versions
1 to 4 still read.

### Measured (task 152)

`rom duel --seeds 1..20 --jobs 2` (conquest, flat two-player maps, 108 000-tick limit):

| Profiles | Main before (0.0.132) | Task 152 | Task 152 without militia (trial) |
| --- | --- | --- | --- |
| `balanced:moderate,balanced:easiest` | 20–0, mean tick 52 405 | 20–0, mean tick 57 678 | 19–0, 1 draw (seed 14), mean tick 51 818 |
| `balanced:moderate,balanced:moderate` | | 11–9, no draws, mean tick 61 709 | |

No duel reaches the Automation age, so energy plays no part in them; what moves them is the
militia and, less, the rebuilding. The losing side now calls up its workers when a wave reaches
its town: against the trial without militia, conquests in seeds 2, 6, 10, 16 and 17 come 7 to
14 game minutes later, in seeds 5, 8 and 11 earlier. Seed 14, the slowest, is won at tick
103 472, close to the limit; without militia it is drawn. A first version that called up against
intruders anywhere inside the 40-tile border drew seeds 9 and 14 (18–0): in seed 9 the moderate
player had 10 workers under arms against raiders far from its towns, and its workers fell from
38 to 24 while its age stalled.

`rom fight-matrix`: `strengths=270 unanswered=0`, as before (it fights without brains).
`rom playthrough --seed 1` (the simulation's own bot, no brain): `hash=572e8c1fd9800f8c` and
ascension `ascended_tick=59544 hash=f787a8ee44aec6a6` on the main this task started from, unchanged.

## Armies and fleets in formation, and a firmer win (task 153)

**Formations by their rows** (`formations.rs`). Where the difficulty `uses_formations`, an order
that moves a group names a formation chosen from the `formation` rows by shape and numbers, never
by key, and every member is sent to one point: the simulation lays the group out (task 143),
ranks facing from the group's centre to the point, ranged and support members behind when the
row's `ranged_behind` says so, the group kept to its slowest member. Only rows that lay out
straight ranks are chosen (line, double line, the blocks); rows that put ranged members behind
and keep to the slowest are preferred when there are any.

- **Attack** (the main army's advance and assault, ships contesting a body or striking an
  orbit): the row with the most members in its front rank whose front is no wider than the
  frontage and no deeper than wide; a group that mixes close fighters with ranged or support
  members needs two ranks at least. Ties go to the spacing nearest the members' own that is not
  tighter (`spacing_pct` 100 or more, the smallest), then the id. With the seeded rows a wave of
  up to 13 walking soldiers forms one line, up to 26 a double line, more a square block; a
  mixed wave a double line or a block.
- **Frontage**: 12 tiles (twice `SLACK`, so every place stands within reach of the goal and a
  member waiting at its place is not sent on), narrowed to the open ground at the goal: from the
  goal across the way in from the members' centre, tile by tile to either side until ground the
  most common member type cannot stand on (terrain only; buildings are the simulation's lattice
  fallback). When nothing wider than deep fits, the narrowest row: a column through a gap.
  Nothing else measures a narrow way: the path search does not report its width.
- **Hold** (the main army holding a captured enemy capital, warships holding an own claimed
  body): the row as wide as deep for the group, the square.
- **Fleets**: warships on `orbit` and `travel` take the same choice with no frontage limit: line
  abreast to strike or contest, the square to hold. Claiming ships and transports go alone.
- **Not in formation**: the answer to intruders (a formation walks at its slowest member's
  pace, and an answer that comes late loses the workers it is for: a version that answered in
  formation drew duel seed 9), scouts, raiders, supply wagons, militia, the navy at sea.

A wave sent off over several thoughts (the order budget) is laid out batch by batch about the
same point; a member that arrives alone goes to the point itself.

**Duel seed 14** (moderate won at tick 103 472 on main), traced with `rom duel --trace` and
temporary prints of the order budget:

- **The order budget was spent on orders that failed.** From tick 21 000 the moderate player had
  three orders a thought and used them all: two to five a thought were `trade` orders to a city
  no trader could reach and `guard` orders to a capital its home guard could not reach (both
  `no_path`, given again every thought because nothing remembered the failure), the rest market
  sales. The navy, ordered last, got none for 43 000 ticks: sixteen warships waited at the
  harbour beside a shore target. Now a city traders find no way to is not a route's end for a
  minute (`heed_failures`, `memory.unreachable`, `economy::route_for`), and a capital (or city)
  its guard found no way to is not guarded for two minutes: the guard waits at the rally point.
- **The main army waited for a full wave against nobody.** With the warships holding a third of
  the army's population, the land army stayed at 14 of the 16 a wave waits for from tick 86 000,
  while the easiest player had no soldier left. Fixed by the two causes below rather than by a
  smaller wave (that would also change the easiest level).

Seed 14 alone, with only the budget fixed: won at tick 62 320. Two more weaknesses showed in
the seeds that grew slower while formations went in (seed 9 at 100 443, then drawn):

- **A gathering army drawn into an enemy town.** The easiest player's temple stood seventeen
  tiles from the moderate player's rally point; the gathered main army went after it by itself
  (automatic attacks), piecemeal, and died there before it ever set off. Members of an army that
  gathers (or retreats) and went after something by themselves farther than twelve tiles from
  the rally point are now called back (`army::regroup`, `CHASE_SLACK`).
- **A navy that could not fight.** A shore target warranted a navy even when no warship the
  player could train outranged its defences at the ground (triremes cannot shell the coast at
  all), so a fifth of the military target (9 to 14 ships in seed 9) waited at the harbour all
  match. A shore target now calls for a navy only when a trainable warship outranges the
  defences there (`navy::shore_defence`); enemy warships seen call for one as before.

### Measured (task 153)

`rom duel --seeds 1..20 --jobs 2` (conquest, flat two-player maps, 108 000-tick limit):

| Profiles | Main before (0.0.134) | Budget fix only (trial) | Task 153 |
| --- | --- | --- | --- |
| `balanced:moderate,balanced:easiest` | 20–0, mean tick 57 678, slowest 103 472 (seed 14) | 20–0, mean tick 55 410, slowest 75 589 (seed 15) | 20–0, mean tick 47 463, slowest 62 598 (seed 13); seed 14 at 47 189 |
| `balanced:moderate,balanced:moderate` | 11–9, no draws | | 9–10, one draw (seed 4), mean tick 54 795 |

Seed 4 of the mirror is not a stall: both players fought a war of attrition from tick 42 000
(each fell to 30 to 60 population, its army to a few soldiers while its navy kept its ships),
the first rebuilt and at the limit was taking the other's last city (population 135 against 13).
The easiest level's own changes are the budget fix (it wasted orders the same way) and the
recall; it does not use formations or keep a navy. Against it the moderate player now wins eight
and a half game minutes sooner on average. `rom first-attack --seeds 1..8` gives the easiest level
the same numbers as main (first wave 48:01 / 52:20 with 5 units, first building hit 48:30 / 51:46,
two seeds without an attack in an hour); moderate's first wave comes at 18:33 / 23:16 (was 21:59 /
24:24), its first hit at 22:52 / 26:15 (was 17:28 / 26:00).

`rom fight-matrix`: `strengths=270 unanswered=0` (it fights without brains). `rom playthrough
--seed 1` (the simulation's own bot): `hash=d20c41789bf78ef0`, ascension `ascended_tick=59544
hash=388f8f410f80705f`, as on main.

## Slow economies and the automated ages (task 166)

At a slow gathering rate (task 159) two computer players drew, and the moderate one seemed
never to attack. Paces below are written gathering rate / research speed (10 % / 25 % is a
research time of 400 %). The computer player now reads the pace from the match setup, which
every player sees (`World::pace`), as one number: `View::slowness`, how many times longer an income
takes to pay a price than at the default, in percent (`10 000 / gather_rate`: 100 at 100 %,
400 at 25 %, 1000 at 10 %). Every rule below is exactly the old one at 100 %, so default
matches are unchanged.

**What a trace showed** (duel seed 2 at 10 % / 25 %, `rom duel --trace` and temporary prints
of the wishes and the attack decision). Income was about 12 a period (food 5, timber 7 against its
commerce cap), and two things took all of it:

- **Scouts.** After the grace period a scout goes out aggressive and dies at the enemy town.
  A new one was trained, or the next fresh soldier enlisted as the scout, at once: one every
  3600 ticks, 60 resources each, the player's whole food income. The army never grew past
  two. Now a lost scout is replaced only after `SCOUT_WAIT_TICKS` (3600) for every 100 % of
  slowness beyond the default (`army::scout_due`; 9 × 3600 ticks at 10 %, 3 × 3600 at 25 %,
  none at 100 %); the first scout never waits. The tick of the loss is the scout army's
  `since`, so the saved memory keeps its layout.
- **The way to the next age.** Its wish is saved for (`reserve`) and gains 20 points a minute
  after four minutes in an age, so after twenty minutes it outranked the army and held every
  food unit for an age the economy needed an hour to pay. Now the four minutes and the
  minute both stretch with the slowness (`research::wishes`, `View::paced`).

With those two, the army grows and attacks. Scaling the attack threshold as well was tried
and left out (the wave the main army waits for, half its share of the population target,
shrunk by the slowness, and the army that goes looking for an unknown enemy at one wave
instead of two): at 25 % / 25 % every seed was decided, but the moderate player lost five of
twenty, its smaller waves broken at palisades. The wave and the attack ratio are as before.

**Resource bodies** are valued by `BodyYield::hundredths_per_period` (`fleet.rs`), so at 2 %
a body still counts when it pays less than a unit a period.

**Workers with no work left** (the automated ages: every gather site runs without workers).
In the single-player calibration all 186 workers stood idle from age 12 and held 186 of the
400 population, because a worker left only when the population was full *and* the workers
exceeded the profile's worker share. Now an idle worker whose resources have no standing site
with slots, and every site type of them its nation has that is not superseded needs no workers
(`economy::workless`), leaves the match, four a thought at most, keeping one worker per city
and two more to build (`KEPT_BUILDERS`). Before the automated ages there is always a site type
with slots (the farm, or a university not yet built), so nothing changes there: a first version
that looked only at the site type buildable now also let workers go whose site could not be
built yet, and moved default duel seed 1 by 27 ticks. Training already stops in the automated
ages: the worker wish asks for free slots.

**The duel's tick limit.** `rom duel` stops at 108 000 ticks (90 game minutes). At 10 %
gathering those 90 minutes hold the income of 9 minutes at the default, where no match is
decided before about 37 minutes; at 25 % / 25 % both players were still in their first or second
age. So the slow duels below run to the same income as the default limit: 108 000 × 100 /
gathering rate ticks (432 000 at 25 %, 1 080 000 at 10 %).

### Measured (task 166)

`rom duel --profiles balanced:moderate,balanced:easiest --seeds 1..20 --jobs 2` (conquest, flat
two-player maps), wins moderate–easiest–draws and the mean tick of the decided matches:

| Pace (gathering / research speed), tick limit | Main before (0.151.0) | Task 166 |
| --- | --- | --- |
| 100 % / 100 %, 108 000 | 20–0–0, mean 46 979 | 20–0–0, mean 46 979: all twenty hashes as on main |
| 25 % / 25 %, 108 000 | 0–0–20 | 0–0–20 |
| 10 % / 25 %, 108 000 | 0–0–20 | 0–0–20 |
| 25 % / 25 %, 432 000 | 16–1–3, mean 247 568 | 18–2–0, mean 212 826 |
| 10 % / 25 %, 1 080 000 | 6–0–14, mean 747 955 | 19–0–1, mean 478 332 |

The draws left: seed 5 at 10 % / 25 % (the easiest player reached age 9 against age 2 and could
not finish its enemy). The easiest player's two wins at 25 % / 25 % (seeds 5 and 10) are the same
kind of match won by the other side. With the attack threshold scaled too (tried, left out) the
25 % / 25 % table was 15–5–0.

`rom fight-matrix`: `strengths=305 unanswered=0`. `rom playthrough --seed 1` (the simulation's
own bot): `hash=7855de049a43d4ef`, ascension `ascended_tick=64576 hash=21ece904af9a6efd`, as
on main. The single-player calibration
(`docs/database.md`, economy pace) reaches the last age at the same ticks as on main at
100 % / 100 %; its workers fall from 188 to 17 (15 cities and two builders) once every site of
the last ages runs by itself, and the military fills the room (84 at age 11, 265 by tick
156 000 at 100 % / 1000 %).

## Simulation gaps found in part 2, and what task 65 did with them

- **Closed: `explore`, `patrol`, `guard`.** `explore` walks to the nearest tile
  its player has never explored that its movement class can reach over the
  terrain, picks the next once that one is seen, and is done when none is left
  within 96 tiles (a map whose terrain is revealed at setup has none: the
  scouts' own staleness walk stays for that). `patrol` walks between where it
  began and its point and back, fighting like `attack_move`. `guard` stays
  beside an own or allied entity (at the footprint edge of a building) and
  fights off enemies it can see within 8 tiles of it; the enemy is kept in
  `order.engaged`. The home guard of a brain guards the capital in its gather
  phase, so a slow mind's guard fights without orders.
- **Closed: stance as an order.** `stance` (subject = a combat stance) applies
  when it leaves `pending` and keeps the queue. Raiders take `raid`, the home
  guard `defensive`.
- **Closed: failure report.** `World::order_failures(player)` lists the latest
  64 accepted orders that failed while running (tick, order, executor, kind,
  subject, targets, reason); saved, not hashed. A brain reads what failed since
  its last thought: a gather site that had no slot or no path is not offered
  for a minute, a building whose site could not be reached is not wished for,
  an attack target with no path is left alone for two minutes.
- **Closed: cancel an own unfinished building.** `raze` on an own building: an
  unfinished one goes and `economy.cancel_refund_pct` of its base price, for the
  work not yet done, comes back; a finished one that cannot be captured is
  pulled down; a finished city is refused.
- **Closed: reachability.** `World::reachable(type, from, to)` answers over the
  terrain alone (buildings come and go) from per-class landmass labels made when
  first asked for (derived from the map, not state). The army's target choice
  skips targets its units could never walk to.
- **Closed: formation movement at the slowest speed.** `move`, `attack_move`
  and `patrol` may name a formation as subject; the orders one player gives in
  one tick with one formation walk at the slowest member's speed
  (`order.pace`) when the formation `keeps_slowest`. Since task 153 a brain that
  `uses_formations` sends the whole advance to one point and lets the
  simulation lay it out (task 143); before, it gave each member its own point
  of a line it worked out itself.
- **Closed: start fairness in map generation** (see "Fair starts" below).
- **Left out: garrisoning to heal** (optional in the card): `enter` still boards
  carriers only.
- **Left out: planets generated by the simulation** (optional): hosts still
  expand a planet when a ship is first ordered into its orbit.

Two more simulation changes came out of the duels:

- A walker pushed onto ground its class cannot enter (a citizen standing on a
  coast tile) counted as standing on that ground's layer, so no land weapon
  could hit it, and it kept a struck-down city contested for the rest of the
  match. It now counts as on the ground layer. `World::can_target(attacker,
  target)` tells whether any weapon of an attacker can aim at a target, and the
  brain's focus fire only picks targets its units can hit.
- Idle workers no longer go to work by themselves in gather sites of a city the
  enemy has struck down (hit points 0); the brain also calls its workers out of
  such sites (`release`). Workers there kept the city contested.

## Fair starts (task 65)

`rom_mapgen::generate_fair` (flat maps; `rom ai-match` and `rom duel` use it) and
`generate_sphere` place the starts of players who share a planet so that each
holds an even share of the land: of 48 sets of starts (the farthest-point
construction on even attempts, a random candidate at least three quarters as
far on odd ones), the set with every start on one landmass, the most even
shares of it (tiles nearer to one start than to the others; shares within 95 %
of each other count as even) and then the widest spread is taken. On a sphere
the same is weighed with the land tiles nearest each start. A per-player
feature (forest, mountain clumps) is rolled once for the first player and every
other start gets the same clumps of the same sizes in the same distance band.
One player per planet draws exactly as before, so universes whose home
planets each hold one race keep their hashes. Plain `generate` keeps the old
flat maps: the application's default map and the screenshot scripts written for
it (task 30, task 32) depend on them, and `rom-app` was outside this task;
switching the application to `generate_fair` means re-authoring those scripts.
`GeneratedMap::start_land_shares` measures the shares (test
`fair_maps_give_two_players_even_land_and_the_same_clumps`: of 30 two-player
seeds at least 27 fair maps hold shares within 85 % of each other, more than
plain `generate`). `rom duel` still checks each map and
redraws an unfair one, which now happens rarely (`maps=` in the output).

## Duels

```sh
rom duel --db target/rules.db --profiles balanced:moderate,balanced:easiest --seeds 1..100 \
    [--ticks-limit 108000] [--victories conquest[,territory]] [--universe] [--side 160] \
    [--jobs 4] [--trace 12000]
```

Two computer players of one race (races meet only in space) and the same
faction, picked by the seed, start on one fair generated map (`generate_fair`) with the victory rules
on (capital elimination, named as capital hold since task 221 made conquest the setup's
default; conquest victory by default). On odd seeds the second
profile takes the first start. A drawn map whose starts are unfair — one holds
less than three quarters of the other's land, or a capital has no room for a
gather site on a node terrain its start sites draw from — is replaced by
another map of the same seed (`maps=` in the output, at most sixteen). Each
match runs until a team wins or the tick limit; output is one line per seed
(players, winner, rule, tick, the age each side ended in, hash, and each side's gather sites
at the end) and the win-rate table; matches run on `--jobs` threads (default: up to four), each
deterministic on its own. The sites read `F5:5/4 T2:14/12 M1:7/7 K1:7/7`: per resource
(abbreviation) the finished gather sites, their slots and the workers in them; `--trace`
prints the same for each player at every trace line.

Territory is off by default: on the two-player map the first city of a
central start already holds half the land, so the territory timer decides
the match before an army can.

## First attack on a person (task 67)

```sh
rom first-attack --db target/rules.db --seeds 1..8 [--difficulties easiest,easy,...] \
    [--profile balanced] [--ticks 72000] [--defenders 8] [--jobs 8]
```

Player one stands in for a person: no brain, its starting city and builders and a fixed
defence (`--defenders` soldiers of the cheapest first-age fighter of its faction, in a
ring beside the city, placed before the first tick). Player two is a computer of the
difficulty under test on the duel's fair map. Each run stops when a building of the
stand-in first loses hit points, or at the tick limit; the table gives, per difficulty,
when the main army or the raiders first set off for one of the stand-in's buildings and
with how many units, when a building was first hit and how many of the computer's
fighters stood near the stand-in's capital then.

## Tests

- `crates/rom-ai/tests/managers.rs` — each manager on a small hand-built world.
- `crates/rom-ai/tests/determinism.rs` — the same match twice; a brain
  restored in mid-match, and one restored in mid-war, issues the same orders.
- `crates/rom-ai/tests/military.rs` — taking a known city, waiting for the
  attack ratio, retreating only where the difficulty allows, the home guard,
  scouting, formations.
- `crates/rom-ai/tests/space.rs` — claiming resource bodies and founding a
  colony with a transport in a small universe, craft climbing to orbit and
  boarding a carrier, the space-age brain twice; a bombarded player builds
  ground batteries, a strike fleet fires on the batteries first (task 75).
- `crates/rom-cli/src/duel_cmd.rs` — a short duel twice with equal hashes.
- `crates/rom-ai/tests/governor.rs` — a governor keeps fifteen sites in its colony's area and
  rebuilds them, twice alike; paused it waits, without means it names the price; a brain in the
  abundance age founds a colony and turns a paused governor back on (task 73); a brain in the
  colony's age researches it and founds one (task 214), also from a town built over to 35 tiles
  round its centre (task 219).
- `crates/rom-ai/tests/navy.rs` — on a strait both sides train warships and keep them out of
  the armies on land; against enemy line ships the class chosen sinks them at equal cost; the
  same sea match twice gives equal hashes; `sea_duel_report` (ignored) plays the 10-seed sea
  duel of task 97.
- Task 152: `space.rs` `a_lost_spaceport_is_rebuilt` (a destroyed spaceport goes up again where it
  stood, twice alike); `managers.rs` `an_automation_age_start_builds_energy_sites` (a reactor and
  energy income, twice alike); `military.rs` `a_raided_city_calls_up_militia_and_stands_them_down`
  (at most half the workers, never in an army, all stood down once quiet, twice alike).
- Task 153: `military.rs` `an_advance_marches_in_formation_with_the_ranged_behind` (one point,
  a formation with `ranged_behind`, the ranged members' places behind the close fighters', twice
  alike) and `a_walled_in_capital_does_not_eat_the_order_budget`; `space.rs`
  `a_fleet_travels_in_formation` (line abreast, a place of its own for every ship, twice alike);
  `formations.rs` unit tests of the choice.
- `crates/rom-ai/tests/explore.rs` (task 173) — a scout looks over both other planets of its
  system, the nearer first, before the planet of the next system; an enemy city it sees is
  remembered across a save (the restored brain gives the same orders); an invasion sets off
  against an undefended world and not against one it cannot beat; each twice alike.
- `crates/rom-ai/tests/ages.rs` — the second age in the ordinary run; every
  profile to the third age on seeds 1–5 with
  `cargo test --release -p rom-ai --test ages -- --ignored`.

## Fortifications and minefields (task 147)

Part 147a added walls, gates and minefields to the rules and the simulation only
(`docs/database.md`, "Fortifications and minefields"). The computer player has no code for them
yet: its construction manager scores the first building of a line it has none of at 220 when
nothing better waits, so it may lay one wall segment, one gate and one mine in a match (each kind
is one upgrade line, so never more while they stand). No data column keeps a constructible
building out of its catalogue without keeping it from people too; part 147b teaches it to lay
lines (never walling itself in) and minefields, and to break or go round an enemy's.

Measured (20 seeds, balanced:moderate against balanced:easiest): 18–0 with 2 draws (seeds 5 and
14), mean tick 52052. The same rules without the construct rows of the seven new types give 20–0,
mean tick 52405, as before the task: the draws come from the players' one palisade and gate (their
first wave in seed 5 is lost after the match has drifted), not from the simulation.

**Part 147b** (`crates/rom-ai/src/fortify.rs`). The construction manager still leaves walls,
gates and mines out of its catalogue (they are no single building); a manager of their own lays
them as lines, by data (`et_fortification`, `et_minefield`) and as keenly as the profile's
`mil.defense_share_pct` says (none at 0):

- **A line where the enemy came.** A complete town with no line or line site near it, inside
  whose borders the player remembers an enemy soldier (`EnemySighting` of a military unit, the
  nearest), gets one: nine tiles straight across the way from the town to that soldier, 3, 5, 2
  or 7 tiles beyond its economic radius (the first that fits inside its borders), the gate at its
  middle (`World::line_sites`, each site with its facing). Every site must pass the placement
  check and keep 2.5 tiles from the player's own buildings (other than fortifications), every
  resource and every gather site, so a line never shuts a way the player uses; it is open at both
  ends, so it never walls the player in (and the boxed-in rule of task 152 stays). Score 150 +
  defence share, below every building the construction manager wants; never saved for. The
  whole line is paid at once and ordered at once (one `construct` a site, queued), the two
  nearest builders taking a stretch each; other builders join as for any site. No line where no
  fitting place is found (the segment type waits `RETRY_TICKS`).
- **Mines before the gate.** A town with its line and no mines, once a minefield type can be
  built, lays a rectangle of at most 15 mines 2.5 to 3.5 tiles beyond its gate (score 140 +
  defence share), under the same clearances.
- **Enemy walls** are ordinary buildings to the army: a column whose way is shut walks to the
  nearest reachable point and takes the wall as a target in reach (a rom-sim test rings a town and
  sees siege breach it). Mine Detectors is researched as any side technology, by its worth.
- Lines are not rebuilt by the rebuild manager (task 152): the construction catalogue it uses
  leaves them out.

Measured (20 seeds, balanced:moderate against balanced:easiest): 20–0, mean tick 46979 (main
before 147b: 20–0, 47463).

**Shield emitters (task 156)** need no code: `kinds` takes the newest segment type the builders
may lay, which from the Spacefaring age is the shield emitter, and `World::line_sites` thins its
nine tiles to four emitters and the shield gate. Their energy upkeep (2 an emitter, 6 the gate,
every 600 ticks) is paid from the store like any price; without energy the field drops and the
line is open between its emitters, so a player short of energy is never walled in by it either.
A rom-ai test (`tests/fortify.rs`) sees the line laid and its field standing. A first version that laid a line as soon as an enemy building was
known lost seed 19 (19–1, mean 54099): lines are now a response to enemies come near.
Tests: `crates/rom-ai/tests/fortify.rs` (a line with its gate across the way in, turned along
it, twice alike; mines before the gate).

## The sea lift (task 167)

The owner (2026-11-25): computer players use the dock's sea transports "to reach land they
cannot walk to: an island, or another continent on the same planet", at least when the enemy's
city is not reachable on foot. `rom-ai/src/sealift.rs`; a sea transport is told apart by its rows
(`World::is_sea_carrier_type`: a container that moves and does not fly through space), who rides
it by its container's tag (`World::may_ride`).

- **When.** Each thought `Lift::new` looks at the enemy buildings remembered on the home planet.
  If the main army (most of its kinds, from where they stand) can walk to any of them, the
  military manager has work and the sea lift does nothing. Otherwise the target is the enemy
  city (else building) nearest the harbour that has a **beach**: land within 30 tiles of it from
  which the army's most common kind can walk to it, next to water a transport can sail to from
  the harbour (`World::reachable` for both). The beach found is kept with the target.
- **Search.** When no enemy building is known on the home planet that the army can walk or sail to,
  and every cell of the home land the army can walk to has been seen, a transport looks for the
  enemy. Since task 173 it searches the coasts (see "Other worlds" below); before, it sailed in
  turn to the water nearest sixteen fixed points around the capital.
- **Wishes.** A dock first (640) while there is none; then the transport with the most room
  (610), as many as the main army needs (its units over the room of one, at least one, at most
  three); one for a search.
- **Waves.** A transport waits at the harbour (water next to the dock). Once the main army at
  home is gathered (`Phase::Gather`) and has at least six units (or enough to fill the ship), its
  units walk aboard (`enter`) up to the room; they leave the main army for the sea lift's own
  army (`Role::Ferry`, one more role code in the same saved layout), so the military manager
  never calls them back. The transport sails when it is full, or after 1 800 ticks with whoever
  is aboard, with an `unload` order at the beach; the simulation sails it to the water nearest
  the beach, sets the troops ashore and walks them there. Then it comes home for the next wave.
  A stage that takes over 9 600 ticks is given up (the ship comes home and sets anyone still
  aboard ashore there). Its errand is a `Voyage` with the new job code `Job::Ferry` (stage 0
  loading, 1 sailing, 2 home), its `body` the target's entity id. No wave sets off in the grace
  period.
- **Ashore.** Units of the sea lift standing where they cannot walk home attack-move to the
  nearest enemy building they can walk to there, else to the target. Units of the sea lift back
  on the home land with nothing to do (a boarding that failed, a voyage given up) rejoin the
  main army.
- Nothing else changes: the navy (task 97) still keeps its warships, which escort nothing; a
  transport is unarmed, so the naval and production managers never take it for a warship
  (`is_military` needs a weapon).

### Measured (task 167)

`rom ai-match` prints, per pair of players, whether they share a planet and can walk to each
other (`landmass … walkable=`), and per player a `sea` line: the most sea transports it had,
the most units aboard them and the most of its riding units standing where they could not walk
to its first city, sampled every 20 ticks, and the first tick one stood there. There is no island
map style; on the Planet style (`map.one_world`, every player on one planet) seeds 2 and 8 of the
first sixteen put two players on separate landmasses.

`rom ai-match --universe --style map.one_world --players balanced:moderate,balanced:moderate
--ticks 72000` (an hour):

| Seed | Landmasses | Player | Transports | Most aboard | Most carried over | First carried over |
| --- | --- | --- | --- | --- | --- | --- |
| 2 | separate | 1 | 2 | 20 | 10 | tick 48 881 |
| 2 | separate | 2 | 1 | 0 | 0 | — |
| 8 | separate | 1 | 1 | 0 | 0 | — |
| 8 | separate | 2 | 0 | 0 | 0 | — |

Seed 2 runs twice to the same hash (`d4588bbe95098995`). There player one reaches the Medieval
age at tick 33 497, trains a cog, finds player two's coast with it and carries waves of up to
ten over in two transports; player two's war galleys sink some of them with all aboard (the
event line's "Lost with all aboard"; seen in a traced run while this was built), and the waves
that land attack the buildings in reach. Player two's searching transport never found player
one, nor did either player on seed 8 within the hour: the eight search points are a coarse net
on a planet of 192-tile faces, and a long voyage whose path search gives up moves on to the next
point.

## Swimming (task 168)

`rom-ai/src/swimming.rs`. A research that teaches swimming (a modifier on the stat `swim`) is not
weighed like other side research: it is wished (score 500, as a side research worth 200) only
while it **opens land** for an own unit type the row teaches that cannot swim yet: land within an
own city's economic radius (looked at every second tile) that a worker or builder cannot walk to
but could swim to, or a remembered enemy building on its planet that a soldier cannot walk to but
could reach across a **short swim** (`World::reachable_for` against `World::reachable_swimming`).
Otherwise it is never researched.

- **Workers.** A worker goes to the nearest gather site with a free slot that it can reach
  (`free_site`, `World::reachable_for`), and a building is given to a builder that can reach its
  site first. So citizens who swim are sent to island sites within their cities' reach, which
  before went to whoever stood nearest and failed `no_path`; before they swim, such sites wait
  for a worker on their own land.
- **The army and the sea lift.** Shallow water on these planets is not a thin strip: the coastal
  shelf is often 10 to 30 tiles wide, so a swim can be long and slow (half the walking speed).
  The military manager's "can most of the army get there" and the sea lift's walk tests count a
  swim only when it is **short** (`swimming::reaches`): the tile of the army's land nearest the
  target (within 30 tiles of it) has a tile of the target's land within 8 tiles. Then the army
  swims over and the sea lift does nothing; across a longer stretch of shallows, or deep water,
  the sea lift carries it as before. Swimmers still board and leave transports (a swimmer within
  reach of a ship boards it from the water). The water between the two shores is not looked at:
  two lands 8 tiles apart across deep water that are joined by shallows far away count as a short
  swim, and the walk there is found by the path search.

## Jetpacks and orbital drop (task 169)

`rom-ai/src/jetpacks.rs`. Data only: who can jump is `World::jump_range`, who can be dropped
`World::droppable_passengers`; no definition is named.

- **Research.** A modifier on `jump_range` or `orbital_drop` is worth a fixed 200 as a side
  research (its cooldown modifier 0), not its size times the army share as other entity stats:
  a jump range of 6 000 milli-tiles would otherwise outbid everything.
- **Walls and gaps.** In the attack phase, before the breach, every member that can jump now
  (not cooling, not in the air, not already ordered this thought) and is farther from the army's
  goal than its jump looks along the straight way to the goal, from its jump range down in
  half-tile steps, for a point `World::check_jump` accepts, at least two tiles nearer the goal
  and on land the goal can be walked to from, and jumps there when something it cannot walk
  straight across lies between (`World::walkable_line`: a wall, a building, water, cliffs), or
  when its walk to the goal failed `no_path` in the last 400 ticks or the goal cannot be walked
  to at all. A walled-in town is reached this way; members that cannot jump strike the wall as
  before (breach). A standing shield field stops the jump, so from the Spacefaring age, when
  the computer players' own lines become shield emitters, a powered line still has to be
  broken. The army's "can we get there" (`swimming::reaches`) also counts a gap narrower than a
  jump (the shore nearest the target within 30 tiles has land of the target's within the jump
  range less a tile), so it sets off against a town across a narrow channel and jumps it.
- **Orbital drop.** A colonising transport (`fleet.rs`, stage 2) over a world with a remembered
  enemy building, whose orbit no enemy ship holds (no remembered enemy entity in that orbit),
  first drops its infantry: at the first point `World::check_drop` accepts on the way from the
  enemy building nearest the point below it toward that point, from 8 tiles off the building in
  one-tile steps (the ship moves within its orbit until the point is within the drop range), else
  at the point below. Then it lands its builder as before; the troops on the ground go for the
  nearest enemy building there (`settle`).
- **Invasion.** With every allowed city standing (no room for a colony) and an infantry type it
  can drop, an idle transport takes an **invasion** voyage (`Job::Invade`, new; saved brains
  write it as 3) to the lowest-numbered enemy world in reach with a remembered enemy building
  and no own city: it comes down at home, takes up to 12 troops of the gathering main army (the
  profile's defence share stays home), sets off once loaded or after `LOAD_TICKS`, holds orbit
  over the enemy world and drops them as above; the voyage ends once nobody aboard can be
  dropped. The space manager wishes a transport for it as for a colony. An enemy world that is
  not known (no enemy building remembered there) is not invaded, and a colonising transport that
  finds nothing in sight below lands as before. *Task 173 replaced this paragraph: see "Other
  worlds" below (invasions are chosen by worth and strength, whether or not cities can still be
  founded, and land their troops when they cannot drop them).*

## Buildings that lift off (task 170)

`rom-ai/src/airlift.rs`. Data only: whether a building can lift off is `World::check_lift_off`,
where it may land `World::check_touch_down`; no definition is named.

- **Research.** A modifier on `lift_off` is worth a fixed 40 as a side research (before its
  price), not its size times the army share: the engines are bought late, when little else is
  left, and never before the Spacefaring age (their prerequisite).
- **Only under siege.** A production building (one that trains units), finished and on the
  ground, with its engines, lifts off when the enemy fighters it has seen in the last 400 ticks
  within 16 tiles of it outweigh its own fighters there, and another of its finished cities on
  the same planet, more than 31 tiles away, has no enemy seen within 30 tiles. At most one
  building lifts off a thought.
- **Landing.** A building of its in the air without a landing is set down beside the nearest such
  safe city: the first point, the city's centre and then 16 points on each of the square rings 9,
  13, 17 and 21 tiles about it, where `World::check_touch_down` passes; with no safe city, or no
  room there, as near as it fits to where it is. It never flies a building toward enemies or
  into combat.
- **Another planet, another star (task 170b).** When its planet holds no safe city, the building's
  reach (`World::lift_reach`) decides where else it may go: with reach 1 the safe city on another
  planet of its star system whose place in the system's plane lies nearest its planet's; with reach
  2, failing that, a safe city in the system fewest legs away along the routes its owner may take
  (`World::travel_path`, so the cluster tier holds), ties to the lower system id. A safe city there
  is one with no enemy seen within 30 tiles. The landing beside it is looked for as above, on that
  planet, and the `touch_down` order takes the building there: up to orbit, across the plane, through
  the jumps, down over its landing. A building in orbit or in space with nowhere to go stays where it
  is.
- **In the air** a producer is offered no training and no research (`View::producers`, the
  research manager's free producers).


## Other worlds (task 173)

Found by task 169: in every universe `ai-match` no computer player ever learnt of an enemy building
on another planet, so none invaded, dropped from orbit or took the war off its home planet; and
the sea lift's search of task 167 sailed to sixteen fixed points.

### The space scout

`rom-ai/src/survey.rs`. From the first age whose map scale reaches beyond the planet, one ship
looks over the other worlds (an army of its own, `Role::Survey`: saved as one more role code).

- **Which ship.** A spacecraft the player can train that may leave its planet's orbit
  (`World::is_orbit_bound`), is no orbital craft, carries no troops (an unarmed carrier), launches
  no craft and trades nothing: by its rows, never its key. Of those, the cheap ones (at most twice
  the lowest price before ramps, so a type the player owns many of stays cheap, and twice the
  lowest population, which still tells in the ages where prices are halved), the one that
  sees farthest. In the seeded rules that is the survey ship (the corvette, cheapest, sees less
  and was found to die sooner; a scout told to hold its fire died sooner still). The space probe
  and the satellite are bound to their orbit and are never scouts. No ship can leave its orbit
  before the Spacefaring age, so in the Fusion age the scout waits.
- **Wish.** Score 700, as the ground scout's, while no scout is out, a world is left to look at and
  no ship of the type stands free (a free one is enlisted instead, off the escort).
- **Order of visits.** Habitable planets in reach other than the home planet (a colony of its own
  sees little of its planet): those never looked over first, then the longest ago (a world is
  looked at again 36 000 ticks after); among them a planet where the player's research places an
  enemy capital (`World::known_capitals`), then the planets of a system where it does (the
  capital's system is known once the enemy is met, from the Unification), then the fewest jumps
  along the routes (`fleet::legs`, the order the route plan gives), then the nearest to the scout,
  then by id. A capital learnt of while the scout is elsewhere takes it there at once.
- **Over a world** it holds orbit and moves the point it holds over through a tour: where research
  places an enemy capital first, then the six face centres, then the eight corners (each half a
  sight radius in), the nearest of the lowest rank first; points within half its sight of the point
  below are done (bits of the army's `peak`). What comes into sight is remembered as every
  sighting is (`view::remember`). The tour ends when it is done, when an enemy city is seen there,
  or after 24 000 ticks; the world is noted with the tick (`Memory::surveyed`, saved: layout
  version 6, version 5 still reads).
- **Losses.** A lost scout is replaced after a pause of 1 200 ticks at the default pace, stretched
  by the pace as the ground scout's wait is (task 166); the next one goes on with the tour where
  the lost one stopped, unless an enemy city is known there by then.
- **Nearness on a sphere.** `World::distance` measures only within half a face; the tour and the
  coast search order far points by `View::far`, the chord between them on the sphere.

### Invasions

`rom-ai/src/invasion.rs`, led by the space manager's transports (`fleet.rs`).

- **Target.** An enemy world is known when an enemy building is remembered on a habitable planet in
  reach other than the home planet. Its buildings are weighed as the main army weighs a ground
  target: price over the danger around it (cities four times, a capital eight), over the jumps to
  its system plus one; first those no known battery covers (a building that fires up at the orbit,
  within its reach plus 12 tiles), then cities before other buildings that hold land before the
  rest. Armed enemy ships remembered in the world's orbit, or batteries covering every target,
  **hold** the world: the escort strikes it first (it takes the held world as its strike target)
  and no invasion sets off.
- **Strength.** The wave is the gathered main army's units at home that may ride the transport, as
  many as its room holds. It sets off only when its strength is at least the profile's attack ratio
  (falling over a long war as a ground wave's does, `army::wave_ratio`) of what was seen there: the
  enemy ground army remembered plus the defence around the target at full strength, or the
  strength of a wave lost there when that is more; it must hold at least `MIN_WAVE` units and be
  able to take the target (`army::can_take`). Only what fires at troops on the ground counts: a
  battery that fires only at the orbit (strength 23 400 in the seeded rules, against 60 for a
  city) would otherwise keep every invasion home.
- **Voyage** (`Job::Invade`). The transport comes down at home, the wave boards (its units leave
  the main army for the invasion's army, `Role::Invade`), it sets off once full or after
  `LOAD_TICKS` when what is aboard is still enough, and gives up and sets them down again after a
  further 2 400 ticks. Over the world it moves within its orbit to above the target (12 tiles), then
  drops its infantry where it can (task 169), else lands beside the target and sets them down, and
  lifts off again.
- **Ashore** the invasion's units go for the target, or the nearest enemy building they can walk to
  there, and fire on the weakest armed enemy in reach (`army::focus`); back home with nothing to do
  they rejoin the main army. A wave lost to its last unit leaves its strength as the defence
  measured at its target.
- **Transports.** One for a colony while one can be founded, and one for an invasion while an enemy
  world is known; the invasion's is wished at 700, as the ground scout, once the troops at home are
  enough (the colony's stays at 540). A world where an enemy city is known is no longer a colony's
  target.
- **The escort** fires only on what it sees now: a remembered building in the fog was refreshed
  every thought and fired on, and each order was refused ("attack target is hidden", 1 497 times in
  a Solar match once enemy worlds were known).

### The sea search on one planet

`rom-ai/src/sealift.rs`. The sixteen fixed points are gone. A searching transport counts every map
cell within its sight as looked at (`Memory::looked`, as the ground scouts do), and when near its
goal or idle sails to the coast cell looked at longest ago, never-looked first, the nearest first,
whose water it can reach from the harbour; cells it cannot reach count as looked at for a while.
A coast cell holds water the transport sails on and land among nine points (its centre and eight
points three tiles off). Cities inland are out of sight from the sea, so while none of the sea lift's soldiers is
ashore the transport takes one along from the harbour, the fastest of the gathered main army
else a ground scout on the home land, and sets it down on the first such coast whose land that
unit could not walk to from home; ashore with no enemy known it looks about on foot
(`army::next_look`), and once an enemy building is seen the sea lift's waves follow as before. A
capital with no water near has its harbour by the water nearest another of its cities on the
planet.

### Measured (task 173)

`rom ai-match` now prints per player an `explore` line (the first tick its brain remembered an
enemy building, the first on another world and which, the first invasion set off and how many,
the first tick one of its ground units stood on a world with an enemy city other than its home,
the worlds its scout looked over, the tick it ascended) and an `outcome` line (cities left and
each player's status; victory rules are off, so the winner is the only player with cities left,
if any). With `--trace` a `survey` line per player shows the scout, its world and tour, the
worlds looked over, the invasion's army, the enemies known per world, the main army and escort,
and the voyages.

`rom ai-match --db target/rules.db --universe --style <style> --start-age age.expansion --players
balanced:moderate,balanced:moderate --ticks 40000` (each race on its home planet, the Starfaring
age, 100 000 of every resource). Each was run twice with equal hashes. First enemy world seen /
first invasion set off / first drop, per player (P1, P2); "–" never:

| Style, seed | Main (0.158.0) | Task 173 | Hash |
| --- | --- | --- | --- |
| Solar 1 | P1 32 941 / – / –; P2 – | P1 13 821 / – / –; P2 – | `a92180efffbe79e1` |
| Solar 2 | none | none | `f9542a63d9b44733` |
| Cluster 1 | none | P1 35 061 / 38 441 / –; P2 12 061 / 14 642 / 18 202 (23 dropped) | `7745645975c27ed1` |
| Cluster 2 | P1 35 261 / 36 441 / –; P2 9 821 / 33 842 / 9 842 (13, a colonising transport over a world both had colonised) | P1 5 661 / 10 841 / 11 761 (13); P2 11 981 / 14 602 / 18 042 (17) | `aca8033a389006fc` |

No match had a winner within 40 000 ticks (cities at the end 30/11, 18/19, 26/29, 19/19). In Solar
1 player one found player two's home, but batteries cover all its cities, so no invasion set off:
the escort struck the planet from orbit instead (player two ended with 11 cities, against 21 on
main). In Solar 2 the scouts looked over worlds without seeing the enemy's buildings within the
40 000 ticks (a tour sees bands of a 192-tile planet, not all of it). These matches are chaotic: an
earlier version of this work (another scout ship type) took Solar 1 to an invasion at 12 521 and a
drop at 14 601, player two defeated, and player one ascended at 20 561.

The island seeds of task 167 (`--style map.one_world --ticks 72000`, separate landmasses), first
enemy building seen:

| Seed | Main (0.158.0) | Task 173 | Hash |
| --- | --- | --- | --- |
| 2 | P1 39 781; P2 never | P1 49 181; P2 58 581 | `e577e019fd62854b` |
| 8 | neither | P1 51 981; P2 61 661 | `b4b7096b47a8e2b7` |

In seed 8 player two's capital has no water within its border (its harbour is now found by another
of its cities, but it built no transport); player one's transport set a soldier ashore at 36 221,
found player two at 51 981 and carried waves of up to 30 over; player two saw player one's
buildings when they landed.

`rom duel --profiles balanced:moderate,balanced:easiest --seeds 1..20`: 20–0, mean tick 46 393, the
same winner and the same last tick in every seed as on main; the state hash is equal in four seeds
(1, 2, 6, 15) and differs in sixteen: the one part of this task active on a one-planet map is the
sea lift's search (where the searching transport sails, the soldier it takes along), and it never
decided a duel. `rom fight-matrix`: `strengths=305 unanswered=0`. `rom playthrough --seed 1` (the
simulation's own bot): `hash=18de088ac92ec4b0`, ascension `ascended_tick=64731
hash=d75f72f81ad7b944`, as on main.

## A human pace (task 182)

The owner (2026-11-29): even on easiest the computer built, researched and expanded "maybe even
instantaneously"; easiest should be slightly below a beginner, toughest on par with the fastest
human reactions.

**What was measured.** `rom-ai/tests/human_pace.rs` logs every order a brain submits with its
tick and counts *clicks*: an order, with the same order given in one thought to several units
that move and neither gather nor build counted once (a box-select), and the further stretches of a
line one builder lays counted with its first. For every construction and research it measures the
delay since the player could last pay for it without a break (price met and unlocked, sampled
every five ticks and before every thought). The table below is one computer player (`balanced`)
alone on seed 7 of the generated one-world map for 40 game minutes, run twice to the same hash
(`PACE_MINUTES=40 cargo test -p rom-ai --release --test human_pace -- --ignored --nocapture`).
The medians count things that were affordable long before the brain wanted them; the minimum is
the decision.

| Difficulty | Clicks/min | Most clicks in 1 s | in 10 s | First click | Clicks in first 10 s | Build delay min / median | Research delay min / median |
| --- | --- | --- | --- | --- | --- | --- | --- |
| easiest, before | 8.9 | 5 | 6 | 0.1 s | 5 | 0.1 s / 3.5 s | 0.0 s / 2.8 s |
| easiest, after | 6.0 | 1 | 2 | 8.1 s | 1 | 15.1 s / 161.8 s | 16.0 s / 29.8 s |
| easy, before | 14.5 | 5 | 14 | 0.1 s | 12 | 0.1 s / 2.0 s | 0.1 s / 1.8 s |
| easy, after | 12.0 | 1 | 4 | 4.0 s | 2 | 7.0 s / 113.3 s | 6.0 s / 15.6 s |
| moderate, before | 19.3 | 5 | 15 | 0.1 s | 12 | 0.0 s / 1.6 s | 0.1 s / 1.1 s |
| moderate, after | 18.6 | 3 | 10 | 1.6 s | 3 | 4.0 s / 20.3 s | 4.3 s / 7.0 s |
| tough, before | 24.1 | 4 | 21 | 0.1 s | 12 | 0.1 s / 0.8 s | 0.0 s / 0.3 s |
| tough, after | 21.8 | 5 | 19 | 0.8 s | 4 | 1.8 s / 4.5 s | 1.8 s / 3.8 s |
| tougher, before | 38.6 | 7 | 39 | 0.1 s | 13 | 0.0 s / 0.3 s | 0.0 s / 0.3 s |
| tougher, after | 36.1 | 6 | 36 | 0.3 s | 7 | 1.0 s / 8.3 s | 1.0 s / 1.5 s |
| toughest, before | 33.8 | 7 | 51 | 0.1 s | 13 | 0.0 s / 0.3 s | 0.0 s / 0.3 s |
| toughest, after | 46.2 | 9 | 56 | 0.1 s | 9 | 0.5 s / 1.1 s | 0.5 s / 0.8 s |

**What was found.**

- **No manager went around the budget**: every order goes through `Plan::order`. The one exception
  was the descent of an ascended player, now charged too.
- **The opening credit and the reserve were bursts.** A new brain started with 15 seconds of its
  budget and could hold 15 seconds and one order: easiest gave five orders on its first thought
  (tick 2) and every level five to thirteen in the first ten seconds.
- **Purchases came at the instant they could be paid.** At every level, easiest included, the
  shortest delay between being able to pay for a building or a technology and ordering it was
  0–0.1 s; the median was one thought.
- **A large share of every budget went on armies,** one order per unit: an attack-move of 21
  units cost 21 orders in one thought (the busiest seconds of moderate and up), so a level with a
  small budget could not move an army and one with a large budget looked like 25 actions a second.
- The budget itself rarely bound on average (a lone player had little to do): easiest used 9 of
  its 20 orders a minute, moderate 19 clicks of 80.

**What changed.**

- **Every order costs a click** (`Plan::order`, `Plan::charged`): one per worker, per queued unit,
  per construction, per research; units that move and neither gather nor build given the same
  order in one thought are one click (a box-select); a fortification line costs one click per
  builder (`Plan::order_along` for its further stretches). The credit spent is the clicks, not the
  orders.
- **Bursts of at most five seconds**: the credit holds at most `orders_per_minute × 100` ticks
  (and at least one order), and a new brain starts with that (`BURST_TICKS`).
- **The start is an event**: a brain first thinks after its reaction time.
- **Decision time** (`ai_difficulty.decision_ticks`): a construction, research, age advance, new
  city, fortification line or minefield the brain can pay is ordered only `decision_ticks` (a
  seeded spread of ±50 %, drawn from the brain's own generator) after the first thought that
  found it affordable, while every thought since did (`Plan::decided`, `Memory::decisions`, saved,
  layout version 7). Until then its price is kept from cheaper wishes, as a person keeps the money
  for what he is about to buy; an opening step waits for its decision (`Outcome::Deciding`). The
  decision goes on while the budget is spent.
- **Reaction time includes noticing**: `reaction_ticks` is from a new threat to the answer; the
  brain waits `reaction_ticks − think_interval_ticks` after first seeing it (`reaction_wait`), for
  the alarm, the armies' answer to intruders and the militia. Once that wait is over the armies
  take their orders first (as under attack), so a slow mind does not answer intruders only after
  its building.
- The economy's pace (worker moves between resources) is at least the decision time.
- A new ship still on the ground is not sent on a journey (the simulation refused it; with the
  fleet cheaper to move it was counted among a fleet setting off).
- **Values** (`db/seed.sql`, game time):

| Difficulty | Think every | Orders a minute | Reaction | Decision (±50 %) |
| --- | --- | --- | --- | --- |
| easiest | 2 s (was 5) | 10 (was 20) | 10 s (was 30) | 22.5 s: 11–34 s |
| easy | 1 s (was 3) | 20 (was 40) | 5 s (was 15) | 11.5 s: 6–17 s |
| moderate | 1 s (was 2) | 40 (was 80) | 2.5 s (was 3) | 6 s: 3–9 s |
| tough | 0.5 s (was 1) | 80 (was 160) | 1.25 s (was 1.5) | 3 s: 1.5–4.5 s |
| tougher | 0.25 s (was 0.5) | 150 (was 300) | 0.5 s | 1.5 s: 0.75–2.25 s |
| toughest | 0.25 s (was 0.5) | 300 | 5 ticks (was 10) | 0.6 s: 0.3–0.9 s |

  The answer to intruders now comes 8–10 s after they appear at easiest (it waited 30 s since
  task 67, more than a beginner) and within 5 ticks at toughest. The grace and wave settings are
  unchanged: the duel and `rom first-attack` below show they still hold.

**Tests** (`rom-ai/tests/human_pace.rs`, each scenario run twice to the same hash):
`easiest_keeps_within_its_budget` (easiest against moderate for ten game minutes: the replayed
credit never goes below zero, at most ten clicks a minute, never two within three seconds, the
first after the reaction time), `nothing_is_bought_before_it_is_decided` (easiest, moderate,
toughest: no construction or research ordered sooner than half its decision time after it could
be paid), `toughest_answers_within_five_ticks` (intruders appearing at every offset in its thinking
are answered within five ticks; easiest answers in 8–10 s). On the old code the first and the last
fail (an opening burst; toughest answered after 10 ticks).

**Strength order.** `rom duel --profiles balanced:moderate,balanced:easiest --seeds 1..20 --jobs 2`:
before 20–0, mean tick 46 393; after 19–0 with one draw (seed 9), mean tick 48 775 (decided
matches: every seed but 9 won by moderate). Seed 9, traced: moderate's first attack failed
(tick 24 000), its militia were lost answering raids, and from tick 48 000 it was left with food
and timber below a citizen's price, its age research (`tech.science.2`) keeping the food it had
and its remaining hands scholars that gather only knowledge; it gave no order for the rest of the
match while easiest reached age 5. That stall is the economy's (a reservation with nobody left to
gather what it waits for), not the pace; the pace only changed the course of the war.
`rom first-attack --seeds 1..8 --difficulties easiest,easy,moderate` (first wave earliest / mean,
first building hit earliest / mean): easiest 48:01 / 53:18 and 48:30 / 52:47 before, 48:19 / 52:07
and 48:32 / 51:35 after; easy 45:01 / 45:01 and 45:00 / 45:24 before, 45:01 / 45:01 and 45:10 /
45:23 after; moderate 16:35 / 22:44 and 23:13 / 25:20 before, 20:00 / 22:21 and 16:43 / 26:43
after. The graces still decide when the low levels come, so they stay.
`rom playthrough --seed 1` (the simulation's own bot, no computer player): `hash=18de088ac92ec4b0`,
ascension `ascended_tick=64731 hash=d75f72f81ad7b944`, unchanged.

## Computer-assisted affairs (task 193)

A person can have a computer run two of their own affairs, each switched on and off at any time
during the match from the HUD (`docs/hud.md`, "Assistant panel"). It is free for everyone: the code
sits behind `rom-ai`'s `assist` feature, which `rom-app`'s `assist` feature (on by default; named `hd` before task 199) turns on;
`cargo build -p rom-app --no-default-features` builds the game without it.

- **What it is.** `rom_ai::Assistant`: a `Brain` for the person's seat of which only chosen
  managers run. Profile `balanced` (the default computer's); the difficulty the person picks sets
  only the pace (think interval, orders a minute, reaction and decision time, task 182; default
  moderate). It makes no mistakes on purpose, sees only what the person sees (`sees_all` off),
  keeps the profile's whole economy and gets no income bonus.
- **Civilian affairs:** the economy manager's wishes and assignments (workers to resources, idle
  workers put to work, unfinished buildings tended, traders on routes, workers trained for free
  slots), the construction manager's buildings (houses, production, storage, gather sites,
  unattended sites, lost buildings put back) and, when the person allows them, new cities and
  colonies, and traders for the routes between the person's cities. Research and the ages only
  when "Research" is ticked (off by default). It trains no soldiers, opens no opening book and
  leaves the market to the person.
- **What holds a town back.** In the first age the way to the next costs food and timber; a town
  has at most five farms (`bld.farm` is limited per city), so its food levels off near 50 a period
  and the age comes after about twelve game minutes (seed 11: age 1 at 12–14 minutes). From the
  second age the research wants wealth, which no one gathers: it comes only from traders on routes
  between the person's cities (or from the market, which the assistant does not use). A town
  whose resources have no room for another site (`Economy::stuck`) while the person has not
  allowed new cities is therefore stuck: the assistant says so once in the event line and in the
  panel's title ("TOWN FULL: ALLOW NEW CITIES", `Assistant::wants_city`) and founds no city
  itself. With new cities allowed it founds the second city, trains traders for the route (the
  computer player's own trader wishes, `production::trader_wishes`) and wealth comes in.
- **Defense affairs:** raided towns call up their militia (the militia manager); armed intruders
  seen inside the territory (or a city's economic radius) are answered, once the pace's reaction
  time has passed, by the fighters standing idle at home within 60 tiles, with an attack move to the
  one nearest a city; a defender found outside the territory is walked back, and all of them return
  to where they were called from once the intruders are gone. No order ever targets a place
  outside the territory. Damaged defences and cities (a city struck down is raised again) are
  repaired, two a thought at most; towers, batteries, walls and minefields are built where the
  computer player would build them (construction and `fortify` wishes of buildings that carry
  weapons, guard the orbit, hold territory without being a city, or are walls and minefields).
- **The person stays in charge.** Whatever the person gave an order to in the last game minute
  (heard from the match journal: the person's orders in it, the assistant's own recognised and
  passed over) and every member of a control group is left alone: the plan marks them busy and
  refuses any order to them (`Plan::hands_off`). The reserve the person sets is taken off every
  resource before the plan spends. It disbands nothing and pulls nothing down (`Plan::gentle`).
  It moves no camera and drives no HUD. Switching an affair off stops its orders from the next
  tick; nothing it began is undone.
- **One way in.** It returns ordinary orders, given through the person's order sink like clicks:
  standalone the world takes them at once, in a network match the client sends them to the server
  and every machine applies them from the journal, so other machines need nothing and a match with
  an assistant replays from its journal.

**Tests.** `rom-ai/tests/assist.rs` (feature `assist`):
`civilian_affairs_grow_a_seat_and_replay_from_the_journal` (a seat left alone for eight game
minutes at moderate pace: 1 → 8 buildings and 5 → 13 units, no research or military order; two runs
alike, and the accepted orders alone replayed on a fresh world end in the same hash),
`defense_answers_intruders_and_stays_in_the_territory` (no attack without intruders; four enemy
soldiers inside the borders are met with attack moves, at least one falls, no order targets a place
outside the territory, no own soldier is found outside it, three enemies at their own city are left
alone; run twice alike), `what_the_person_ordered_or_grouped_is_left_alone`,
`research_advances_the_age_and_a_town_without_room_wants_a_city` (research ticked: at least five
technologies and the second age within fourteen game minutes, knowledge income, one city and the
hint; the journal replays), `new_cities_bring_trade_and_wealth` (new cities allowed: a second city,
wealth income from its traders, the journal replays), `spending_stops_at_the_reserve` (every purchase leaves at least the reserve; with everything in
reserve nothing is bought), `switching_off_stops_the_orders_on_the_next_tick` (and the pace changes
during play). `rom-app` `assist_view` tests: an assisted match led by a match core and followed
from its journals ends in the same hash, the assistant's own orders are not taken for the
person's, the person's are, and off means off.

**Measured.** Brains are unchanged (the assistant's limits are empty or off for them):
`rom playthrough --seed 1` `hash=18de088ac92ec4b0`, ascension `ascended_tick=64731
hash=d75f72f81ad7b944`; `rom duel --profiles balanced:moderate,balanced:easiest --seeds 1..20`
19–0 with one draw, mean tick 48 775, as on main. Screenshots: `img/193-assistant-panel.png`,
`img/193-assistant-town.png` (sixteen game minutes with nobody giving an order, research and new
cities allowed, `docs/tasks/193-assistant-town-script.txt`).

## The capital passes on (task 221)

- **Home follows the capital.** `View::cities` lists the capital first; home, the rally point,
  the home guard and defence read the first city, so when a capital passes to another city (it
  fell under the conquest rule, now the default) or moves, the computer player's home moves with
  it and it goes on working from there.
- **Moving the capital** (`rom-ai/src/capital.rs`, every think): a computer player orders
  `move_capital` when its capital is under siege (neutralised, or below half its hit points)
  and a refuge exists: another own city at least half the capital's size (`World::city_sizes`),
  not neutralised and above three quarters of its hit points, the largest first, then the
  oldest. It orders nothing while a move is under way or the cooldown runs (so at most one move
  per cooldown), nor when it cannot pay.

## Traders route themselves (task 223)

- **No trade orders.** The simulation gives every idle trader the nearest available route (an
  own city near the trader to the nearest valid partner, `World::auto_route_target`) when it is
  trained and whenever it stands idle with a route slot free, for every player. The economy
  manager's own routing (`economy::trade`, `route_for`, the longest route from the home city)
  and the memory of cities a trader found no way to (the `trade` arm of `heed_failures`) are
  gone: the simulation passes such a city over by itself (`trade.auto_route_retry_ticks`). The
  order budget they spent goes to other managers. The assistant's "traders on routes" is the
  same automatic route.
- **Route limit.** `View::caravan_limit` reads `World::caravan_limit`: two routes per own city
  plus one per Commerce level, so a computer player with more cities trains more traders
  (`trader_wishes`, up to the limit; freighters up to half of it, as before).

## No attrition; drone operators strike a city across (task 227)

Enemy land wears nobody down any more (`docs/database.md`, "No enemy-territory attrition; drones
reach a city across"). The supply side changed only in its comments: the main
army still takes one supply cart per eight members and waits up to three minutes for up to
three, now for the vehicles the carts repair, and `supply_type` picks the first trainable cart
by id (the relief radius it compared is gone; both carts had 8000, so it is the same cart).

The drone operator's drones reach 32 tiles. The army choice weighs a unit's reach in its staying
power (`production::value`, `hp + reach / 50`); counted in full, an operator rose from 130 + 160
to 130 + 640, and the computer players made operators a third to half of their armies. On the
owner's review the reach now counts no farther than `unit.respond_range` (12 tiles, the distance
a unit takes on enemies by itself; a longer reach strikes only what the army already sees): the
operator counts 130 + 240. Only units reaching beyond 12 tiles change (rocket artillery 13,
railgun battery 14, warships of 13 to 16 count 12). Two balanced:moderate players from the
information age with every research done, 60 000 ticks, seeds 1–3 (a throwaway probe beside
`ai-match`), operators trained (most alive, of at most this many armed units):

| Seed | Before task 227 | Reach counted in full | Reach capped (as built) | Drones sent (as built) |
| --- | --- | --- | --- | --- |
| 1 | 55 (55 of 349) | 110 (91 of 279) | 15 (14 of 359) | 61 |
| 2 | 25 (25 of 201) | 138 (48 of 131) | 59 (59 of 219) | 80 |
| 3 | 56 (56 of 366) | 229 (113 of 231) | 63 (45 of 273) | 1 438 |

Operators are again a modest share, about what they were before (4 %, 27 % and 16 % of the
largest army against 16 %, 12 % and 15 %). They are used as intended: from the operator's place
behind the army the grid flies to the full leash and strikes, the grid 31.0 tiles from its
operator at the median and at most 31.06. Before this task no operator of these
matches sent a drone in an hour of play. `rom duel` (balanced:moderate against balanced:easiest,
seeds 1–20) does not reach the information age: 20–0, mean tick 48 602 → 41 379, the shorter
matches from waves that no longer wear down at the enemy's city. `rom fight-matrix`: 301
strengths, none unanswered (18 shore-defence rows against warships fewer).


## Computer players found automated colonies (task 219)

Task 214 found that no computer player founded an automated colony in 260 000 ticks of
`rom ai-match --players balanced:moderate` (seeds 1–3), though it researched them early in the
Spacefaring age; the colony wish (520) seemed to lose to the crowded town's other wishes.

**Cause.** Not the score: in those matches the stores held 37 000–67 000 metal and 4 900–13 000
energy against the colony's 400 and 200. A trace of seed 1 through the Spacefaring age showed:

- **No site.** The brain looked for a colony's site as for a city's (`find_city_site`): on a
  lattice from the city spacing (20 tiles) to the search reach (34 tiles) round each town. Those
  matches run on the one-planet test map of 128 tiles without `--universe`, a single island,
  and six towns had built it over by then: of the 1 608 lattice spots none had room for the
  colony's 5 × 5 footprint and its lane (398 under a building, 510 on sea or coast, 344 off the
  map, 29 unexplored, 318 on plain with a building or water inside the footprint), and no such
  room was left anywhere on the island.
- **The thought's allowances.** The colony wish is served after the crowded town's other
  buildings (oil wells, automated sites, the space centre, the fusion plant, the spaceport, at
  580–880), whose searches fail in a full town: by the colony's turn the thought's 60 000 tile
  lookups were spent (71 000–75 000), so its search stopped at once; and a failed search earlier
  in the thought ends every later one (`searched`).
- **On a planet** (`--universe`, the game's map) the ring still had spots, and colonies were
  founded at 0.193.0 too (table below): up to one per town, in bursts (eight or nine within
  6 000 ticks), among the towns, their areas inside the towns' borders.

**Change** (`rom-ai` only; from data: the colony component, its `et_colony_site` rows, its
territory row and the city spacing).

- **A site of its own** (`sites::find_colony_site`). Spots on a lattice of every fourth tile
  out to the edge of each own town's (and colony's) borders and a colony's area beyond; a spot
  must stand clear of every own town's and colony's economic area by half a colony's area (and
  the city spacing), fit with a lane, be no other player's land and out of known danger. Its
  room is the free ground in the colony's area on a lattice of every second tile (explored,
  buildable, no known building, no other player's land, no own town's area); the first spot,
  nearest a town first, with room for every site the colony keeps (15 automated sites of 4 × 4
  with a lane: 93 lattice points) is asked of the simulation, else the roomiest with half of it
  (at most 64 spots weighed). Where no such ground is left, a city's place among the towns will
  do (`find_city_site`, as before).
- **Own allowances.** The colony's search has its own allowance of tile lookups (120 000) and
  previews (four), so the failed searches of a crowded town before it in the thought no longer
  stop it, and its own failure does not end the later searches of the thought. A search that
  finds nothing is left for 1 200 ticks, as every other (`memory.no_site`).
- **How many by difficulty** (`Weights::colonies_pct`, from `ai_difficulty.economy_pct`): as
  many colonies as that share of the complete towns, at least one: easiest 50 %, easy 80 %,
  moderate to toughest 100 %. With 15 towns (the most a computer player held in the matches
  below) that is 7, 12 and 15; with 6 towns 3, 4 and 6.
- **Unchanged:** the wish's score (520) and that it is not saved for: a colony is bought from
  what the age path, the army and the economy leave, so it starves none of them.

**Measured.** `rom ai-match --universe --players balanced:moderate,balanced:moderate --ticks
220000`, seeds 1–3 (each race on its home planet; every player reaches the Spacefaring age),
at 0.193.0 and with this change; the colonies were counted by a throwaway probe beside
`ai-match` (not committed). First colony: tick (age, counted from 0) and ticks after reaching
the Spacefaring age; colonies held at tick 220 000; the tick of the last age (14) where reached.

| Seed, player | Spacefaring | First colony, 0.193.0 | First colony, task 219 | Held, 0.193.0 → 219 | Age 14, 0.193.0 → 219 |
| --- | --- | --- | --- | --- | --- |
| 1, P1 | 153 487 | 154 521 (10), +1 034 | 155 541 (10), +2 054 | 15 → 15 | 212 351 → 196 471 |
| 1, P2 | 159 336 | 183 461 (10), +24 125 | 167 641 (10), +8 305 | 8 → 14 | – → – (13 at 201 582 → 201 642) |
| 2, P1 | 153 307 | 161 681 (10), +8 374 | 162 141 (10), +8 834 | 15 → 15 | 196 031 → 196 131 |
| 2, P2 | 149 568 | 151 941 (10), +2 373 | 152 381 (10), +2 813 | 13 → 15 | 191 912 → 191 692 |
| 3, P1 | 145 847 | 148 101 (10), +2 254 | 148 181 (10), +2 334 | 11 → 15 | 188 151 → 188 391 |
| 3, P2 | 145 488 | 146 761 (10), +1 273 | 147 041 (10), +1 553 | 12 → 15 | 183 392 → 183 472 |

Every player founds its first colony in the Spacefaring age and holds one per town by the end
(15, or 14 for the player of seed 1 with 14 towns; 8 to 15 before); a colony keeps its fifteen
sites (15 to 16 buildings in its area on average). The slow player of seed 1 founds its first
15 800 ticks sooner; in the other runs the first comes 80 to 1 020 ticks later than before (the
search now looks for room of its own first). The last ages are reached
within 240 ticks of before or sooner (seed 1, P1: the last age 15 900 ticks sooner), and the armies at
the end are as large (142–257 soldiers against 137–251). On the one-island test map (`rom
ai-match --players balanced:moderate --ticks 260000`, seeds 1–3) no colony is founded, before
or after: the island is built over (above); flat maps are a test harness only.

The duel table (`balanced:moderate` against `balanced:easiest`, seeds 1–20) stays 20–0, mean
tick 41 379, and the fight matrix 301 strengths, none unanswered: neither reaches the
Spacefaring age. `rom playthrough --seed 1` (no computer player) is unchanged:
`e41549c617306c5c`, ascension `6fd4f254055bd794`.

## Computer players play the ascended game (task 236)

The owner (2026-12-09, `docs/ascended-play.md` section 5): a computer player that ascends chooses
its side and avatar, guards the avatar, uses its powers toward its win and uses stellarators. In
`rom-ai` only: `ascended.rs` (the ascended player's thought), `rings.rs` (stellarators for
material players); the brain's ascended branch keeps its rally point as the avatar's post. The
behaviour is described under "As built (task 236)" in `docs/ascended-play.md`.

**Measured.** `cargo test -p rom-ai --test ascended`: on a universe of six systems and the
celestial home, the evil (rivals left) destroys cities, planets and systems to its win, never
its ally's, and its avatar kills an enemy avatar sent at it; the good (nothing left to gain)
brings bodies to life, creates bodies and stars to its win and places two stellarators on its
ally's planet; a material computer player with the Stellarator Survey sends its army through a
stellarator across its planet. Each runs twice with equal hashes. With the seed's cooldowns
(`win_timings_with_the_seed_constants`, ignored, release), counted from the order to ascend:
- **The good** wins at tick 72 212: the first body brought to life at 52, the first planet body
  created at 171, the first star at 24 211 (five bodies 6 000 ticks apart open the stars), then
  a star every 12 000 ticks. It placed two stellarators, both on its ally's planet.
- **The evil** wins at tick 480 092: the first city at 52, the first planet at 48 072 (five
  cities 12 000 ticks apart), the first system at 192 092 (five planets 36 000 apart), then a
  system every 72 000 ticks.

Both follow the cooldowns to within one thought: the powers, not the choice of targets, set the
pace. The evil needs rivals with five cities, five bodies and five systems it may destroy; an
evil player whose rivals are all gone before then has nothing left to do and descends.

In a match of computer players: `rom ai-match --seed 1 --universe --start-age age.federation
--start-placement together --players balanced:toughest,balanced:easiest --ticks 200000`
(hash `86f877e6771154df`, twice). The toughest player defeats the easiest, researches everything
and ascends at tick 44 221 with nothing left to gain. It takes the good path and wins at tick 116 252,
72 031 ticks later. That is the measure above: five bodies brought to life within two thousand
ticks, a body created every 6 000 and then a star every 12 000. With the victory rules off it
then has no power left and descends, to the first age.

The evil in a match of computer players: with `--seed 2` and the players
`balanced:toughest,balanced:toughest,balanced:easiest`, the easiest player is losing when it ascends,
about tick 52 000, and takes the evil path. It destroys a rival city every 12 000 ticks (52 000,
64 000, 76 000). The run was stopped at tick 78 000, as it advances only about 2 000 ticks a
minute. At the seed's cooldowns the evil's win comes about 480 000 ticks after it ascends.

## A wider city spacing for the movie (task 241)

The owner (2026-12-11, issue #241): in the movie, cities crammed together make their limits hard
to read, and their Energy Shields' domes, each over its city's area, pile up into a blue mist. The
rules stay as they are (`city.spacing` 20 tiles, every hash, the duel); only the computer players
that play the movie spread their cities.

- **The option.** `Brain::set_city_spacing(Option<i64>)` (milli-tiles; `Brain::city_spacing`
  reads it). `None`, the default, is the brain as before; a spacing no wider than the rules'
  `city.spacing` changes nothing either. A host setting like the assistant's duties: it is not
  saved with the brain, the host sets it again after a load. `rom ai-match --city-spacing
  <milli-tiles>` sets it on every brain; task 240 wires `--autopilot-city-spacing` in the
  application.
- **What it does.** Every site the brain looks for a new city (`find_city_site`, the expansion
  and the assistant's towns) or an automated colony (`find_colony_site`) stands at least that far
  from every city it knows of: its own, standing, as sites or ordered to be founded, and other
  players' on ground it has explored. The search is today's: the ring beyond the spacing (here
  from the wider spacing to 14 tiles beyond it, `WIDE_RING_TILES`, as wide as the rules' ring of
  20 to 34 tiles) round each town, then the same ranking and previews; spots nearer a known city
  are passed over before their ground is looked at, or the thought's allowance of lookups went on
  ground in other towns' reach. Where the whole search finds no site, the search is made again at
  the rules' spacing with the allowance it started with, so the brain never stalls. The first
  city on another world, which a landed builder founds at the simulation's nearest site
  (`World::find_city_site`), and an ascended player's descent keep their own searches.
- **Strict.** `Brain::set_city_spacing_strict(true)` (`rom ai-match --city-spacing-strict`)
  drops that fallback: where no site that far is found, the brain founds no town and no
  automated colony on that world; it goes on colonising other worlds as before. Off by default,
  and without a wider spacing it changes nothing.
- **The movie's value: 80 000 (80 tiles), strict.** The movie starts in the Spacefaring age. A
  city's area is 16 tiles, grows by up to 8 with its buildings and is widened 6 % a civic level,
  compounded: 16 000 x 1.06^11 + 8 000 = 38 365 milli-tiles at civic level 11 (Spacefaring), so
  two neighbours at the cap touch at 76 730; 80 000 keeps about 3 tiles of open land between
  their areas and their domes. The areas keep growing in the later ages (40 186 at level 12,
  42 117 at 13, 44 164 at 14), so in the last ages neighbouring domes overlap by up to 8 tiles
  again. An earlier value of 52 000 was measured below; it is too small once the civic track
  widens the areas. Strict, because the fallback is what crowded the towns in the measurements
  below.
- **When it holds.** A city must stand in its founder's borders, 40 tiles before the civic track
  widens them, until the Enlightenment age allows free colonisation. Before that a site far out
  is outside every border: the brain falls back to the rules' spacing, or founds nothing when
  strict. The movie starts after that.
- **Measured** (`rom ai-match --universe --style map.many_worlds --start-placement together
  --research-speed 500 --seed 5 --players balanced:easiest,builder:easiest`; cities at the end
  with the automated colonies; the smallest distance from one of the player's cities to any other
  city; "crowded" counts its cities with another city nearer than 52 tiles):

  | Start, ticks | Option | Cities P1 / P2 | Smallest distance P1 / P2 (tiles) | Crowded P1 / P2 | Hash |
  | --- | --- | --- | --- | --- | --- |
  | Ancient, 198 000 | none | 11 / 9 | 20.1 / 20.1 | - | `a426fc2690afb73c` (as before the task) |
  | Ancient, 198 000 | 52 000 | 11 / 10 | 21.0 / 24.2 | 5 / 5 | `fff90af0428810eb` |
  | Spacefaring (`--start-age age.starfaring`), 100 000 | none | 22 / 22 | 20.1 / 20.1 | - | `8769bbf65c777141` |
  | Spacefaring, 100 000 | 52 000 | 22 / 22 | 21.0 / 26.8 | 10 / 2 | `a1fea579e386e055` |

  From the Spacefaring start, no city was founded nearer than 52 tiles to another until tick
  69 721 (a trace of the fallbacks in the same run). Then player one's world had no
  spot left that far: it founded one town (tick 69 721) and three colonies (78 121, 86 521,
  93 721) at the rules' spacing; each crowds the towns around it, hence 10 and 2. Player two never
  fell back. From the Ancient age half the cities were founded before free colonisation, where
  the brain falls back. Ages reached and income are within the run-to-run spread (both
  players reach the Galactic Federation from the Spacefaring start, with and without the option).

- **Measured in the movie's settings** (`rom ai-match --universe --style map.many_worlds
  --start-placement together --start-age age.starfaring --research-speed 500 --seed 5 --players
  balanced:toughest,balanced:moderate --ticks 200000`; the peak count of cities and colonies,
  sampled every 1 000 ticks, as are the smallest distance and "crowded", which here counts cities
  with another city nearer than 80 tiles):

  | Option | Cities P1 / P2 | Smallest distance (tiles) | Crowded | Ascended P1 / P2 | End | Hash |
  | --- | --- | --- | --- | --- | --- | --- |
  | none | 27 / 12 | 20.1 / 20.1 | - | 33 421 evil / 38 821 good | P2's ascended win, 111 053 | `048c4c7df435a565` |
  | 80 000 strict (run twice) | 9 / 12 | 80.6 / 80.0 | 0 / 0 | 33 081 evil / never | none by 200 000 | `9893275cdf6175a6` (both) |
  | 80 000, not strict | 11 / 12 | 25.6 / 25.8 | 6 / 1 | 33 081 evil / never | none by 200 000 | `4202dc31431b4061` |

  The cities keep their distance, but player two never ascends, with or without strict: it stays
  in the Abundance age from tick 23 252 with full stocks and an idle library. The cause is in the
  brain, not the spacing. While its army marches, a thought gives the army two thirds of the
  orders left, at least one (`(all * 2 / 3).max(1)` in `Brain::think`), even when none are left;
  every such thought spends an order the brain does not have, its order credit falls without end
  (-117 600, 98 orders in debt, at tick 32 012) and every other wish, research included, waits.
  The spread cities only change the match enough for player two's army to march for long. Capping
  the share at what is left (`.max(1).min(all)`) lets player two ascend (good, tick 42 241) and
  win (114 473) with the spacing strict, but it changes every match where an army marches without
  credit: the duel's mean tick goes from 41 379 to 37 419 (still 20 - 0), and the movie's settings
  without the option then crash at about tick 141 000 (a division by zero in `rom-sim`'s
  `Geometry::offset`, called by `World::offset` from the brain's sealift). It is left to a task of its own.

## The order budget stays out of debt; the sealift's corner cells (task 244)

Found by task 241 on the movie's settings (issue #244). Two faults, in `rom-ai` and `rom-sim`.

- **The order budget.** While an army marches, `Brain::think` gives it two thirds of the orders
  left, at least one, and now never more than are left: `(all * 2 / 3).max(1).min(all)`. Before,
  a thought with no order left still gave the army one; it was spent, the credit fell below zero
  and every later thought started in debt, so nothing else was ordered (training, workers,
  research) while the army marched and until the debt was paid off. No other share of the budget
  has that pattern: every other order goes through `Plan::order`, which refuses one when none is
  left. `Brain::order_credit` reads the credit. The scenario test `tests/budget.rs` (a slow
  `tougher`, 30 orders a minute, whose army of twenty marches on the other city for 12 000 ticks)
  keeps a credit of at least 0 and researches three technologies on the march; before, its
  credit fell to -109 950 (about 92 orders in debt) and it researched one, at the end. Run twice, equal
  hashes.
- **The crash.** The sea search samples nine points around the centre of each map cell
  (`sealift::coast`). Cells are 8 tiles; a planet face that is not a whole number of cells wide
  has a last row and column of cells whose centre lies past its edge. On the movie's home planet
  (178 tiles a face, 23 cells) the corner cell's centre is (180 000, 180 000), past both edges;
  stepping it by (0, 0) reached the corner split in `Geometry::offset` with both axes outside and
  no step along either, and divided by the step's zero x. `Geometry::offset` now returns a
  position given off its face unchanged where the split has no divisor (only such a position can
  reach it; every other input is stepped as before), and the sea search samples around the
  centre of the part of the cell on the face (`sealift::on_face`).
- **Measured** (the movie's settings, `rom ai-match --universe --style map.many_worlds
  --start-placement together --start-age age.starfaring --research-speed 500 --seed 5 --players
  balanced:toughest,balanced:moderate --ticks 200000`):

  | Option | Ascended P1 | Ascended P2 | End | Hash |
  | --- | --- | --- | --- | --- |
  | 80 000 strict (run twice) | 33 061 evil | 42 241 good | P2's ascended win, 114 473 | `7ed02b57ae4a3d96` (both) |
  | none | 55 041 good | 54 421 evil | P1's ascended win, 127 082; P2 defeated | `7cdffca200906f7a` |

  Both run 200 000 ticks; before, the second panicked at about tick 141 000.
- **The duel moves on purpose** (`rom duel --profiles balanced:moderate,balanced:easiest --seeds
  1..20`): 20 - 0 as before, mean tick 41 379 → 37 419. Both difficulties think more often than
  they earn an order (moderate two thirds of one a thought, easiest a third), so every march
  used to put them into debt and stop their towns. Now the armies get their share of what is
  there and the towns go on training and researching while they march; the stronger side ends
  matches sooner (11 of 20 shorter, the longest most: seed 17 61 553 → 30 433, seed 7 51 689 →
  34 604, seed 5 63 706 → 49 676). The geometry and sealift changes alone leave the duel at
  41 379. The fight matrix (301 strengths, none unanswered) and `rom playthrough --seed 1`
  (`7c7079042bfc68f4`, ascension `e7f7de3744724ddf`) are unchanged.

## The movie's options: garrison, walls, patrols (task 248)

The owner (2026-12-13, issue #247), after the ages montage of task 247: military buildings grouped
outside the cities near a fort, walls with gates and towers, aircraft from the Modern age and
warships at sea within sight of the city. Four options of the brain (`showcase.rs`), each off by
default and not saved, like the city spacing above; the computer players' own play, every hash
and the duel are unchanged. The application turns them on for its autopilot with
`--autopilot-garrison-outside`, `--autopilot-walls`, `--autopilot-air-patrol` and
`--autopilot-sea-patrol`.

- **Garrison outside** (`Brain::set_garrison_outside`). A building that trains soldiers (a Train
  row of a military unit) or a fort (tag `fort`), and that may stand anywhere in the territory (no
  `in_city_radius` or `adjacent_terrain` rule: a dock stays on its shore), is placed on the
  garrison ground: beyond the economic radius a city can grow to (its type's own plus
  `city.radius_from_buildings_max`, or its radius now if wider) and 5 tiles more, and beyond the
  ring of walls by 2.5 tiles when that option is on, within the city's border and 12 tiles
  beyond (a fort's own border widens the land), the nearest spot to the fort out there, else to
  the first garrison building, else to the city. Where no such spot is found it is placed as
  before.
- **City walls** (`Brain::set_city_walls`). Once the builders can lay a wall segment that has a
  gate (`et_fortification`), the capital is ringed with it, once: an octagon at four fifths of
  the city type's border radius (32 tiles; the economic radius grows with the ages' techs, to
  about 31 tiles in the Modern age, and a ring laid round it was laid again each age), one line
  per face of the planet (a corner beyond a face's edge leaves
  a gap), gates in the middle of the sides facing each quarter and the garrison ground, laid by
  up to six builders, one stretch each. A site that would close on a building, a resource or a
  gather site is left out, as for the lines of task 147b. The walls are upgraded with the age
  techs (`upgrade_type`). Then towers (tag `tower`), two a gate, are built inside the ring beside
  the gates. Own units pass the gates, so the town's people get in and out.
- **Air patrol** (`Brain::set_air_patrol`). Once an own producer can train an aircraft (a type
  that takes off and lands), the strongest is trained until four fly (an airfield first when
  there is none); the first four aircraft by id of the strongest type the player trains now (an age's newer
  aircraft takes over, and the patrol is filled with it) are kept out of the armies and fly a loop of four
  patrol points ten tiles round the capital.
- **Sea patrol** (`Brain::set_sea_patrol`). Where a warship from the harbour can reach water
  24 to 56 tiles from the capital, the best warship the player can train is trained until three
  sail (one dock first when there is none; before it, water beyond the navy's own search of 34
  tiles counts); the first three warships by id of the strongest type its docks train now are kept out of the
  navy
  and patrol the nearest such water and the water in the directions either side of it.

- **Upgrades of the patrols.** With either patrol on, the upgrades of the patrolling types
  (`cat.upgrades`) are researched as soon as they can be, so the frigates of the Age of
  Discovery do not still patrol in the Automation age.

Every move is an ordinary order (`construct`, `train`, `research`, `patrol`). Tests: `tests/showcase.rs`, a
behaviour test and a determinism test (the same start twice, equal hashes) per option.
