# Game content: technology tree, buildings, units

Status: design, 2026-11-13. Replaces the placeholder content of the seed.
Numbers are first-pass values meant to be tuned by playing; the structure is
what matters. Names are historical, ordinary military or scientific
vocabulary, or invented here.

## 1. How the content is produced

The content is too large to type by hand row by row. It is **generated**:

- `app/db/content/generate.py` (Python 3, standard library only) holds the
  tables below and the stat formulas, and writes the SQL for them between the
  markers `-- BEGIN GENERATED CONTENT` and `-- END GENERATED CONTENT` in
  `app/db/seed.sql`.
- The seed stays the single source the game loads. CI runs the generator and
  fails if `seed.sql` changes (the committed seed must match the tables).
- Hand-written seed rows outside the markers (constants, map styles, races,
  orders, AI profiles) stay as they are; placeholder units, buildings and
  techs they contain are removed in favour of the generated ones, keeping
  their keys where a generated item is the same thing (`unit.citizen`,
  `bld.city`, `bld.farm`, `bld.library`, `bld.temple`, `bld.barracks`,
  `bld.spaceport`, `unit.priest`, `unit.medic`, `unit.spearman`,
  `unit.merchant`, `unit.repair_drone`, `unit.survey_ship`,
  `tech.religion`, the age techs).

## 2. Ages and advancement

| # | Age | Key | Map scale |
| --- | --- | --- | --- |
| 0 | Ancient | `age.ancient` | planetary |
| 1 | Classical | `age.classical` | planetary |
| 2 | Medieval | `age.medieval` | planetary |
| 3 | Discovery (called Gunpowder until task 155) | `age.gunpowder` | planetary |
| 4 | Enlightenment | `age.enlightenment` | planetary |
| 5 | Industrial | `age.industrial` | planetary |
| 6 | Modern | `age.modern` | planetary |
| 7 | Freedom (called Information until task 146) | `age.information` | planetary |
| 8 | Automation | `age.automation` | planetary |
| 9 | Fusion | `age.fusion` | interplanetary (the home system: transports and colonies, task 155; frigates until task 214) |
| 10 | Spacefaring (called Starfaring until task 155) | `age.starfaring` | interplanetary |
| 11 | Starfaring (called Expansion until task 155) | `age.expansion` | interstellar (jumps) |
| 12 | Abundance | `age.abundance` | interstellar |
| 13 | Galactic War (called Galactic Empires until task 164) | `age.galactic` | interstellar |
| 14 | Galactic Federation (task 164; the last age) | `age.federation` | interstellar |

**The Library** researches four tracks of 14 levels each (one for every age after the first),
and the age advances.

- Track level *L* (1–14) requires age *L − 1* and level *L − 1* of the same track.
- Advancing from age *k* to *k + 1* (`tech.age.<next>`) requires age *k* and all
  four track techs of level *k + 1* (Military, Civic, Commerce, Science), one
  prerequisite group each. In the Ancient age a player researches the four
  level-1 techs, then advances to Classical.
- The Library palette is a grid: one row per age, the age advance in the first
  column and Military, Civic, Commerce, Science in the next four; three ages
  per page. Projects (Continental Union, Unification) are on their own page.
- Age techs cost food and knowledge (from Classical), growing with the age. The
  advances into Abundance (12) and later cost nothing until task 216 (owner,
  2026-12-06: "the age advances 12–14 should cost too"); now they continue the
  curve at about ×1.65 an age (`LATE_ADVANCE_PRICE_PCT`, a share of the usual price, not
  of the time): Abundance 80 100, Galactic War 130 150, Galactic Federation 218 050 food
  and as much knowledge. The Abundance modifier halves every price since task 214
  (`cost.all` × 50 %; it made every cost zero before), so the last two are paid at
  65 075 and 109 025.
- The last two advances give a strong lasting bonus (task 216, owner: "what's the
  motivation to advance?"), modifier rows on the advances, shown in their tooltips:
  **Age of Galactic War** +25 % to all income (`income.<resource>` × 125 for every base
  resource and the `commerce_cap` with it, one more `INCOME_STEP_PCT` step);
  **Galactic Federation** research a quarter faster (`research_time` × 80, over every
  other research bonus) and every unit's armour +2 (`armor` add 2 on the tags `military`
  and `civilian`, which every unit but the orbiters carries; buildings unchanged).
  The Age of Abundance keeps its half price and nothing more.

| Track | Effect per level (modifier rows on the track tech) | Also unlocks |
| --- | --- | --- |
| Military | `pop_cap` +25 | military buildings (section 4) |
| Civic | `city_limit` +1; city `border_radius` and `economic_radius` ×1.06 (`mul` 106; levels compound, 14 levels ≈ ×2.26) | Temple, Fort |
| Commerce | `commerce_cap` +40; `caravan_limit` +1 | Market, Dock |
| Science | `research_time` −4 %; the first level reveals the University | University, enhancers |

Track tech names (level 1 → 14) are listed in the generator; examples:
Military — Militia, Drill, Standing Army, Conscription, Professional Army,
Combined Arms, Mechanised Warfare, Network Warfare, Autonomous Command,
Orbital Doctrine, Fleet Doctrine, Grand Strategy, Total Defence, Collective Security. Civic —
Chiefdom, City State, Kingdom, Charter, Constitution, Nation State,
Federation, Information Society, Planned Society, Continental Union*,
Interplanetary Law, Commonwealth, Galactic Charter, Federal Compact (*the existing
`tech.continental_union` stays a separate project tech). Commerce — Barter,
Coinage, Trade Routes, Banking, Joint Stock, Industry, Mass Production,
Globalisation, Automated Logistics, Fusion Economy, Trade Lanes,
Post-scarcity Markets, Galactic Exchange, Common Market. Science — Writing, Mathematics,
Astronomy, Optics, Natural Philosophy, Electricity, Electronics, Computing,
Machine Learning, Fusion Power, Spacetime Theory, Matter Synthesis,
Unified Theory, Cosmic Engineering.

## 3. Resources

| Resource | From age | Gathered at | By |
| --- | --- | --- | --- |
| Food | 0 | Farm (one worker each, at most 5 per city) | Citizen |
| Timber | 0 | Woodcutter's Camp (slots from nearby forest) | Citizen |
| Wealth | 0 | Temple (relics carried by priests), Market (merchants and caravans on trade routes) | Priest, Merchant, Caravan |
| Metal | 1 | Mine (slots from nearby mountains) | Citizen |
| Knowledge | 1 | University (7 scholar slots, one per city) | Scholar |
| Oil | 5 | Oil Well (on oil deposits) | Citizen |
| Energy | 7 | Nuclear Reactor (age 7, task 214), Fusion Plant (age 9); no workers, fixed income | — |

Priests carry one relic at a time to the nearest completed own temple with room
(up to five relics). Each kept relic produces 20 wealth per income period,
subject to wealth income modifiers and the commerce cap. Lost carriers and
destroyed temples drop their relics; captured temples keep them for their new owner.
Merchants and caravans travel between completed own or allied cities at least
20 tiles apart, paying wealth on each arrival in proportion to route length
(per 10 tiles: merchants 3, caravans 6/9/12/15). Deliveries use income modifiers
and bypass the commerce cap; allied partners receive the same delivery.
Caravans unlock with Coinage and the Classical Age; their Market upgrades are
Freight Wagons (age 4), Lorries (age 6) and Cargo Drones (age 8).

**Route limit and automatic routes (task 223, owner 2026-12-06).** A player may run two trade
routes per own completed city (`player.caravan_limit.per_city`; automated colonies and cities
being built, struck down or assimilated do not count) plus one per Commerce level (the
`caravan_limit` modifiers). Losing a city lowers the limit: the routes above it end at the next
city they reach, the newest first (a route ends when at least the limit's number of the
player's routes were ordered before it). A trader (by `et_trader.runs_routes`: merchants,
caravans and their upgrades, space freighters) with no route takes one by itself: when it is
trained, and, every `trade.auto_route_ticks` (40, two seconds), whenever it stands idle with a
slot free (its route ended because the partner city was lost, war was declared or the limit
fell; or it waited for a slot). It runs from its home city (the own completed city nearest
the trader) to the nearest city a `trade` order would accept by the route's length: a
completed own or allied city at least `trade.min_route` away that a walker can reach over the
ground, for a freighter one on another planet (another star system with Interstellar Trade);
a city it found no way to (`no_path`) is passed over for `trade.auto_route_retry_ticks` (1 200).
Ties go to the city with the fewest routes running to it, then the lower id. A player's own
`trade` order overrides the choice; **Stop** switches the automatic route off for that trader
until it is given a route again, and a trader told to hold its ground (`stand_ground`) takes
none either. The HUD shows the routes in use against the limit: "Trade routes 6 / 10 (2 per
city)" on the train button of a trader, on the Commerce research and on the card of a trader
without a route (with why it has none: stopped, every route in use, or looking for the nearest
city), and "trade routes 6 / 10" after the route on the card of a trader running one.


From the Automation age, research at each gather site converts it into an
automated version (`upgrade_type`) that produces its income without workers
(`self_income`), freeing citizens.

**Map change:** oil deposits are a new terrain `ter.oil` (land, buildable only
by oil wells, does not block sight) placed by `map_style_feature` rows on
planets (`coverage_pct` 1). The flat generator places it as clumps.

## 4. Buildings

Placement and limits use the existing rules (city radius, own territory,
per-city limits). Page = command-palette page.

| Building | Page | Age | Also needs | Produces / researches |
| --- | --- | --- | --- | --- |
| City | economic | 0 | — | Citizen; (later) Worker Drone |
| Farm | economic | 0 | — | food site |
| Woodcutter's Camp | economic | 0 | — | timber site |
| Library | economic | 0 | — | the four tracks, age advances, projects |
| Market | economic | 0 | Commerce 1 | Merchant |
| Granary | economic | 1 | Science 1 | food upgrades |
| Lumber Mill | economic | 1 | Science 1 | timber and construction upgrades |
| Mine | economic | 1 | — | metal site |
| University | economic | 1 | Science 1 | Scholar; knowledge upgrades |
| Temple | economic | 1 | Civic 1 | Priest; faith upgrades |
| Smelter | economic | 2 | Science 2 | metal upgrades |
| Oil Well | economic | 5 | — | oil site |
| Refinery | economic | 5 | Science 5 | oil upgrades |
| Nuclear Reactor | economic | 7 | Science 8 | energy (fixed income, 32 a period); becomes the Fusion Plant when its owner reaches age 9 (task 146; from age 7 since task 214) |
| Fusion Plant | economic | 9 | Science 9 | energy (fixed income, 40 a period) |
| Barracks | military | 0 | Military 1 | foot units |
| Tower | military | 1 | Military 1 | defends; attack upgrades (task 227; attrition upgrades before) (classical since task 71: no siege answers it in the first age) |
| Dock | military | 0 | Commerce 1, next to sea | ships |
| Stable | military | 1 | Military 1 | mounted units |
| Siege Workshop | military | 1 | Military 2 | siege, supply wagons |
| Fort | military | 2 | Civic 2 | extends borders; fortification upgrades |
| Factory | military | 5 | Military 5 | replaces the Siege Workshop's line (vehicles, artillery, drones) |
| Vehicle Plant | military | 5 | Military 5 | replaces the Stable's line (armour) |
| Airfield | military | 5 | Military 6 | aircraft |
| Spaceport | military | 7 (task 130; its look and stats of age 10) | — | from age 7 Satellites, Space Probes and the Orbital Survey; starships from age 10 |
| Ground Battery | military | 10 | — | fires on enemy ships and craft in the orbit above (14 tiles to their ground point) |
| Palisade, Palisade Gate | fortification | 0 | Military 1 | a line of one-tile segments with three-tile gates (tasks 147, 147b), turned along the line; becomes the Stone Wall at age 1 |
| Stone Wall, Wall Gate | fortification | 1–4 | — | the same, stronger each age; becomes the Defensive Line at age 5 |
| Defensive Line, Checkpoint | fortification | 5–9 | — | trench, wire and tank traps; stronger each age; becomes the Shield Emitter at age 10 |
| Shield Emitter, Shield Gate | fortification | 10–14 | — | an emitter every third tile with an energy field between (task 156) that blocks every walker while the emitters' energy upkeep is paid; stronger each age |
| Minefield | fortification | 5 | — | one hidden mine a tile, spent on the first enemy over it (Mine Detectors at the barracks find them) |

City growth. Each Civic level multiplies the city's `border_radius` and
`economic_radius` stats by 1.06 (the `mul` operation compounds). Buildings also
widen a city: its economic radius is the stat value plus
`city.radius_per_building` (400 milli-tiles) for every completed own building
(not cities, not sites) whose centre lies inside the radius before this bonus,
capped at `city.radius_from_buildings_max` (8000). It is recomputed when a
building completes, is destroyed or captured, and when a modifier changes. The
national border is not changed by buildings. Military buildings and the
spaceport use `in_own_territory`, so they may stand outside every city's
economic radius; civil buildings use `in_city_radius`.

Building upgrades along the ages (research at the building, `upgrade_type`):
Tower → Bastion (4) → Bunker (6) → Defence Turret (8); Fort → Star Fort (4) →
Fortress (6) → Citadel (9). The Stable keeps training its old line until a
Vehicle Plant exists; the Vehicle Plant trains the armour line from age 5.

Nuclear Reactor → Fusion Plant (task 146) needs no research at the building: the advance to
the Fusion age carries the `upgrade_type` effect, so every reactor of the player, finished or
being built, becomes a fusion plant when it reaches age 9 (keeping its hit-point percentage).
From then on the reactor leaves the build menu (it is superseded) and fusion plants are built
directly. Since task 214 (owner, issue #217: the reactor was skipped, it lived one age at most)
it comes in the Freedom age (owner, 2026-12-06) behind that age's science research (Computing,
Science 8), so it stands through the Freedom and Automation ages. It costs 155 timber and 75
metal, takes 325 ticks (a building of age 7), has 2,550 hit points and yields 32 energy a period,
below the
Fusion Plant (200 and 100, 375 ticks, 3,420 hit points, 40 energy). It has no upkeep (only
field emitters and, since task 215, the space centre have one). Until task 215 nothing spent
energy before the Fusion age (the Deep Space Tracking Station and the starships).

Since task 215 the **Space Centre** spends it from the Freedom age: one per player, behind
Computing (Science 8) like the reactor, 400 metal and 300 wealth, 10 energy every 600 ticks while
it works. It launches four satellites, each paid in metal and energy: the observation satellite
(lifts the fog along an inclined path round the home planet for 6 000 ticks, then decays), the
communication satellite (research 3 % faster and wealth income 3 % higher each, three count),
the navigation satellite (speed 3 % and accuracy 5 % for what is on the planet below, two count)
and the deep space probe (one a player: tours the home system, finds its bodies and what they
hold, and shortens the advance to the Spacefaring age by 15 %). Ground weapons never reach them.

## 5. Units

Each **line** is an upgrade chain (`upgrades_from_id`). At any time a player
trains only the **newest unlocked** step of each line (older steps are
obsolete — section 7). A step after the first is unlocked by researching its
upgrade tech at the producing building (`tech.up.<unit>`), which also
converts existing units of the previous step (`upgrade_type`), keeping their
hit-point percentage. The first step of each line needs only its age and building.

| Line | Building | Steps (age) |
| --- | --- | --- |
| Line infantry | Barracks | Spearmen (0), Hoplites (1), Pikemen (2), Musketeers (3), Fusiliers (4), Riflemen (5), Infantry (6), Assault Infantry (7), Combat Robots (8), Exo-Troopers (9), Marines (10), Shock Marines (12) |
| Ranged foot | Barracks | Slingers (0), Archers (1), Crossbowmen (2), Arquebusiers (3), Light Infantry (4), Machine Gunners (5), Heavy Machine Gunners (6), Gun Drones (7), Pulse Gunners (9), Beam Troopers (11) |
| Anti-armour | Barracks | Anti-Tank Riflemen (5), Bazooka Teams (6), Missile Teams (7), Railgun Teams (9) |
| Scout | Barracks | Scouts (0), Rangers (4), Recon Drones (7) |
| Medic | Barracks | Medics (5) |
| Drone operator | Barracks | Drone Operators (7): one soldier and a grid of 16 kamikaze drones (tasks 120, 128) that strike up to 32 tiles away, about a city across (task 227) |
| Light mounted | Stable → Vehicle Plant | Horsemen (1), Light Cavalry (2), Hussars (3), Dragoons (4), Armoured Cars (5), Scout Cars (6), Hovercraft (8), Grav Skimmers (10) |
| Heavy mounted | Stable → Vehicle Plant | Cataphracts (1), Knights (2), Cuirassiers (3), Lancers (4), Light Tanks (5), Tanks (6), Main Battle Tanks (7), Robot Tanks (8), Fusion Tanks (9), Grav Tanks (11) |
| Siege | Siege Workshop → Factory | Catapults (1), Trebuchets (2), Bombards (3), Cannons (4), Field Guns (5), Howitzers (6), Rocket Artillery (7), Railgun Batteries (9) |
| Anti-air | Factory | Flak Guns (6), Missile Launchers (7), Laser Batteries (9) |
| Supply | Siege Workshop → Factory | Supply Wagons (2), Supply Trucks (5): repair vehicles (`mechanical`) within 3 tiles, 4 hp a second (wagons) and 8 (trucks), task 140 |
| Repair | Factory | Repair Drones (7) |
| Warships | Dock | Triremes (1), War Galleys (2), Carracks (3), Frigates (4), Ironclads (5), Destroyers (6), Missile Cruisers (7), Drone Cruisers (8), Hover Frigates (9) |
| Sea transport | Dock | Cogs (2), Fluyts (3), Troopships (5), Landing Ships (6): unarmed, carry 10, 15, 20 and 25 population of land units (tag `sea_passenger`) across water; each replaces the one before by an upgrade at the dock (task 167) |
| Fighters | Airfield | Biplanes (5), Fighters (6), Jet Fighters (7), Drone Fighters (8), Interceptors (9) |
| Bombers | Airfield | Bombers (6), Strategic Bombers (7), Drone Bombers (8) |
| Rotorcraft | Airfield | Attack Helicopters (6), Gunship Helicopters (7), Hover Gunships (8) |
| Starships | Spaceport | task 214 (owner: survey ships first, then corvettes, then frigates): Survey Ship (10), Corvettes (10, after Fleet Doctrine, `tech.military.11`), Space Frigates (11), Space Cruisers (11, after Grand Strategy, `tech.military.12`), Battleships (12) |
| Transport | Spaceport | Transport Ships (9; stats and look of 10, task 155): unarmed, carries 20 population; every other starship carries 1 (10) or 2 (11+) |
| Orbital watch | Spaceport | Satellites (7; 10 until task 130): 96 tiles of sight from the orbit above the spaceport; armed since task 134 against what orbits their planet within 80 tiles (20 kinetic a second: a probe falls in under four seconds, two satellites destroy each other in seven, a starship's armour stops most of it); Space Probes (7, task 130): unarmed, 40 tiles of sight, 8 tiles a second, sweeps the planet on a patrol. Both bound to their planet's orbit |
| Orbital craft | Airfield | Orbital Fighters (11), Orbital Bombers (11; 10 until task 214, now with the frigate that answers them): climb from the air to their planet's orbit by themselves and come back down; leave the planet only aboard a carrier |
| Carrier | Spaceport | Carriers (11; 10 until task 214): carries 10 orbital craft and launches them into the orbit it holds |
| Civilian | City | Citizens (0), Worker Drones (8) |
| Militia | called up from workers (task 141) | Levies (0, 1, 2), Militia (3, 4), Home Guard (5, 6, 7), Civil Defence (8, 9), Planetary Guard (10, 12) |
| Scholar | University | Scholars (1) |
| Merchant | Market | Merchants (0) |
| Priest | Temple | Priests (1) |

**Support units (task 140).** Who heals whom is data: `et_healer.target_tag_id`. Medics
(8 hp a second, 3 tiles, one energy a hit point) and priests (4 hp a second, 5 tiles) heal every
`biological` unit of their side and of allies: soldiers, citizens and other civilians. Repair
drones (8 hp a second) and supply wagons and trucks (4 and 8) mend `mechanical` units: siege
engines, vehicles, aircraft, ships within reach, and each other. A healer never heals itself
or an enemy, and heals on its own only while it stands without orders. Medics, supply carts
and repair drones are selected with the army (a box or a double click on soldiers); citizens,
other workers and priests stay out of it. Citizens and worker drones mend damaged own buildings
for nothing, at a quarter of their building pace, and an idle one goes by itself to the
nearest unfinished own site (then a damaged own building) within 40 tiles.

**Militia (task 141).** Owner, 2026-11-23: citizens are called up as militia and stood down
again, free, in any age, near an own city. Citizens and worker drones (`et_call_up`) are called
up at once and for nothing while they stand inside their own borders (order `call_up`, F on
the Order tab of their command card); militia stand down into the newest worker step the same way (`stand_down`,
R). Health keeps its share; orders are cleared; the unit keeps its place. A militia fights,
gathers and builds nothing, goes with the army in a box selection, and the advance to an age
re-arms the militia standing. One step per step of the line infantry, with that step's weapon at
60 % of its damage and 60 % of its hit points, no armour and no plate, the citizen's pace (1300)
and population (1); reload 30 ticks (a citizen: 2 melee every 40 ticks, 40 hit points, armour 0):

| Age | Militia | Hit points | Damage | Reach | Its age's infantry (hp, damage, armour 2, plate from 1) |
| --- | --- | --- | --- | --- | --- |
| 0 | Levies | 60 | 5 melee | — | Spearmen 100, 9 (flesh) |
| 1 | Levies | 69 | 6 melee | — | Hoplites 115, 10 |
| 2 | Levies | 78 | 6 melee | — | Pikemen 130, 11 |
| 3 | Militia | 87 | 7 bullet | 5 | Musketeers 145, 13 |
| 4 | Militia | 96 | 8 bullet | 5 | Fusiliers 160, 14 |
| 5 | Home Guard | 105 | 9 bullet | 5 | Riflemen 175, 15 |
| 6 | Home Guard | 114 | 10 bullet | 5 | Infantry 190, 17 |
| 7 | Home Guard | 123 | 10 bullet | 5 | Assault Infantry 205, 18 |
| 8 | Civil Defence | 132 | 11 bullet | 5 | Combat Robots 220, 19 |
| 9 | Civil Defence | 141 | 12 bullet | 5 | Exo-Troopers 235, 21 |
| 10, 11 | Planetary Guard | 150 | 13 energy | 5 | Marines 250, 22 |
| 12, 13 | Planetary Guard | 168 | 15 energy | 5 | Shock Marines 280, 25 |

Five militia beat five citizens and lose to five infantry of their age (tested in the ancient
and industrial ages, `rom-sim` `militia_tests`). The militia is free, so it has no place in the
fight matrix, which compares types at equal price.

Submarines, generals, spies and colony ships are left out until the
simulation supports stealth, auras and their own mechanics; adding them later
is data plus that mechanic. Boarding and landing came with task 54 (ground
units ride starships; workers landed on a planet found its colony).

## 6. Other research

| Building | Techs (age) | Effect |
| --- | --- | --- |
| Granary | Agriculture (1), Crop Rotation (3), Food Processing (5); task 214: Mechanised Farming (6), Hydroponics (8), Vertical Farming (9), Food Synthesis (10) | `income.food` +10 / +15 / +20 %; +20 / +25 / +30 / +40 % |
| Lumber Mill | Carpentry (1), Architecture (3), Engineering (5) | `income.timber` +10/15/20 %; `build_time` −5/10/15 % for buildings |
| Smelter | Metallurgy (2), Steel (4), Alloys (6) | `income.metal` +10/15/20 % |
| Refinery | Cracking (5), Petrochemistry (7) | `income.oil` +15/+25 % |
| University | Literacy (2), Printing (3), Scientific Method (4), Research Institutes (6), Supercomputers (8) | scholar knowledge +20 % each |
| Temple | Religion (1), Theology (3), Philosophy (5) | temple `border_radius` +2000; city `hp` +25 % |
| Tower | Militia Training (1), Allegiance (2), Patriotism (5), Nationalism (7) | `attack` +10 % each for every `tower`-tagged building (tower, bastion, bunker, defence turret); task 227, was `attrition_dealt` +25 % each |
| Fort | Fortification (2), Bombardment (4), Strategic Reserves (6) | fort `border_radius` +3000; fort `range` +1 tile |
| Spaceport | Orbital Survey (7, needs a Satellite), Deep Space Survey (10), Long-range Imaging (11) | task 130: every building of the home planet; the planet, then the city, of each capital whose system is known (`database.md`, "Capitals revealed by research") |
| Deep Space Tracking Station | Total Network (13) | task 130: every capital, city, planet and system |
| Library | Unification (10, exists) | task 130 adds: the capital system of each player met |
| each gather site | Automation (8) | converts the site to its automated version |
| City | Missile Shield (7), Laser Shield (8), Energy Shield (9) | task 157: every city and fort of their lines shoots down explosive projectiles thrown at what it covers (`intercept.explosive` 35 %, then 55 %), then bullets and kinetic shells too (35 %, 30 %); the Energy Shield adds a pool of half its hit points that takes damage first and recharges from energy (`database.md`, "City and fort shields") |

## 7. Simulation and interface rules this content needs

1. **Obsolete steps.** An entity type is obsolete for a player when a type
   whose `upgrades_from_id` is it is unlocked for that player. Training an
   obsolete type is rejected (`SimError::Obsolete`); the palette hides it.
2. **Palette shows what can be done next.** Library: the full research grid,
   laid out by `production.ui_page`, `ui_row` and `ui_col` (a row per age: the
   age advance, then Military, Civic, Commerce, Science; three ages per page).
   Researched techs stay visible with the gold check badge; the age advance is
   greyscale (locked) until its row is done; locked items show the missing
   prerequisite in the help line. The Library opens on the page holding the
   player's next age advance. Other producers show only the next step of what
   they research, and hide researched non-repeatable techs.
3. **Reachability check** (rules validation): starting from the Ancient age
   with a City and Citizens, every unit, building and tech is reachable by
   prerequisites and production. Unreachable items are reported.
4. **Playthrough check** (`rom playthrough`): a deterministic headless bot
   that, using only orders, builds each building type once it is available,
   researches toward the next age, and trains one unit of each newly unlocked
   type, must reach the last age (the Galactic Federation since task 164) on a flat map with generous
   starting resources. It prints the tick at which each age is reached.

## 8. Stat formulas (first pass)

Let *a* be the unit's age and *f(a) = 1 + 0.15 a*.

| Archetype | HP | Attack | Range (tiles) | Speed (milli-tiles/s) | Damage class | Armour class | Cost |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Line infantry | 100 f | 9 f | melee until 2, then 5 | 1250 | melee → bullet from 3 → energy from 10 | flesh / plate from 1 | 40 food + 20 timber, ×f, metal from 2 |
| Ranged foot | 70 f | 7 f | 5 → 7 | 1200 | pierce → bullet from 3 → energy from 9 | flesh | 30 food + 30 timber ×f |
| Anti-armour | 70 f | 14 f vs vehicle | 6 | 1100 | explosive | flesh | 40 food + 40 metal ×f |
| Mounted / armour | 160 f | 12 f | melee → 4 from 5 | 2200 → 1600 from 5 | melee → bullet → explosive from 5 | plate → vehicle from 5 | 60 food + 40 metal ×f, oil from 5 |
| Siege | 120 f | 30 f | 10 → 16, nothing within 3 (task 71) | 800 | explosive | vehicle (task 71; was structure) | 60 timber + 60 metal ×f |
| Warships | 300 f | 18 f | 7 | 1800 | pierce → explosive from 3 | hull | 80 timber + 40 metal ×f |
| Aircraft | 150 f | 20 f | 5 | 4000 | bullet / explosive | vehicle | 80 metal + 40 oil ×f |
| Starships | 400 f | 30 f | 8 | 3000 | energy | shield | 200 metal + 100 energy ×f |

Build time 150–500 ticks growing with the age; ramp +2 % of base per unit.
Upgrade techs cost twice the unit's cost and take twice its build time.
Buildings: HP 400–3000 by kind, ×(1 + 0.1 a); costs 50–300 timber (plus metal
from age 2) by kind. Track techs cost `100 × (L + 1)` of two resources;
age techs `250 × (k + 1)` food and knowledge.

**Prices rise by age (task 209).** Every cost above, and every hand-written one, is then
multiplied by the price factor of an age (`PRICE_PCT` in the generator), rounded to a multiple
of 5 (of 10 from 1 000): a unit's (and its ramp) by the age it first appears in, a technology's
by the age it needs. Buildings keep their prices.

| Age | 0–1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 and later |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Factor | 1 | 1.2 | 1.4 | 1.7 | 2 | 2.4 | 3 | 3.6 | 4.4 | 10 |

Income follows: each age advance from the Medieval Age to the Spacefaring Age multiplies the
income of every base resource and the commerce cap (`INCOME_STEP_PCT`; see
`docs/database.md`, "Prices rise by age").

**Library research climbs more steeply (task 214).** The library's researches (track levels,
age advances, its projects and the Ascension) pay the factor to the power 1.25
(`RESEARCH_PRICE_PCT`, rounded to 5 %); every other research keeps the factor above.

| Age | 0–1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 and later |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Library factor | 1 | 1.25 | 1.5 | 1.95 | 2.4 | 3 | 3.95 | 4.95 | 6.35 | 17.8 |

**Food keeps pace (task 214).** Food has the granary's four later researches (section 6) and
a food step at the advances into the Modern, Freedom, Automation, Fusion and Spacefaring ages
(×1.10, 1.10, 1.15, 1.15, 1.20 on food income and the commerce cap, `FOOD_STEP_PCT`), on top of
every resource's step.

These are deliberately simple so that balance can be tuned in one place —
the generator — after playing.

## Capital succession and moving the capital (task 221)

Owner, 2026-12-06: conquest is the default elimination; a lost capital passes on; a player may
move the capital. Rows in `generate.py` (`capital_succession`), read by `rom-sim/src/succession.rs`.

- **Elimination.** The setup option `elimination` defaults to `conquest`: a player is defeated
  when it has no city and no unit left (the rule did not change, only the default). Capital hold
  (an enemy holds the capital for the hold time) and sudden death (an enemy takes it) are
  unchanged and stay as setup choices.
- **Succession.** When a capital is lost (taken by another player under conquest, or destroyed
  under any rule), the player's largest complete city becomes the capital at once: the most own
  buildings in the city (the city and every own complete building placed in its area; the game
  has no city population, so its buildings stand for it), then the oldest (lower id), on any
  planet. Automated colonies are not cities and never take it. A captured capital is the
  capturer's ordinary city. A player with no capital (all its cities were lost, then it founds
  or takes one) makes the first complete city it owns its capital.
- **Penalty.** Losing a capital puts `abl.capital_lost` ("Capital lost", tag `capital_loss`) in
  force on the player for 6 000 ticks (5 game minutes): income of every resource −20 % and
  `research_time` +25 % (research 20 % slower). Rows: `modifier` with `duration_ticks` 6 000.
  Losing a second capital while the first penalty runs extends it to 5 minutes from the second
  loss; the two do not add up.
- **Make capital.** The order `move_capital` on an own complete city that is not the capital
  costs 300 wealth and 150 knowledge (game constants `capital.move_wealth`,
  `capital.move_knowledge`) × the player stat `capital_move_price` (percent; each age's row
  gives the task 209 factor: 100 % up to the Classical age, 240 % in the Modern age, 1 000 % in
  the last), paid at once. The old capital stays the capital for `capital.move_ticks` = 3 600
  ticks (3 game minutes); then the city becomes the capital. The move is cancelled (the price is
  not returned) when either city is lost first. The next move may be ordered
  `capital.move_cooldown_ticks` = 24 000 ticks (20 game minutes) after the move completes.
