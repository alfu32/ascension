-- Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
-- Rise of Man — game database schema (SQLite 3.37+, STRICT tables)
--
-- Two halves:
--   PART A  "rules"  — static definitions shipped with the game (what CAN exist).
--   PART B  "state"  — one match / save game (what DOES exist right now).
--
-- The simulation never queries SQL during a tick. At match start the rules are
-- loaded into flat in-memory arrays indexed by def.id; state tables are the
-- save-game / replay-seed format and the authoring/debugging view.
--
-- Conventions
--   * time        : integer simulation ticks. The step is FIXED at 20 ticks per game
--                   second; game speed only changes how many ticks run per real second
--   * distance    : integer milli-tiles (1 tile = 1000). Tile = one terrain cell.
--   * percentages : integer, 100 = 100 %
--   * amounts     : integer resource units (no hidden x10 factor)
--   * every definable thing has ONE row in `def`; subtype tables share its id
--   * booleans    : INTEGER 0/1
--   * no behaviour is keyed on a def's name in code: behaviour comes from
--     component rows, tags and modifiers only

PRAGMA foreign_keys = ON;

-- ════════════════════════════════════════════════════════════════════════════
-- PART A — RULES
-- ════════════════════════════════════════════════════════════════════════════

CREATE TABLE schema_meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
) STRICT;

-- Global tunables (tick rate, respond ranges, flank bonus, refund rate …).
CREATE TABLE game_constant (
  key   TEXT PRIMARY KEY,
  value INTEGER NOT NULL,   -- integers only; express fractions as percentages or milli-units
  unit  TEXT NOT NULL DEFAULT '',
  note  TEXT NOT NULL DEFAULT ''
) STRICT;

-- ── A1. Catalogue supertable ────────────────────────────────────────────────
-- Costs, prerequisites, tags, modifiers, availability and texts all point here,
-- so they work the same for units, buildings, techs, abilities, resources …
CREATE TABLE def (
  id    INTEGER PRIMARY KEY,
  kind  TEXT NOT NULL CHECK (kind IN (
          'age','faction','resource','terrain','entity_type','tech','ability',
          'formation','stance','material','mesh','map_style','victory','brush')),
  key   TEXT NOT NULL UNIQUE,          -- stable id used by data files & saves, e.g. 'unit.citizen'
  name  TEXT NOT NULL,                 -- default (English) display name
  descr TEXT NOT NULL DEFAULT '',
  icon  TEXT NOT NULL DEFAULT '',      -- icon atlas key
  sort  INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX def_kind ON def(kind);

CREATE TABLE def_text (                -- localisation overrides
  def_id INTEGER NOT NULL REFERENCES def(id) ON DELETE CASCADE,
  locale TEXT NOT NULL,
  field  TEXT NOT NULL CHECK (field IN ('name','descr')),
  value  TEXT NOT NULL,
  PRIMARY KEY (def_id, locale, field)
) STRICT, WITHOUT ROWID;

-- Tags replace letter-flag masks. Modifiers, weapons, healers, transports and
-- AI target things by tag ('infantry','mounted','mechanical','biological',
-- 'civilian','siege','ship','aircraft','drone','city','wonder', …).
CREATE TABLE tag (
  id       INTEGER PRIMARY KEY,
  key      TEXT NOT NULL UNIQUE,
  category TEXT NOT NULL DEFAULT ''
) STRICT;

CREATE TABLE def_tag (
  def_id INTEGER NOT NULL REFERENCES def(id) ON DELETE CASCADE,
  tag_id INTEGER NOT NULL REFERENCES tag(id),
  PRIMARY KEY (def_id, tag_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX def_tag_by_tag ON def_tag(tag_id);

-- ── A2. World model: layers, tiers, terrain, body kinds ─────────────────────
-- The universe is a star map of star systems joined by routes; each system has
-- a star, habitable planets (cube-sphere surfaces where cities stand and ground
-- battles happen) and resource bodies (small objects claimed by presence).
-- See app/docs/world-model.md.
-- A layer is a movement medium. Sea and space follow the same rules (ports,
-- vessels, transports, trade lanes) but are different layers.
CREATE TABLE layer (
  key  TEXT PRIMARY KEY,               -- ground | fluid | subfluid | air | orbit | space
  note TEXT NOT NULL DEFAULT ''
) STRICT, WITHOUT ROWID;

-- What a body in a star system is: its star, a habitable planet (full surface)
-- or a resource body (no surface play; owned while a starship stays beside it).
CREATE TABLE body_kind (
  key  TEXT PRIMARY KEY,               -- star | habitable | resource
  note TEXT NOT NULL DEFAULT ''
) STRICT, WITHOUT ROWID;

-- A tier is how far out a player can see and act. Each age belongs to a tier;
-- a player's view and reach widen when THAT player reaches the tier — players
-- get there one by one, and the first to arrive finds space unclaimed.
CREATE TABLE map_scale (
  key   TEXT PRIMARY KEY,              -- planetary | interplanetary | interstellar | galactic
  name  TEXT NOT NULL,
  rank  INTEGER NOT NULL UNIQUE,       -- 0 = closest
  max_zoom_out INTEGER NOT NULL        -- camera limit, tiles visible across the screen
) STRICT, WITHOUT ROWID;

CREATE TABLE terrain (
  id         INTEGER PRIMARY KEY REFERENCES def(id),
  layer      TEXT NOT NULL REFERENCES layer(key),
  buildable  INTEGER NOT NULL DEFAULT 1,
  blocks_los INTEGER NOT NULL DEFAULT 0,
  defense_pct INTEGER NOT NULL DEFAULT 100,  -- damage taken by units standing here
  material_id INTEGER REFERENCES def(id)
) STRICT;

-- Units sharing a movement class share one pathfinding cost grid.
CREATE TABLE movement_class (
  id   INTEGER PRIMARY KEY,
  key  TEXT NOT NULL UNIQUE,           -- foot, wheeled, tracked, ship, submarine, aircraft, hover, starship …
  flies INTEGER NOT NULL DEFAULT 0     -- ignores terrain collision; uses air/orbit layer
) STRICT;

CREATE TABLE movement_class_terrain (  -- no row = impassable
  movement_class_id INTEGER NOT NULL REFERENCES movement_class(id),
  terrain_id        INTEGER NOT NULL REFERENCES terrain(id),
  speed_pct         INTEGER NOT NULL DEFAULT 100,
  PRIMARY KEY (movement_class_id, terrain_id)
) STRICT, WITHOUT ROWID;

-- ── A3. Timeline ────────────────────────────────────────────────────────────
CREATE TABLE age (
  id        INTEGER PRIMARY KEY REFERENCES def(id),
  ordinal   INTEGER NOT NULL UNIQUE,   -- 0 = first age
  era       TEXT NOT NULL CHECK (era IN ('history','near_future','stellar','galactic')),
  map_scale TEXT NOT NULL REFERENCES map_scale(key),  -- tier this age gives its owner
  view_range INTEGER NOT NULL DEFAULT 0 CHECK (view_range >= 0),  -- largest ground half-width the camera may show, milli-tiles; 0 = whole globe
  free_colonisation INTEGER NOT NULL DEFAULT 0 CHECK (free_colonisation IN (0,1)),  -- 1: from this age a city may be founded anywhere not inside another player's territory
  construction TEXT NOT NULL DEFAULT 'frame'
    CHECK (construction IN ('frame','scaffold','crane','printer'))  -- how a building site of a player in this age looks (task 243; drawing only)
) STRICT;

-- ── A4. Factions (nations → races) ──────────────────────────────────────────
CREATE TABLE faction (
  id        INTEGER PRIMARY KEY REFERENCES def(id),
  kind      TEXT NOT NULL CHECK (kind IN ('nation','bloc','race','npc')),
  parent_id INTEGER REFERENCES faction(id),         -- nation → continental bloc → race
  playable  INTEGER NOT NULL DEFAULT 1,
  first_age_id INTEGER REFERENCES age(id),          -- selectable from this age
  last_age_id  INTEGER REFERENCES age(id)           -- nations stop existing after unification
) STRICT;

-- A player picks a RACE before the match and keeps it. Inside the human race
-- the identity ladder is nation → continental bloc (forced, after the
-- contemporary ages) → united humanity (forced, on reaching space). Other
-- races have their own ladder or none. Races start on separate home worlds,
-- develop equivalent technology, and meet only once they reach space. A faction is an identity and a
-- roster, not a side: several players may share one faction and still be at war.
CREATE TABLE faction_transition (
  from_faction_id INTEGER NOT NULL REFERENCES faction(id),
  to_faction_id   INTEGER NOT NULL REFERENCES faction(id),
  trigger_tech_id INTEGER NOT NULL REFERENCES def(id),
  forced          INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (from_faction_id, to_faction_id)
) STRICT, WITHOUT ROWID;

-- Task 144: the 'city' pool of a nation names its cities in `seq` order (`rom-sim` `city_names.rs`).
CREATE TABLE faction_name (            -- leader / city / planet name pools
  faction_id INTEGER NOT NULL REFERENCES faction(id),
  kind       TEXT NOT NULL CHECK (kind IN ('leader','city','planet','ship')),
  seq        INTEGER NOT NULL,
  name       TEXT NOT NULL,
  PRIMARY KEY (faction_id, kind, seq)
) STRICT, WITHOUT ROWID;

-- A race may call a shared definition by its own name: the same age, tech,
-- unit or building is "equivalent" across races and only the label (and the
-- look, through entity_visual) differs. Children inherit from the parent faction.
CREATE TABLE faction_alias (
  def_id     INTEGER NOT NULL REFERENCES def(id) ON DELETE CASCADE,
  faction_id INTEGER NOT NULL REFERENCES faction(id),
  name       TEXT NOT NULL,
  descr      TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (def_id, faction_id)
) STRICT, WITHOUT ROWID;

-- Restriction list. No rows for a def = available to every faction.
-- Rows present = available only to listed factions (children inherit from parent).
CREATE TABLE availability (
  def_id     INTEGER NOT NULL REFERENCES def(id) ON DELETE CASCADE,
  faction_id INTEGER NOT NULL REFERENCES faction(id),
  PRIMARY KEY (def_id, faction_id)
) STRICT, WITHOUT ROWID;

-- ── A5. Resources ───────────────────────────────────────────────────────────
CREATE TABLE resource (
  id         INTEGER PRIMARY KEY REFERENCES def(id),
  kind       TEXT NOT NULL CHECK (kind IN ('base','rare')),
  abbrev     TEXT NOT NULL,
  rate_capped INTEGER NOT NULL DEFAULT 1,   -- income limited by the player's commerce cap
  tradeable  INTEGER NOT NULL DEFAULT 1,    -- can be bought/sold at a market (et_market)
  market_base_price INTEGER NOT NULL DEFAULT 100 CHECK (market_base_price > 0),
                                            -- price of one lot (market.lot_size) at rest, in
                                            -- the market's currency, before the spread
  first_age_id INTEGER REFERENCES age(id)   -- unusable before this age; shown on the map from the start (task 202)
) STRICT;

-- A claimed rare resource pays base-resource income; its other bonuses are
-- ordinary rows in `modifier` with source_def_id = the rare resource.
CREATE TABLE resource_yield (
  rare_resource_id INTEGER NOT NULL REFERENCES resource(id),
  base_resource_id INTEGER NOT NULL REFERENCES resource(id),
  amount           INTEGER NOT NULL,        -- per income period
  PRIMARY KEY (rare_resource_id, base_resource_id)
) STRICT, WITHOUT ROWID;

-- ── A6. Combat classes ──────────────────────────────────────────────────────
CREATE TABLE damage_class (id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE) STRICT;
CREATE TABLE armor_class  (id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE) STRICT;

CREATE TABLE damage_matrix (           -- missing row = 100 %
  damage_class_id INTEGER NOT NULL REFERENCES damage_class(id),
  armor_class_id  INTEGER NOT NULL REFERENCES armor_class(id),
  pct             INTEGER NOT NULL,
  PRIMARY KEY (damage_class_id, armor_class_id)
) STRICT, WITHOUT ROWID;

-- ── A7. Entity types and their components ───────────────────────────────────
-- One table for units, buildings, resource nodes, pick-ups and wildlife.
-- What an entity can DO is decided by which et_* component rows it has, so a
-- "flying factory" or a "mobile temple" needs no new code path.
CREATE TABLE entity_type (
  id            INTEGER PRIMARY KEY REFERENCES def(id),
  class         TEXT NOT NULL CHECK (class IN ('unit','building','node','pickup','wildlife')),
  ui_group      TEXT NOT NULL DEFAULT '',     -- economic | military | wonder | foot | mounted | …
  hp            INTEGER NOT NULL DEFAULT 1,
  armor         INTEGER NOT NULL DEFAULT 0,   -- flat reduction per hit (min 1 damage)
  armor_class_id INTEGER REFERENCES armor_class(id),
  los           INTEGER NOT NULL DEFAULT 0,   -- milli-tiles
  pop_cost      INTEGER NOT NULL DEFAULT 0,
  footprint_w   INTEGER NOT NULL DEFAULT 1,   -- tiles (buildings/nodes)
  footprint_h   INTEGER NOT NULL DEFAULT 1,
  radius        INTEGER NOT NULL DEFAULT 250, -- collision radius, milli-tiles (units)
  figures       INTEGER NOT NULL DEFAULT 1,   -- models drawn per unit (3 soldiers = 1 unit)
  build_ticks   INTEGER NOT NULL DEFAULT 0,   -- train / construct time
  ramp_mode     TEXT NOT NULL DEFAULT 'none' CHECK (ramp_mode IN ('none','per_type','per_group')),
  ramp_group    TEXT NOT NULL DEFAULT '',     -- e.g. 'barracks' — shared ramp counter
  limit_scope   TEXT NOT NULL DEFAULT 'none' CHECK (limit_scope IN ('none','per_city','per_player','per_match')),
  limit_count   INTEGER NOT NULL DEFAULT 0,
  upgrades_from_id INTEGER REFERENCES entity_type(id), -- previous step in the upgrade line
  replaces_id   INTEGER REFERENCES entity_type(id),    -- faction-unique substitute for this type
  first_age_id  INTEGER REFERENCES age(id),
  score         INTEGER NOT NULL DEFAULT 0,   -- wonder points / score value
  plunder_pct   INTEGER NOT NULL DEFAULT 0    -- % of cost granted to whoever destroys it
) STRICT;
CREATE INDEX entity_type_class ON entity_type(class);

CREATE TABLE et_movement (             -- "moves"
  entity_type_id    INTEGER PRIMARY KEY REFERENCES entity_type(id),
  movement_class_id INTEGER NOT NULL REFERENCES movement_class(id),
  speed             INTEGER NOT NULL,          -- milli-tiles per second
  turn_rate         INTEGER NOT NULL DEFAULT 360, -- degrees per second
  formation_spacing INTEGER NOT NULL DEFAULT 750,
  packs             INTEGER NOT NULL DEFAULT 0, -- must deploy to fire / pack to move
  pack_ticks        INTEGER NOT NULL DEFAULT 0,
  climb_ticks       INTEGER NOT NULL DEFAULT 0 CHECK (climb_ticks >= 0),
                                       -- orbital craft (task 58): ticks to climb from a planet's
                                       -- surface to its orbit by itself, and to come back down;
                                       -- 0 = cannot. Craft never leave that orbit on their own.
  jump_charge_ticks INTEGER CHECK (jump_charge_ticks >= 0),
                                       -- task 70: ticks a ship charges at its system's edge before
                                       -- a jump along a route (stat `jump_charge`); NULL = the
                                       -- rule default `space.jump_charge_ticks`
  landing_radius    INTEGER CHECK (landing_radius >= 0),
                                       -- task 72: milli-tiles; a landed ship covers the tiles whose
                                       -- centres lie within this radius of the tile it stands on
                                       -- (stat `landing_radius`); NULL = that tile only.
                                       -- An aircraft (task 123) keeps this radius, its drawn
                                       -- model's reach, clear of buildings and other aircraft
  takeoff_ticks     INTEGER NOT NULL DEFAULT 0 CHECK (takeoff_ticks >= 0 AND (takeoff_ticks = 0 OR climb_ticks = 0)),
                                       -- aircraft (task 123): ticks to take off from the ground into
                                       -- the air above its planet, and to land; 0 = never lands
                                       -- (always airborne). Never together with climb_ticks.
  takeoff_run       INTEGER CHECK (takeoff_run >= 0)
                                       -- task 119: milli-tiles an aircraft rolls along its heading
                                       -- while taking off and glides over while landing; NULL = the
                                       -- constant `air.takeoff_run`; 0 = straight up and down
) STRICT;

CREATE TABLE et_weapon (               -- "attacks" (0..n per type)
  id             INTEGER PRIMARY KEY,
  entity_type_id INTEGER NOT NULL REFERENCES entity_type(id),
  slot           INTEGER NOT NULL DEFAULT 0,
  damage         INTEGER NOT NULL,
  damage_class_id INTEGER NOT NULL REFERENCES damage_class(id),
  range_min      INTEGER NOT NULL DEFAULT 0,
  range_max      INTEGER NOT NULL DEFAULT 0,   -- 0 = melee
  cooldown_ticks INTEGER NOT NULL,
  shots          INTEGER NOT NULL DEFAULT 1,
  projectile_speed INTEGER NOT NULL DEFAULT 0, -- 0 = instant hit
  splash_radius  INTEGER NOT NULL DEFAULT 0,
  splash_pct     INTEGER NOT NULL DEFAULT 0,
  accuracy_pct   INTEGER NOT NULL DEFAULT 100,
  accuracy_falloff INTEGER NOT NULL DEFAULT 0, -- % lost per tile of range
  fires_moving   INTEGER NOT NULL DEFAULT 0,
  consumed       INTEGER NOT NULL DEFAULT 0,   -- attacker is destroyed (missile, fire ship, kamikaze drone)
  orbit_only     INTEGER NOT NULL DEFAULT 0 CHECK (orbit_only IN (0,1)), -- surface range below an orbiting attacker
  -- what the views draw in flight (task 95); presentation only, the simulation never reads it
  projectile     TEXT NOT NULL DEFAULT 'none' CHECK (projectile IN ('none','arrow','bolt','stone',
                   'bullet','shell','rocket','missile','torpedo','beam','plasma','railgun','drone')),
  UNIQUE (entity_type_id, slot)
) STRICT;

CREATE TABLE et_weapon_target (        -- which layers a weapon can hit, and how well
  weapon_id INTEGER NOT NULL REFERENCES et_weapon(id) ON DELETE CASCADE,
  layer     TEXT NOT NULL REFERENCES layer(key), -- 'orbit': entities orbiting a planet; from that
                                       -- planet's surface the range is measured to their subpoint
  hit_pct   INTEGER NOT NULL DEFAULT 100, -- accuracy against this layer, % of the weapon's
  PRIMARY KEY (weapon_id, layer)
) STRICT, WITHOUT ROWID;

CREATE TABLE et_builder (              -- "builds, repairs"
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  build_pct      INTEGER NOT NULL DEFAULT 100,
  repair_pct     INTEGER NOT NULL DEFAULT 100
) STRICT;

CREATE TABLE et_harvester (            -- "harvests": works at a site with free slots
  entity_type_id INTEGER NOT NULL REFERENCES entity_type(id),
  resource_id    INTEGER NOT NULL REFERENCES resource(id),
  amount         INTEGER NOT NULL,     -- per income period, before site bonuses
  PRIMARY KEY (entity_type_id, resource_id)
) STRICT, WITHOUT ROWID;

-- A gather site (farm, lumber camp, mine, well, university, harvester station).
CREATE TABLE et_gather_site (
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  resource_id    INTEGER NOT NULL REFERENCES resource(id),
  slots_base     INTEGER NOT NULL DEFAULT 1,
  slots_per_node INTEGER NOT NULL DEFAULT 0,   -- extra slots per node tile in radius
  slots_max      INTEGER NOT NULL DEFAULT 1,
  node_radius    INTEGER NOT NULL DEFAULT 0,
  needs_node_terrain_id INTEGER REFERENCES terrain(id), -- forest, mountain, asteroid field …
  self_income    INTEGER NOT NULL DEFAULT 0    -- income with no worker (automated ages)
) STRICT;

-- A depletable or infinite deposit placed by the map generator.
CREATE TABLE et_node (
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  resource_id    INTEGER NOT NULL REFERENCES resource(id),
  amount         INTEGER,              -- NULL = infinite
  claim_mode     TEXT NOT NULL DEFAULT 'none' CHECK (claim_mode IN ('none','trader','presence','carry')),
                                       -- trader: a merchant sits on it (rare resources)
                                       -- carry: a tagged unit brings it to an et_keeper
                                       -- presence: owned by whoever keeps a unit with claim_tag in range (resource bodies)
  claim_tag_id   INTEGER REFERENCES tag(id),
  claim_radius   INTEGER NOT NULL DEFAULT 0,
  income         INTEGER NOT NULL DEFAULT 0   -- per income period to the claimant
) STRICT;

CREATE TABLE et_healer (               -- priests, medics, repair drones
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  target_tag_id  INTEGER NOT NULL REFERENCES tag(id), -- 'biological' or 'mechanical'
  hp_per_second  INTEGER NOT NULL,
  range          INTEGER NOT NULL,
  energy_per_hp  INTEGER NOT NULL DEFAULT 0,
  auto           INTEGER NOT NULL DEFAULT 1,
  can_convert    INTEGER NOT NULL DEFAULT 0   -- may use the 'convert' ability family
) STRICT;

CREATE TABLE et_trader (               -- "trades for gold, claims rare resources"
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  runs_routes    INTEGER NOT NULL DEFAULT 0,  -- caravan: city ↔ city route
  claims_nodes   INTEGER NOT NULL DEFAULT 0,  -- merchant: sits on a claimable node
  route_resource_id INTEGER REFERENCES resource(id),
  route_income   INTEGER NOT NULL DEFAULT 0   -- per arrival per trade.route_unit of route length
) STRICT;

CREATE TABLE et_keeper (               -- keeps carried nodes (temple ← relics)
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  capacity       INTEGER NOT NULL       -- nodes kept at once
) STRICT;

CREATE TABLE et_container (            -- garrison, transport, carrier, hangar
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  capacity       INTEGER NOT NULL,     -- in pop_cost units
  accept_tag_id  INTEGER REFERENCES tag(id),  -- NULL = anything
  heals          INTEGER NOT NULL DEFAULT 0,
  adds_firepower INTEGER NOT NULL DEFAULT 0,
  launches       INTEGER NOT NULL DEFAULT 0   -- aircraft/drones sortie from here and return; a
                                       -- carrier in orbit launches its craft into that orbit
) STRICT;

CREATE TABLE et_producer (             -- "takes production and research orders"
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  queue_limit    INTEGER NOT NULL DEFAULT 16,
  parallel       INTEGER NOT NULL DEFAULT 1,  -- orders worked on at once
  has_rally      INTEGER NOT NULL DEFAULT 1,
  -- Task 215: while it works (a train or research order under way) it pays `upkeep` of
  -- `upkeep_resource_id` from its owner's store for every `upkeep_period_ticks`; without that
  -- much in store its work waits. 0 = no upkeep.
  upkeep_resource_id  INTEGER REFERENCES resource(id),
  upkeep              INTEGER NOT NULL DEFAULT 0 CHECK (upkeep >= 0),
  upkeep_period_ticks INTEGER NOT NULL DEFAULT 600 CHECK (upkeep_period_ticks > 1),
  CHECK (upkeep = 0 OR upkeep_resource_id IS NOT NULL)
) STRICT;

CREATE TABLE et_territory (            -- cities, forts, temples, spaceports
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  is_city        INTEGER NOT NULL DEFAULT 0,
  border_radius  INTEGER NOT NULL DEFAULT 0,  -- pushes national borders
  economic_radius INTEGER NOT NULL DEFAULT 0, -- city only: where civil buildings may stand
  capturable     INTEGER NOT NULL DEFAULT 0   -- at 0 hp it is captured, not destroyed
) STRICT;

CREATE TABLE et_energy (               -- ability pool
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  max            INTEGER NOT NULL,
  regen_per_second INTEGER NOT NULL
) STRICT;

-- A supply unit (wagon, truck, tender, fleet auxiliary) that keeps an army in the field: the
-- computer players take one along per few soldiers and the selection keeps it with the army.
-- Task 227 removed enemy-territory attrition and with it the relief radius (`radius`); what a
-- cart does for the army now (repairing vehicles) is its `et_healer` row.
CREATE TABLE et_supply (
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  stock          INTEGER             -- NULL = unlimited
) STRICT;

-- Task 141: a worker that is called up as militia (order `call_up`) and stood down again
-- (`stand_down`), instantly and for nothing, inside its owner's territory. The militia line is
-- an upgrade line of its own (`upgrades_from_id`), stepped by the age advances (`upgrade_type`);
-- a call-up makes the newest step the player has unlocked, a stand-down the newest unlocked step
-- of the worker's own line. Health keeps its share of the maximum both ways.
CREATE TABLE et_call_up (
  entity_type_id  INTEGER PRIMARY KEY REFERENCES entity_type(id), -- the worker
  militia_type_id INTEGER NOT NULL REFERENCES entity_type(id)     -- first step of its militia line
) STRICT;

-- Task 147: a fortification laid tile by tile along a dragged line (a palisade, a wall, a
-- defensive line). Its one-tile footprint blocks movement like any building, for its own side
-- too; a gate (`gate` = 1) lets the units of its owner's team through and stops everyone else.
CREATE TABLE et_fortification (
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  gate           INTEGER NOT NULL DEFAULT 0 CHECK (gate IN (0,1)),
  gate_type_id   INTEGER REFERENCES entity_type(id)  -- a segment's gate, laid in its line;
                                                     -- NULL on a gate
) STRICT;

-- Task 147: a minefield tile. It does not block movement; it is hidden from every player
-- outside its owner's team unless one of their units with the entity stat `mine_detection`
-- stands within `mine.detection_radius`. The first enemy ground unit on its tile takes
-- `damage` (the entity stat `attack`) of `damage_class_id`, and the mine is spent.
CREATE TABLE et_minefield (
  entity_type_id  INTEGER PRIMARY KEY REFERENCES entity_type(id),
  damage          INTEGER NOT NULL CHECK (damage > 0),
  damage_class_id INTEGER NOT NULL REFERENCES damage_class(id)
) STRICT;

-- Task 235: a stellarator (docs/ascended-play.md, section 4): a neutral building an ascended player
-- of the good places by an order (it is never constructed or trained, so lint_unproducible leaves it
-- out); any player dials it to another, and units sent through come out at the far one at once.
-- Nothing harms it. The opening, a clear circle of `opening_radius` milli-tiles about a centre
-- `opening_height` milli-tiles above the ground, is where an open link is drawn.
CREATE TABLE et_stellarator (
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  opening_radius INTEGER NOT NULL CHECK (opening_radius > 0),
  opening_height INTEGER NOT NULL CHECK (opening_height >= 0)
) STRICT;

-- Task 157: a building its owner's researches may give a shield. What the shield does comes from
-- entity stats of the building that modifiers raise: `intercept.<damage class key>` (percent of
-- the projectiles of that class, thrown at whatever of its owner's it covers, that it shoots
-- down in flight) and `shield_pool` (percent of its hit points held as a pool that takes every
-- damage to what it covers before hit points). It covers what stands within `cover` milli-tiles
-- of its footprint and, a city, its whole economic radius (the city area). The pool recharges
-- `recharge_pct` of itself every `recharge_period_ticks` once `recharge_delay_ticks` have passed
-- without a hit, paying `recharge_cost` of `recharge_resource_id` per 100 points restored; without
-- that much in store it does not recharge.
CREATE TABLE et_shield (
  entity_type_id        INTEGER PRIMARY KEY REFERENCES entity_type(id),
  cover                 INTEGER NOT NULL DEFAULT 0 CHECK (cover >= 0),
  recharge_delay_ticks  INTEGER NOT NULL DEFAULT 0 CHECK (recharge_delay_ticks >= 0),
  recharge_period_ticks INTEGER NOT NULL DEFAULT 20 CHECK (recharge_period_ticks > 0),
  recharge_pct          INTEGER NOT NULL DEFAULT 0 CHECK (recharge_pct BETWEEN 0 AND 100),
  recharge_resource_id  INTEGER REFERENCES resource(id),
  recharge_cost         INTEGER NOT NULL DEFAULT 0 CHECK (recharge_cost >= 0),
  CHECK (recharge_cost = 0 OR recharge_resource_id IS NOT NULL)
) STRICT;

-- Task 156: a fortification (a segment or a gate with an `et_fortification` row) that raises an
-- energy field. From the tile at its forward end (its footprint's end along its facing) the field
-- runs along its facing over at most `gap` tiles to the nearest standing emitter of its owner;
-- those tiles then block every walker, as a segment does. The field stands while both emitters
-- are powered: an emitter pays `upkeep` of `upkeep_resource_id` from its owner's store for every
-- `upkeep_period_ticks` it stands finished; without that much in store it is not powered until
-- it can pay. A line of emitters is laid with one every `gap` + 1 tiles where it runs straight.
CREATE TABLE et_field_emitter (
  entity_type_id      INTEGER PRIMARY KEY REFERENCES entity_type(id),
  gap                 INTEGER NOT NULL DEFAULT 0 CHECK (gap BETWEEN 0 AND 16),
  upkeep_period_ticks INTEGER NOT NULL DEFAULT 600 CHECK (upkeep_period_ticks > 1),
  upkeep_resource_id  INTEGER REFERENCES resource(id),
  upkeep              INTEGER NOT NULL DEFAULT 0 CHECK (upkeep >= 0),
  CHECK (upkeep = 0 OR upkeep_resource_id IS NOT NULL)
) STRICT;

-- Task 215: a satellite or probe launched from a space centre. Ground weapons never reach it.
-- Its modifier rows (source = its type) count for its owner while it is up (in a planet's orbit,
-- or in its system's space): once for each one up, at most `bonus_cap` times; entity stats only
-- for what is on the planet it orbits.
CREATE TABLE et_orbiter (
  entity_type_id   INTEGER PRIMARY KEY REFERENCES entity_type(id),
  life_ticks       INTEGER NOT NULL DEFAULT 0 CHECK (life_ticks >= 0),
                                       -- 0 = lasts; else it decays (leaves the match) this many
                                       -- ticks after it was made
  inclination_mdeg INTEGER CHECK (inclination_mdeg BETWEEN 0 AND 90000),
                                       -- NULL = holds over one point; else it circles its planet
                                       -- from its launch on a great circle leaving the launch
                                       -- point this far north of east, and takes no orders
  bonus_cap        INTEGER NOT NULL DEFAULT 0 CHECK (bonus_cap >= 0),
                                       -- most of its type whose modifier rows count at once
  explores_system  INTEGER NOT NULL DEFAULT 0 CHECK (explores_system IN (0,1))
                                       -- 1: from its launch it flies to every other body of its
                                       -- star system, nearest first, and back into its planet's
                                       -- orbit; it may do so before the space ages
) STRICT;

CREATE TABLE et_inhibitor (            -- jump inhibitor (task 70): holds enemy ships near its planet
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  reach          TEXT NOT NULL DEFAULT 'system' CHECK (reach IN ('system')),
                                       -- 'system': it acts in the star system of the planet it
                                       -- stands on (task 257: within its field, see field_radius)
  field_radius   INTEGER NOT NULL DEFAULT 0 CHECK (field_radius >= 0),
                                       -- task 257: base radius (milli-tiles of the system's plane)
                                       -- of its field around its planet, stat `field_radius`,
                                       -- widened by research; no enemy jump starts or ends inside
                                       -- it: enemy ships fly out to its boundary to jump and come
                                       -- in at it; past the system's rim the boundary is the edge
  charge_pct     INTEGER NOT NULL DEFAULT 0 CHECK (charge_pct >= 0),
                                       -- extra jump charge time of the enemy ships anywhere in
                                       -- its system, percent; several inhibitors do not stack
                                       -- (the largest applies)
  arrival_damage INTEGER NOT NULL DEFAULT 0 CHECK (arrival_damage >= 0),
                                       -- task 104: hit points an enemy ship loses, once, when it
                                       -- jumps into that star system; a fixed blow, not through
                                       -- the armour table; several do not stack (the largest)
  arrival_radius INTEGER NOT NULL DEFAULT 0 CHECK (arrival_radius >= 0)
                                       -- task 111: the blow strikes only a ship whose arrival
                                       -- point lies within this distance (milli-tiles of the
                                       -- system's plane) of the planet it stands on; 0 = no blow
) STRICT;

CREATE TABLE et_detector (             -- jump detector (task 118): tells its owner of foreign
                                       -- ships jumping into a star system
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  scope          TEXT NOT NULL DEFAULT 'system' CHECK (scope IN ('system','radius')),
                                       -- 'system': every arrival in the star system of the
                                       -- planet it stands on; 'radius': arrivals within `radius`
                                       -- of it while it stands still in a system's plane
  radius         INTEGER NOT NULL DEFAULT 0 CHECK (radius >= 0),
                                       -- milli-tiles of the system's plane ('radius' scope)
  enabled        INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1))
                                       -- base of the entity stat `detector`: a type whose row
                                       -- says 0 detects only once a modifier sets the stat to 1
) STRICT;

-- Market (task 107): its owner buys and sells lots of the tradeable resources here
-- (orders `buy` and `sell`, subject = the resource) once a technology enables the rule
-- 'market_trading'; every trade is paid in `currency_id`, which is itself not tradeable.
-- Prices are per player; the constants `market.*` and the stat `market_spread` shape them
-- (docs/database.md, "Market trading").
CREATE TABLE et_market (
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  currency_id    INTEGER NOT NULL REFERENCES resource(id)
) STRICT;

-- Drone grid (tasks 120, 128): the unit is the operator of a grid of kamikaze drones; only the
-- operator has hit points, the grid is part of its state (which slots hold a drone, where the grid
-- is and which way it faces). The grid is square, ceil(sqrt(capacity)) slots a side, `spacing`
-- apart, filled row by row from the front, drawn `hover` above the ground. Its et_weapon rows are
-- the drones' strikes: each shot sends one drone from its slot at an enemy within `strike_range`
-- of the grid's centre, and the drone is spent; damage, interval (cooldown_ticks), damage class
-- and target layers are the weapon row's, through the normal damage path. A weapon's range_max is
-- where the operator stops from its target and may be at most leash + strike_range. Every drone
-- is a target of its own for weapons that hit the air, and one hit brings it down; the operator
-- is a target like any foot soldier.
CREATE TABLE et_drone_cloud (
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  capacity       INTEGER NOT NULL CHECK (capacity BETWEEN 1 AND 64), -- slots; a new unit has all
  leash          INTEGER NOT NULL CHECK (leash >= 0),          -- milli-tiles: grid centre from the operator
  strike_range   INTEGER NOT NULL CHECK (strike_range >= 0),   -- milli-tiles: grid centre to target's edge
  rebuild_ticks  INTEGER NOT NULL CHECK (rebuild_ticks >= 1),  -- a new drone while below capacity
  drone_speed    INTEGER NOT NULL CHECK (drone_speed >= 1),    -- milli-tiles per second
  spacing        INTEGER NOT NULL CHECK (spacing >= 0),        -- milli-tiles between neighbouring slots
  hover          INTEGER NOT NULL CHECK (hover >= 0)           -- milli-tiles above the ground
) STRICT;

-- Automated colony (task 73): a city (et_territory.is_city) that does not count towards
-- the city limit and keeps a governor. Its owner earns `income` of the resource each income
-- period, plus `site_share_pct` of what the complete gather sites of its area (buildings
-- whose city is the colony) earn by themselves (`et_gather_site.self_income`). A builder
-- without movement (its own et_builder row) builds on sites within its economic radius.
CREATE TABLE et_colony (
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  resource_id    INTEGER NOT NULL REFERENCES resource(id),
  income         INTEGER NOT NULL DEFAULT 0 CHECK (income >= 0),
  site_share_pct INTEGER NOT NULL DEFAULT 0 CHECK (site_share_pct BETWEEN 0 AND 100)
) STRICT;

-- What a colony's governor keeps standing in its area, by building type: at most `cap` of
-- the type's upgrade line, which is also that line's per-city limit there (task 73).
CREATE TABLE et_colony_site (
  colony_type_id INTEGER NOT NULL REFERENCES et_colony(entity_type_id),
  site_type_id   INTEGER NOT NULL REFERENCES entity_type(id),
  cap            INTEGER NOT NULL CHECK (cap > 0),
  PRIMARY KEY (colony_type_id, site_type_id)
) STRICT, WITHOUT ROWID;

-- Where something may be placed. All rows for a type must pass.
CREATE TABLE placement_rule (
  id             INTEGER PRIMARY KEY,
  entity_type_id INTEGER NOT NULL REFERENCES entity_type(id),
  rule           TEXT NOT NULL CHECK (rule IN (
                   'in_own_territory','in_city_radius','on_terrain','adjacent_terrain',
                   'near_type','min_distance_type','min_distance_enemy_city','on_node','on_layer')),
  ref_def_id     INTEGER REFERENCES def(id),
  layer          TEXT REFERENCES layer(key),
  distance       INTEGER NOT NULL DEFAULT 0
) STRICT;

-- One-time grant when an entity is completed (new farm → food, new market → wealth).
CREATE TABLE completion_bonus (
  entity_type_id INTEGER NOT NULL REFERENCES entity_type(id),
  resource_id    INTEGER NOT NULL REFERENCES resource(id),
  amount         INTEGER NOT NULL,
  PRIMARY KEY (entity_type_id, resource_id)
) STRICT, WITHOUT ROWID;

-- ── A8. The economy: who makes what, for how much, after what ───────────────
-- Every button on a command panel is one row here.
CREATE TABLE production (
  producer_type_id INTEGER NOT NULL REFERENCES entity_type(id),
  product_def_id   INTEGER NOT NULL REFERENCES def(id),  -- entity_type or tech
  mode   TEXT NOT NULL CHECK (mode IN ('train','construct','research','morph')),
  ui_page TEXT NOT NULL DEFAULT '',     -- sub-menu ('economic','military','wonder')
  ui_col INTEGER NOT NULL DEFAULT 0,
  ui_row INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (producer_type_id, product_def_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX production_by_product ON production(product_def_id);

CREATE TABLE cost (
  def_id      INTEGER NOT NULL REFERENCES def(id) ON DELETE CASCADE,
  resource_id INTEGER NOT NULL REFERENCES resource(id),
  amount      INTEGER NOT NULL,
  ramp        INTEGER NOT NULL DEFAULT 0,   -- added per already-owned item (see entity_type.ramp_mode)
  PRIMARY KEY (def_id, resource_id)
) STRICT, WITHOUT ROWID;

-- def is unlocked when, for EVERY alt_group, at least ONE listed requirement is met.
CREATE TABLE prerequisite (
  def_id          INTEGER NOT NULL REFERENCES def(id) ON DELETE CASCADE,
  requires_def_id INTEGER NOT NULL REFERENCES def(id),   -- tech, age or entity_type (must own one)
  alt_group       INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (def_id, requires_def_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE tech (
  id      INTEGER PRIMARY KEY REFERENCES def(id),
  -- 'handicap': never researched; a host grants it to one player at match setup
  -- (a difficulty's income bonus, see ai_difficulty.handicap_tech_id). Its
  -- modifiers apply like any technology's; it has no production row, no
  -- effects and is no prerequisite.
  kind    TEXT NOT NULL CHECK (kind IN ('age','track','upgrade','unit_upgrade','government','project','evolution','handicap')),
  track   TEXT NOT NULL DEFAULT '',        -- military | civic | commerce | science | ''
  level   INTEGER NOT NULL DEFAULT 0,
  research_ticks INTEGER NOT NULL,
  exclusive_group TEXT NOT NULL DEFAULT '', -- only one tech per group (governments, evolutions)
  repeatable INTEGER NOT NULL DEFAULT 0
) STRICT;

-- Non-numeric results of a tech. Numeric results are rows in `modifier`.
CREATE TABLE tech_effect (
  id        INTEGER PRIMARY KEY,
  tech_id   INTEGER NOT NULL REFERENCES tech(id) ON DELETE CASCADE,
  effect    TEXT NOT NULL CHECK (effect IN (
              'set_age','unlock','upgrade_type','grant_ability','reveal_map',
              'change_faction','spawn','enable_rule','ascend')),
              -- 'ascend' (task 76): completing the tech takes its player out of the material
              -- plane (docs/ascension.md); it may be researched only once every other
              -- technology its producer offers is researched.
  target_def_id INTEGER REFERENCES def(id),  -- age / unlocked def / new type / ability / faction
  from_def_id   INTEGER REFERENCES def(id),  -- upgrade_type: the old type
  rule_key  TEXT NOT NULL DEFAULT '',        -- enable_rule: 'market_trading' (task 107: buy and
                                             -- sell at an et_market), 'sea_transport','ally_los' …
                                             -- used (task 70): 'route_sensors', 'route_survey',
                                             -- 'interstellar_trade' (database.md, "Routes and jumps");
                                             -- (task 130) 'planet_survey', 'capital_system',
                                             -- 'capital_planet', 'capital_city', 'all_capitals'
                                             -- (database.md, "Capitals revealed by research")
  amount    INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX tech_effect_by_tech ON tech_effect(tech_id);

-- ── A9. Modifiers — the one mechanism for every bonus in the game ───────────
-- Sources: techs, ages, factions, governments, rare resources, wonders (entity
-- types), auras of units (generals), abilities, terrain, map settings.
CREATE TABLE stat (
  key   TEXT PRIMARY KEY,              -- 'hp','attack','speed','cost.all','cost.food','build_time',
  scope TEXT NOT NULL CHECK (scope IN ('entity','player')),  --  'income.food','pop_cap','commerce_cap' …
  note  TEXT NOT NULL DEFAULT ''
) STRICT, WITHOUT ROWID;

CREATE TABLE modifier (
  id            INTEGER PRIMARY KEY,
  source_def_id INTEGER NOT NULL REFERENCES def(id) ON DELETE CASCADE,
  applies_to    TEXT NOT NULL DEFAULT 'owner' CHECK (applies_to IN ('owner','allies','enemies','everyone')),
  target_tag_id INTEGER REFERENCES tag(id),      -- entity stats: only entities with this tag
  target_def_id INTEGER REFERENCES def(id),      -- … or only this exact def (both NULL = all)
  stat_key      TEXT NOT NULL REFERENCES stat(key),
  op            TEXT NOT NULL CHECK (op IN ('add','pct','mul','set')),
  value         INTEGER NOT NULL,
  aura_radius   INTEGER,                         -- NOT NULL = only near an entity of the source type
  condition     TEXT NOT NULL DEFAULT '' CHECK (condition IN (
                  '','in_own_territory','in_enemy_territory','garrisoned','near_supply','entrenched','on_high_ground')),
  duration_ticks INTEGER,                        -- NOT NULL = temporary (ability effects)
  stack_group   TEXT NOT NULL DEFAULT ''         -- same group: only the strongest applies
) STRICT;
CREATE INDEX modifier_by_source ON modifier(source_def_id);
CREATE INDEX modifier_by_stat   ON modifier(stat_key);
-- Evaluation order for one stat: set → Σ add → × (100 + Σ pct)/100 → Π mul/100.

-- ── A10. Abilities, formations, stances ─────────────────────────────────────
CREATE TABLE ability (
  id           INTEGER PRIMARY KEY REFERENCES def(id),
  target       TEXT NOT NULL CHECK (target IN ('none','entity','point','area')),
  target_relation TEXT NOT NULL DEFAULT 'any' CHECK (target_relation IN ('any','own','ally','enemy','neutral')),
  target_tag_id INTEGER REFERENCES tag(id),
  range        INTEGER NOT NULL DEFAULT 0,
  radius       INTEGER NOT NULL DEFAULT 0,
  energy_cost  INTEGER NOT NULL DEFAULT 0,
  cast_ticks   INTEGER NOT NULL DEFAULT 0,
  cooldown_ticks INTEGER NOT NULL DEFAULT 0,
  effect       TEXT NOT NULL CHECK (effect IN (
                 'apply_modifiers','convert','damage','heal','spawn','reveal','cloak',
                 'disable','teleport','deploy','pack','morph','transfer_resources')),
  effect_def_id INTEGER REFERENCES def(id),   -- spawned / morph-target type
  amount       INTEGER NOT NULL DEFAULT 0,
  breaks_cloak INTEGER NOT NULL DEFAULT 1,
  queueable    INTEGER NOT NULL DEFAULT 0,    -- usable without cancelling current order
  autocast     INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE ability_grant (
  entity_type_id INTEGER NOT NULL REFERENCES entity_type(id),
  ability_id     INTEGER NOT NULL REFERENCES ability(id),
  ui_col INTEGER NOT NULL DEFAULT 0,
  ui_row INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (entity_type_id, ability_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE formation (
  id        INTEGER PRIMARY KEY REFERENCES def(id),
  shape     TEXT NOT NULL CHECK (shape IN ('line','column','wedge','square','echelon_left',
                                           'echelon_right','envelop','refused','sparse','mob','sphere',
                                           'compact','circle','double_line')),
  rank_ratio_pct INTEGER NOT NULL DEFAULT 400, -- width : depth
  spacing_pct    INTEGER NOT NULL DEFAULT 100,
  ranged_behind  INTEGER NOT NULL DEFAULT 1,   -- melee front, ranged/support rear
  keeps_slowest  INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE stance (
  id       INTEGER PRIMARY KEY REFERENCES def(id),
  family   TEXT NOT NULL CHECK (family IN ('combat','worker','caster','deploy')),
  behavior TEXT NOT NULL            -- aggressive|defensive|stand_ground|hold_fire|raid|raze|gather|build|build_gather|idle|auto|manual
) STRICT;

-- ── A11. Presentation links (procedural — no model files) ───────────────────
CREATE TABLE material (                -- shader program + parameter values
  id      INTEGER PRIMARY KEY REFERENCES def(id),
  program TEXT NOT NULL,               -- 'foliage','glass','brick','tiling','water','metal','noise' …
  params  TEXT NOT NULL DEFAULT '{}'   -- JSON: open-ended shader uniforms
) STRICT;

CREATE TABLE mesh (                    -- procedural generator + parameters
  id        INTEGER PRIMARY KEY REFERENCES def(id),
  generator TEXT NOT NULL,             -- 'terrain_patch','tree','rock','box_building','hull' …
  params    TEXT NOT NULL DEFAULT '{}',
  baked     INTEGER NOT NULL DEFAULT 1 -- generated once before the match, never per frame
) STRICT;

-- A named part of a composed model (mesh.generator = 'composed'): one shape
-- placed in the model's frame (x east, y up, z south; tiles; origin at the
-- footprint centre on the ground).
CREATE TABLE mesh_part (
  id          INTEGER PRIMARY KEY,
  mesh_id     INTEGER NOT NULL REFERENCES mesh(id) ON DELETE CASCADE,
  name        TEXT NOT NULL,              -- reference name, unique in its mesh
  shape       TEXT NOT NULL,              -- renderer shape: 'box','gable_roof', … or 'include'
  material_id INTEGER REFERENCES material(id), -- NULL: the entity_visual's material
  team        INTEGER NOT NULL DEFAULT 0 CHECK (team IN (0,1)), -- wears the owner's colour
  attach      TEXT NOT NULL DEFAULT '',   -- part or socket it moves with ('' = the model)
  params      TEXT NOT NULL DEFAULT '{}', -- flat JSON: position, size, rotation, shape knobs
  UNIQUE (mesh_id, name)
) STRICT;

CREATE TABLE entity_visual (           -- most specific row wins (faction, then age)
  id             INTEGER PRIMARY KEY,
  entity_type_id INTEGER NOT NULL REFERENCES entity_type(id),
  faction_id     INTEGER REFERENCES faction(id),
  age_id         INTEGER REFERENCES age(id),
  mesh_id        INTEGER NOT NULL REFERENCES mesh(id),
  material_id    INTEGER REFERENCES material(id),
  scale_pct      INTEGER NOT NULL DEFAULT 100,
  candidate      TEXT CHECK (candidate IS NULL OR candidate GLOB '[a-z]*')
                                       -- task 73: a review candidate's name: shown by the gallery
                                       -- and its manifest (model id `<entity>@<age>~<name>`),
                                       -- never drawn in a match; NULL = in play
) STRICT;
CREATE INDEX entity_visual_by_type ON entity_visual(entity_type_id);

-- How large a unit is drawn in the space views (presentation only, task 57): above a
-- planet as a percentage of its true size, on a star system's plane as a percentage of
-- the readable reference size there. No row: 100 and 100.
CREATE TABLE et_view_scale (
  entity_type_id INTEGER PRIMARY KEY REFERENCES entity_type(id),
  planet_pct     INTEGER NOT NULL DEFAULT 100 CHECK (planet_pct BETWEEN 10 AND 1000),
  system_pct     INTEGER NOT NULL DEFAULT 100 CHECK (system_pct BETWEEN 10 AND 400)
) STRICT;

-- ── A11b. Sounds (task 125) ─────────────────────────────────────────────────
-- Presentation only: the simulation never reads them. A `sound` names a sound family in
-- app/assets/sounds: a file name without `.ogg` and without its variation number. The game plays
-- `<sound>` itself, or one of `<sound>.1`, `<sound>.2` … at random (docs/sound.md).

-- Each unit's and building's own sounds, per event. The rows are generated from
-- app/tools/sounds/assignment.json by app/tools/sounds/seed.py (the block between the
-- `BEGIN GENERATED SOUNDS` markers in seed.sql). A type without a row for an event is silent
-- there. Units: `select` (its acknowledgment), `move`, `attack`, `build` (its line when ordered:
-- order_kind.line), `build_done`, `research_done` (lines), `fire` (a ranged weapon's shot, per
-- et_weapon.slot), `fight` (a melee blow), `moving` (a loop while it moves). Buildings:
-- `select`, `active` (its work loop), `build_done`, `train_done`, `research_done` (cues),
-- `fire`.
CREATE TABLE et_sound (
  entity_type_id INTEGER NOT NULL REFERENCES entity_type(id),
  event    TEXT NOT NULL CHECK (event IN ('select','move','attack','build','build_done',
             'research_done','train_done','fire','fight','moving','active')),
  slot     INTEGER NOT NULL DEFAULT 0 CHECK (slot >= 0), -- event 'fire': the et_weapon slot
  sound    TEXT NOT NULL CHECK (sound GLOB '[a-z]*'),
  gain_pct INTEGER NOT NULL DEFAULT 100 CHECK (gain_pct BETWEEN 0 AND 400),
  PRIMARY KEY (entity_type_id, event, slot)
) STRICT, WITHOUT ROWID;

-- The ambience beds. `view` 'surface' beds play while the camera is over a planet, each at the
-- share of the ground in view its row selects: a `layer` (ground, fluid), one terrain, or the
-- gather sites of one resource (fields: around them); none of the three: everywhere. `light`
-- keeps a bed to the day or the night side at the point looked at. They fade as the camera
-- leaves the planet; `view` 'space' beds play in the system and star-map views instead.
CREATE TABLE ambience (
  id          INTEGER PRIMARY KEY,
  sound       TEXT NOT NULL UNIQUE CHECK (sound GLOB '[a-z]*'),
  view        TEXT NOT NULL DEFAULT 'surface' CHECK (view IN ('surface','space')),
  layer       TEXT REFERENCES layer(key),
  terrain_id  INTEGER REFERENCES terrain(id),
  resource_id INTEGER REFERENCES resource(id),
  light       TEXT NOT NULL DEFAULT 'any' CHECK (light IN ('any','day','night')),
  gain_pct    INTEGER NOT NULL DEFAULT 100 CHECK (gain_pct BETWEEN 0 AND 400),
  CHECK ((layer IS NOT NULL) + (terrain_id IS NOT NULL) + (resource_id IS NOT NULL) <= 1),
  CHECK (view = 'surface' OR (layer IS NULL AND terrain_id IS NULL AND resource_id IS NULL))
) STRICT;

-- ── A12. Map styles and match options ───────────────────────────────────────
-- A style is a recipe for a whole universe (and, for tests and skirmishes, a flat map).
-- Universe knobs: which catalogue stars a universe takes (star_region and its numbers), what
-- each system holds; every `_min/_max` pair must satisfy min ≤ max (checked by the rules loader).
-- The launchers list the styles by def.sort.
CREATE TABLE map_style (
  id        INTEGER PRIMARY KEY REFERENCES def(id),
  planets   INTEGER NOT NULL DEFAULT 1,  -- flat map: planetary terrains (≥ 1 home terrain)
  fluid_pct INTEGER NOT NULL DEFAULT 30, -- sea share of a planet surface
  space_pct INTEGER NOT NULL DEFAULT 60, -- flat map: share of the whole map that is open space
  polar_cap_pct INTEGER NOT NULL DEFAULT 20, -- poleward latitude share, 0..=50
  start_latitude_max_mdeg INTEGER NOT NULL DEFAULT 60000, -- absolute latitude, 0..=90000
  polar_terrain_id INTEGER REFERENCES terrain(id), -- required when caps are enabled
  params    TEXT NOT NULL DEFAULT '{}', -- JSON: generator knobs
  systems_min INTEGER NOT NULL DEFAULT 4,  -- task 109: systems in a nearest region, homes included;
  systems_max INTEGER NOT NULL DEFAULT 6,  -- the seed picks the total, never fewer than one per race
  habitable_per_system_min INTEGER NOT NULL DEFAULT 1,      -- habitable planets per system (≥ 1)
  habitable_per_system_max INTEGER NOT NULL DEFAULT 3,
  resource_bodies_per_system_min INTEGER NOT NULL DEFAULT 3, -- moons, asteroids, small planets
  resource_bodies_per_system_max INTEGER NOT NULL DEFAULT 8,
  planet_n_min    INTEGER NOT NULL DEFAULT 128, -- cube face size N of a habitable planet, 64..=512
  planet_n_median INTEGER NOT NULL DEFAULT 192, -- home planets use the median, for fairness
  planet_n_max    INTEGER NOT NULL DEFAULT 256,
  route_extra_pct INTEGER NOT NULL DEFAULT 30,   -- extra routes beyond a spanning tree, % of its edges
  star_map_radius INTEGER NOT NULL DEFAULT 1000, -- widest region of the star catalogue a universe may span: every system within this many map units of its centre star
  star_region     TEXT NOT NULL DEFAULT 'nearest' CHECK (star_region IN ('nearest','single','wedge','all')),
                                       -- task 89, 109: which catalogue stars a universe takes.
                                       -- nearest: a seeded star and its nearest neighbours,
                                       -- systems_min..max in all, within star_map_radius;
                                       -- single: one seeded star whose system holds every home
                                       -- planet; wedge: a run of stars in galactic longitude from
                                       -- a seeded star, holding 1/region_min_den to
                                       -- 1/region_max_den of the catalogue; all: every star.
                                       -- systems_* and star_map_radius apply to nearest only
  region_min_den  INTEGER NOT NULL DEFAULT 1 CHECK (region_min_den >= 1),
                                       -- task 109, wedge only: the region's smallest share of the
                                       -- catalogue's stars is 1/region_min_den (rounded up) ...
  region_max_den  INTEGER NOT NULL DEFAULT 1 CHECK (region_max_den >= 1),
                                       -- ... and its largest 1/region_max_den (rounded down)
  shared_home     INTEGER NOT NULL DEFAULT 0 CHECK (shared_home IN (0,1)),
                                       -- task 109: 1 puts every player on one home planet,
                                       -- whatever the start placement (the Planet style)
  life_n          INTEGER NOT NULL DEFAULT 64 CHECK (life_n BETWEEN 16 AND 512),
                                       -- task 77: cube face size of the dormant surface every
                                       -- resource body gets before play (small bodies grow to it)
  life_terrain_id INTEGER REFERENCES terrain(id), -- the barren ground of a dormant surface; NULL: none
  CHECK (region_max_den <= region_min_den)
) STRICT;

-- What the generator scatters: forests, mountains, deposits, rare resources, ruins.
CREATE TABLE map_style_feature (
  id           INTEGER PRIMARY KEY,
  map_style_id INTEGER NOT NULL REFERENCES map_style(id),
  feature_def_id INTEGER NOT NULL REFERENCES def(id),  -- terrain or node/pickup entity_type
  region_kind  TEXT NOT NULL DEFAULT 'planet' CHECK (region_kind IN ('planet','space','resource_body')),
                                       -- planet: on a planet surface; space: flat map only;
                                       -- resource_body: what a resource body yields (a node with
                                       -- claim_mode 'presence'), weighted by chance_pct;
                                       -- per_player rows: clumps_min such bodies in every home system
  pattern      TEXT NOT NULL CHECK (pattern IN ('per_player','scattered','centre','edge','contested')),
  chance_pct   INTEGER NOT NULL DEFAULT 100,
  coverage_pct INTEGER NOT NULL DEFAULT 0 CHECK (coverage_pct BETWEEN 0 AND 100),
                                       -- sphere planet terrain: share of land tiles covered;
                                       -- 0: derive from clumps and sizes; ignored on flat maps
  clumps_min   INTEGER NOT NULL DEFAULT 1,
  clumps_max   INTEGER NOT NULL DEFAULT 1,
  size_min     INTEGER NOT NULL DEFAULT 1,
  size_max     INTEGER NOT NULL DEFAULT 1,
  start_min_dist INTEGER NOT NULL DEFAULT 0,  -- tiles from a player start
  start_max_dist INTEGER NOT NULL DEFAULT 0
) STRICT;

-- Task 77: the brushes an ascended player paints a planet it brought to life with. A stroke
-- (`paint` order) lays the brush's terrain on every tile within `radius` of the point, sets the
-- tiles' heights by `height_op` (dome toward `height` at the centre, falling to the tile's
-- height at the rim) and puts the brush's node at the centre. Ground terrain without a height
-- op (biomes, deposits) paints land tiles only.
CREATE TABLE life_brush (
  id           INTEGER PRIMARY KEY REFERENCES def(id),        -- def.kind 'brush'
  family       TEXT NOT NULL CHECK (family IN ('land','water','elevation','biome','deposit')),
  terrain_id   INTEGER REFERENCES terrain(id),                -- laid on the disc; NULL keeps it
  node_type_id INTEGER REFERENCES et_node(entity_type_id),    -- a deposit set at the centre
  height_op    TEXT NOT NULL DEFAULT 'keep' CHECK (height_op IN ('keep','set','raise','lower')),
  height       INTEGER NOT NULL DEFAULT 0 CHECK (height BETWEEN 0 AND 255), -- life.sea_height is sea level
  radius       INTEGER NOT NULL CHECK (radius BETWEEN 500 AND 64000),        -- milli-tiles
  CHECK (terrain_id IS NOT NULL OR node_type_id IS NOT NULL OR height_op <> 'keep')
) STRICT;

-- Game-setup options (start age, end age, pop limit, tech cost, rush rule …).
CREATE TABLE match_option (
  key     TEXT PRIMARY KEY,
  name    TEXT NOT NULL,
  default_value TEXT NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE match_option_choice (
  option_key TEXT NOT NULL REFERENCES match_option(key),
  value      TEXT NOT NULL,
  name       TEXT NOT NULL,
  sort       INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (option_key, value)
) STRICT, WITHOUT ROWID;

CREATE TABLE victory (
  id   INTEGER PRIMARY KEY REFERENCES def(id),
  rule TEXT NOT NULL CHECK (rule IN ('conquest','capital','territory','wonder','economic','score','time','tech_race')),
  threshold   INTEGER NOT NULL DEFAULT 0,
  timer_ticks INTEGER NOT NULL DEFAULT 0
) STRICT;

-- ── A13. Computer opponents ─────────────────────────────────────────────────
-- A computer player issues the same orders as a human through the order book.
-- Personality and skill are data; the decision code is shared by all profiles.
CREATE TABLE ai_profile (
  key   TEXT PRIMARY KEY,              -- balanced | rusher | builder | raider | turtle | explorer
  name  TEXT NOT NULL,
  descr TEXT NOT NULL DEFAULT ''
) STRICT, WITHOUT ROWID;

-- Tunable weights read by the decision code. Unknown keys are a data error.
CREATE TABLE ai_weight_key (
  key  TEXT PRIMARY KEY,               -- 'econ.worker_target_pct','mil.attack_ratio_pct','tech.age_priority' …
  default_value INTEGER NOT NULL,
  note TEXT NOT NULL DEFAULT ''
) STRICT, WITHOUT ROWID;

CREATE TABLE ai_profile_weight (
  profile_key TEXT NOT NULL REFERENCES ai_profile(key),
  weight_key  TEXT NOT NULL REFERENCES ai_weight_key(key),
  value       INTEGER NOT NULL,
  PRIMARY KEY (profile_key, weight_key)
) STRICT, WITHOUT ROWID;

-- Opening book: an ordered list of steps followed until it runs out or the
-- player is attacked; after that the general planner takes over.
CREATE TABLE ai_opening_step (
  profile_key TEXT NOT NULL REFERENCES ai_profile(key),
  seq         INTEGER NOT NULL,
  action      TEXT NOT NULL CHECK (action IN ('train','construct','research','assign_workers','scout','found_city')),
  subject_def_id INTEGER REFERENCES def(id),
  count       INTEGER NOT NULL DEFAULT 1,   -- have at least this many (existing + queued)
  blocking    INTEGER NOT NULL DEFAULT 1,   -- wait for resources instead of skipping
  PRIMARY KEY (profile_key, seq)
) STRICT, WITHOUT ROWID;

-- Skill level. Honest limits first (speed, attention); bonuses only at the top.
CREATE TABLE ai_difficulty (
  key   TEXT PRIMARY KEY,
  name  TEXT NOT NULL,
  rank  INTEGER NOT NULL UNIQUE,
  think_interval_ticks INTEGER NOT NULL,  -- how often the planner runs
  orders_per_minute    INTEGER NOT NULL,  -- action budget
  reaction_ticks       INTEGER NOT NULL,  -- from a new threat to the answer, noticing included
  -- Task 182: ticks between a construction, research, age advance or new city becoming
  -- affordable and the order for it; each decision draws a seeded spread of +-50 %.
  decision_ticks       INTEGER NOT NULL DEFAULT 0 CHECK (decision_ticks >= 0),
  mistake_pct          INTEGER NOT NULL DEFAULT 0, -- chance to pick the 2nd-best option
  uses_formations      INTEGER NOT NULL DEFAULT 1,
  uses_abilities       INTEGER NOT NULL DEFAULT 1,
  retreats             INTEGER NOT NULL DEFAULT 1,
  income_bonus_pct     INTEGER NOT NULL DEFAULT 0, -- applied as an ordinary modifier (below)
  sees_all             INTEGER NOT NULL DEFAULT 0, -- ignores fog of war
  -- The 'handicap' technology the host grants a player of this difficulty at
  -- setup; its income.* modifiers must equal income_bonus_pct (validator).
  handicap_tech_id     INTEGER REFERENCES tech(id),
  -- Task 67: how hard the military presses (a learner must be able to win at
  -- the lowest levels). No attack or raid on enemy towns before grace_ticks;
  -- the first wave holds at most first_wave_max units (0 = no limit) and the
  -- limit grows by wave_growth_per_hour units per game hour after the grace;
  -- the army stays within army_vs_enemy_pct of the enemy army it has seen
  -- (0 = no limit); economy_pct of the profile's workers are kept (an honest
  -- limit of attention: fewer hands, a smaller economy).
  grace_ticks          INTEGER NOT NULL DEFAULT 0 CHECK (grace_ticks >= 0),
  first_wave_max       INTEGER NOT NULL DEFAULT 0 CHECK (first_wave_max >= 0),
  wave_growth_per_hour INTEGER NOT NULL DEFAULT 0 CHECK (wave_growth_per_hour >= 0),
  army_vs_enemy_pct    INTEGER NOT NULL DEFAULT 0 CHECK (army_vs_enemy_pct >= 0),
  economy_pct          INTEGER NOT NULL DEFAULT 100 CHECK (economy_pct BETWEEN 1 AND 100)
) STRICT, WITHOUT ROWID;

-- Order vocabulary. `needs` names the et_* component the executor must have.
CREATE TABLE order_kind (
  key    TEXT PRIMARY KEY,
  needs  TEXT NOT NULL DEFAULT '',     -- '', 'movement','weapon','builder','harvester','healer','trader','container','producer','energy','gather_site','colony','market'
  target TEXT NOT NULL CHECK (target IN ('none','point','entity','def','entity_or_point')),
  note   TEXT NOT NULL DEFAULT '',
  -- the et_sound event a unit says when given an order of this kind (task 125); '' says none
  line   TEXT NOT NULL DEFAULT '' CHECK (line IN ('','move','attack','build'))
) STRICT, WITHOUT ROWID;

-- ════════════════════════════════════════════════════════════════════════════
-- PART B — STATE (one database file per saved match)
-- ════════════════════════════════════════════════════════════════════════════
--
-- A save file holds PART B only. Definition ids (`*_id` columns that name a
-- definition) are the ids of the rules database named by `match.rules_version`
-- and `match.rules_fingerprint`; the save does not repeat the rules, and a save
-- from other rules is refused. The REFERENCES to PART A tables document that
-- link; the writer connection does not enforce them.
--
-- Conventions:
--   * a position is four columns `<p>_x, <p>_y, <p>_face, <p>_body` (milli-tiles,
--     cube face, body id; NULL together when optional);
--   * unsigned 64-bit simulation values (ticks, the random generator state, ids)
--     are stored as the same 64 bits read as a signed integer;
--   * grids (terrain, territory winners) are run-length encoded blobs of
--     little-endian LEB128 (value, run) pairs; explored bits are raw u64 words;
--   * `entity.move_remainder` is decimal text (a 128-bit integer).
-- The tick loop never runs SQL; `rom-save` writes and reads these tables
-- between ticks.

CREATE TABLE match (
  id               INTEGER PRIMARY KEY CHECK (id = 1),
  format           INTEGER NOT NULL,         -- layout version of this part of the schema
  rules_version    TEXT NOT NULL,            -- schema_meta 'rules_version' of the rules used
  rules_fingerprint TEXT NOT NULL,           -- hex digest of the loaded rules; must match on load
  seed             INTEGER NOT NULL,
  map_style        TEXT NOT NULL DEFAULT '', -- map_style key, for display and a rebuild
  speed_pct        INTEGER NOT NULL DEFAULT 100,  -- game speed: ticks per real second = 20 × speed_pct / 100
  tick             INTEGER NOT NULL,
  next_entity_id   INTEGER NOT NULL,
  next_order_id    INTEGER NOT NULL,
  rng_state        INTEGER NOT NULL,
  transits_done    INTEGER NOT NULL,         -- completed route legs
  ownable_tiles    INTEGER NOT NULL,         -- ground tiles eligible for the territory victory
  viewer_slots     INTEGER NOT NULL,         -- length of the per-entity viewer list
  elimination      TEXT NOT NULL CHECK (elimination IN ('conquest','capital','sudden_death')),
  outcome_team     INTEGER,                  -- the first completed victory, all three or none
  outcome_rule     TEXT,
  outcome_tick     INTEGER,
  stat_trade_trips INTEGER NOT NULL,
  stat_cities_captured INTEGER NOT NULL,
  stat_orders_done INTEGER NOT NULL,
  stat_orders_failed INTEGER NOT NULL,
  stat_orders_cancelled INTEGER NOT NULL,
  stat_orders_no_path INTEGER NOT NULL,
  stat_orders_unsupported INTEGER NOT NULL,
  stat_orders_no_slot INTEGER NOT NULL,
  stat_orders_target_gone INTEGER NOT NULL,
  city_area        TEXT NOT NULL DEFAULT 'on' CHECK (city_area IN ('on','off')), -- the setup option of task 158: 'off' lets buildings of the city area stand anywhere in the borders (format 22)
  gather_rate      INTEGER NOT NULL DEFAULT 100 CHECK (gather_rate IN (100,50,25,10,5,2,1)), -- the setup option of task 159: percent of every income drawn from the world (format 24; 1 % since task 183)
  research_time    INTEGER NOT NULL DEFAULT 100 CHECK (research_time IN (10,20,50,100,200,400,500,1000,2000,10000)), -- the setup option of task 159: percent of every research's time (format 24; 10, 20, 50 and 500 since task 166, 10 000 since task 183)
  curfew           TEXT NOT NULL DEFAULT '', -- the setup option of task 184: the weekly curfew roster in UTC as the setup spells it ('mon-fri 22:00-07:00; sat,sun 00:00-10:00'); '' for none (format 30)
  curfew_on        INTEGER NOT NULL DEFAULT 0 CHECK (curfew_on IN (0,1)), -- 1 while a curfew is in force: switched by the match leader's journalled entry (task 184, format 30)
  cooperative_building INTEGER NOT NULL DEFAULT 0 CHECK (cooperative_building IN (0,1)), -- the setup option of task 192: 1 lets builders raise buildings in an ally's territory, for the ally (format 32)
  fixed_teams      INTEGER NOT NULL DEFAULT 0 CHECK (fixed_teams IN (0,1)), -- the setup option of task 196: 1 forbids switching teams during the match (format 33)
  open_world       INTEGER NOT NULL DEFAULT 0 CHECK (open_world IN (0,1)), -- the setup option of task 260: 1 makes free slots dormant players, resets a defeated player's slot and never ends the match (format 45)
  CHECK ((outcome_team IS NULL) = (outcome_rule IS NULL) AND (outcome_rule IS NULL) = (outcome_tick IS NULL))
) STRICT;

-- The match setup the caller wants back on load (map size, number of players,
-- options chosen on the setup screen); keys are the caller's.
CREATE TABLE match_setting (
  option_key TEXT PRIMARY KEY,
  value      TEXT NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE match_victory (            -- enabled victory rule families
  rule TEXT PRIMARY KEY
) STRICT, WITHOUT ROWID;

-- ── A13. Star catalogue ─────────────────────────────────────────────────────
-- Real stars at their real places (docs/world-model.md "Real sky"). A match takes a connected
-- region of this table as its star systems. Generated by db/content/generate.py from published
-- catalogue values (docs/database.md "Star catalogue"); positions are never invented.
CREATE TABLE constellation (
  id       INTEGER PRIMARY KEY,
  abbr     TEXT NOT NULL UNIQUE,        -- IAU three-letter abbreviation
  name     TEXT NOT NULL UNIQUE,        -- IAU name, Latin
  genitive TEXT NOT NULL                -- used in Bayer designations: "Alpha Lyrae"
) STRICT;

-- Star clusters (task 162): the catalogue's stars grouped into clusters of a few systems each,
-- which the cluster view shows on their own, placed on the galactic disk for the quadrant and
-- galaxy views (docs/database.md "Star catalogue", docs/world-model.md "Five zoom levels").
-- Generated by db/content/stars.py `cluster()`; display only, nothing in the simulation reads it.
CREATE TABLE star_cluster (
  id   INTEGER PRIMARY KEY,               -- in order of the centre's distance from the Sun
  name TEXT NOT NULL UNIQUE,              -- "<star> group" after its leading named star, or a
                                          -- traditional open-cluster name ("Pleiades", "Hyades")
  x    INTEGER NOT NULL,                  -- place on the galactic disk, map units: the centre's
  y    INTEGER NOT NULL                   -- galactic longitude (x toward 0, y toward 90 degrees)
                                          -- at its map distance from the Sun, latitude dropped;
                                          -- moved outward along that ray where clusters overlap
) STRICT;

CREATE TABLE star (
  id               INTEGER PRIMARY KEY,
  hip              INTEGER NOT NULL UNIQUE,  -- Hipparcos catalogue number
  name             TEXT NOT NULL UNIQUE,     -- IAU proper name, or the Bayer or catalogue name
  designation      TEXT NOT NULL,            -- Bayer designation (Latin) or catalogue number
  constellation_id INTEGER NOT NULL REFERENCES constellation(id),
  ra_mdeg          INTEGER NOT NULL CHECK (ra_mdeg BETWEEN 0 AND 359999),    -- right ascension, J2000, milli-degrees
  dec_mdeg         INTEGER NOT NULL CHECK (dec_mdeg BETWEEN -90000 AND 90000), -- declination, milli-degrees
  dist_cly         INTEGER NOT NULL CHECK (dist_cly > 0),                    -- distance from the Sun, 1/100 light-year
  x                INTEGER NOT NULL,         -- map position computed from the three values above
  y                INTEGER NOT NULL,         -- (direction exact, distance compressed), abstract units
  z                INTEGER NOT NULL,
  glon_mdeg        INTEGER NOT NULL CHECK (glon_mdeg BETWEEN 0 AND 359999), -- galactic longitude seen from
                                             -- the Sun, milli-degrees, from ra/dec (task 89: quadrants)
  cluster_id       INTEGER NOT NULL REFERENCES star_cluster(id) -- the cluster it belongs to (task 162)
) STRICT;
CREATE INDEX star_by_constellation ON star(constellation_id);
CREATE INDEX star_by_cluster ON star(cluster_id);

-- The usual stick figure of a constellation: lines between member stars, star_a < star_b.
CREATE TABLE constellation_line (
  constellation_id INTEGER NOT NULL REFERENCES constellation(id),
  star_a           INTEGER NOT NULL REFERENCES star(id),
  star_b           INTEGER NOT NULL REFERENCES star(id),
  PRIMARY KEY (star_a, star_b),
  CHECK (star_a < star_b)
) STRICT, WITHOUT ROWID;

-- The universe (world-model.md): star systems on a star map, the bodies in
-- each system, and the routes between systems. Empty for a one-map match.
CREATE TABLE star_system (
  id   INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  x    INTEGER NOT NULL,                -- star map position, abstract units (equatorial frame, the Sun at 0,0,0)
  y    INTEGER NOT NULL,
  z    INTEGER NOT NULL DEFAULT 0,      -- toward the north celestial pole
  star_id INTEGER REFERENCES star(id),  -- the catalogue star this system is
  constellation TEXT NOT NULL DEFAULT '', -- its constellation, for labels
  cluster_id INTEGER REFERENCES star_cluster(id) -- its star's cluster (task 162); NULL for the
                                        -- celestial home and a system without a catalogue star
) STRICT;

-- The stick figure of a constellation inside this match: pairs of systems whose catalogue
-- stars the figure joins (both stars are in the match). Display only.
CREATE TABLE star_figure (
  system_a INTEGER NOT NULL REFERENCES star_system(id),
  system_b INTEGER NOT NULL REFERENCES star_system(id),
  PRIMARY KEY (system_a, system_b),
  CHECK (system_a < system_b)
) STRICT, WITHOUT ROWID;

CREATE TABLE body (
  id               INTEGER PRIMARY KEY,
  system_id        INTEGER NOT NULL REFERENCES star_system(id),
  kind             TEXT NOT NULL REFERENCES body_kind(key),
  name             TEXT NOT NULL,
  orbit_radius     INTEGER NOT NULL CHECK (orbit_radius >= 0),
  orbit_angle_mdeg INTEGER NOT NULL CHECK (orbit_angle_mdeg BETWEEN 0 AND 359999),
  n                INTEGER CHECK (n >= 4),                       -- habitable, and the celestial planet (task 232): cube face size N
  home_race_id     INTEGER REFERENCES faction(id),               -- habitable only
  node_entity_type_id INTEGER REFERENCES et_node(entity_type_id), -- resource only; NULL for a
                                        -- body the good created (task 233), which yields nothing
  CHECK (kind IN ('habitable','celestial') OR n IS NULL),
  CHECK (kind <> 'habitable' OR n IS NOT NULL),
  CHECK (home_race_id IS NULL OR kind = 'habitable'),
  CHECK (kind = 'resource' OR node_entity_type_id IS NULL)
) STRICT;
CREATE INDEX body_by_system ON body(system_id);

-- Task 77: the dormant surface each resource body was given before play (a cube of barren
-- ground, no deposits), and the bodies an ascended player brought to life. A living body is a
-- habitable `body` row with a `surface`; its painted heights are kept here.
CREATE TABLE body_dormant (
  body_id    INTEGER PRIMARY KEY REFERENCES body(id),
  n          INTEGER NOT NULL CHECK (n >= 4),
  terrain_id INTEGER NOT NULL REFERENCES terrain(id)
) STRICT;

CREATE TABLE body_life (
  body_id    INTEGER PRIMARY KEY REFERENCES body(id),
  player_id  INTEGER NOT NULL,            -- player.id of the ascended player that brought it
  since_tick INTEGER NOT NULL,
  strokes    INTEGER NOT NULL,            -- paint strokes applied so far
  heights    BLOB NOT NULL,               -- one height 0..255 per tile, RLE like surface.terrain
  generations INTEGER NOT NULL DEFAULT 0  -- times generated at random (task 258, format 44)
) STRICT;

CREATE TABLE route (
  system_a INTEGER NOT NULL REFERENCES star_system(id),
  system_b INTEGER NOT NULL REFERENCES star_system(id),
  length   INTEGER NOT NULL CHECK (length > 0),
  PRIMARY KEY (system_a, system_b),
  CHECK (system_a < system_b)
) STRICT, WITHOUT ROWID;

-- Every surface that has been generated: a planet's cube sphere, a system's
-- flat plane, or the one flat map of a match without a universe. The grids are
-- run-length encoded; the path-search state of the surface is in the path_* tables.
CREATE TABLE surface (
  body_id   INTEGER PRIMARY KEY,         -- body.id (0 for a one-map match)
  shape     TEXT NOT NULL CHECK (shape IN ('flat','cube')),
  width     INTEGER NOT NULL,            -- terrain storage, tiles
  height    INTEGER NOT NULL,
  n         INTEGER,                     -- cube: tiles along a face edge
  terrain   BLOB NOT NULL,               -- one terrain definition id per tile, RLE
  territory BLOB NOT NULL,               -- winning emitter entity id per tile (0 = none), RLE
  path_next_request INTEGER NOT NULL,
  path_generation   INTEGER NOT NULL,
  path_searches INTEGER NOT NULL,
  path_nodes    INTEGER NOT NULL,
  path_repaths  INTEGER NOT NULL
) STRICT;

CREATE TABLE surface_touched (          -- tiles newly seen this tick, in order
  body_id INTEGER NOT NULL,
  seq     INTEGER NOT NULL,
  tile    INTEGER NOT NULL,
  PRIMARY KEY (body_id, seq)
) STRICT, WITHOUT ROWID;

CREATE TABLE surface_stain (            -- task 80: where buildings and units were destroyed, oldest first
  body_id   INTEGER NOT NULL,
  seq       INTEGER NOT NULL,
  entity_id INTEGER NOT NULL,            -- the id the destroyed entity had
  type_id   INTEGER NOT NULL,            -- entity_type.id
  owner_id  INTEGER NOT NULL,            -- player.id
  x INTEGER NOT NULL, y INTEGER NOT NULL, face INTEGER NOT NULL,
  radius    INTEGER NOT NULL,            -- milli-tiles
  tick      INTEGER NOT NULL,            -- destroyed at; gone world.stain_days x world.day_ticks later
  PRIMARY KEY (body_id, seq)
) STRICT, WITHOUT ROWID;

CREATE TABLE path_request (             -- queued searches, front first
  body_id INTEGER NOT NULL,
  seq     INTEGER NOT NULL,
  id      INTEGER NOT NULL,
  class   INTEGER NOT NULL,              -- movement class id
  start_face INTEGER NOT NULL, start_x INTEGER NOT NULL, start_y INTEGER NOT NULL,
  goal_face  INTEGER NOT NULL, goal_x  INTEGER NOT NULL, goal_y  INTEGER NOT NULL,
  PRIMARY KEY (body_id, seq)
) STRICT, WITHOUT ROWID;

CREATE TABLE path_waiter (              -- walkers waiting for a request
  body_id INTEGER NOT NULL,
  request_seq INTEGER NOT NULL,
  seq     INTEGER NOT NULL,
  entity_id INTEGER NOT NULL,
  order_id  INTEGER NOT NULL,
  PRIMARY KEY (body_id, request_seq, seq)
) STRICT, WITHOUT ROWID;

CREATE TABLE path_search (              -- the search in progress, if any
  body_id INTEGER PRIMARY KEY,
  request INTEGER NOT NULL,
  target  INTEGER NOT NULL,
  anchor_face INTEGER NOT NULL, anchor_x INTEGER NOT NULL, anchor_y INTEGER NOT NULL,
  best_distance INTEGER NOT NULL,
  best_tile INTEGER NOT NULL,
  expanded  INTEGER NOT NULL,
  generation INTEGER NOT NULL
) STRICT;

CREATE TABLE path_open (                -- open list, ascending
  body_id INTEGER NOT NULL,
  seq     INTEGER NOT NULL,
  f       INTEGER NOT NULL,
  g       INTEGER NOT NULL,
  tile    INTEGER NOT NULL,
  PRIMARY KEY (body_id, seq)
) STRICT, WITHOUT ROWID;

CREATE TABLE path_node (                -- visited tiles of the search
  body_id INTEGER NOT NULL,
  tile    INTEGER NOT NULL,
  g       INTEGER NOT NULL,
  parent  INTEGER NOT NULL,
  h       INTEGER NOT NULL,
  closed  INTEGER NOT NULL CHECK (closed IN (0,1)),
  PRIMARY KEY (body_id, tile)
) STRICT, WITHOUT ROWID;

CREATE TABLE player (
  id         INTEGER PRIMARY KEY,        -- 0 = nature / neutral
  slot       INTEGER NOT NULL UNIQUE,
  name       TEXT NOT NULL,
  controller TEXT NOT NULL CHECK (controller IN ('human','ai','remote','nature')),
  ai_profile TEXT NOT NULL DEFAULT '',
  color      INTEGER NOT NULL DEFAULT 0,
  team       INTEGER NOT NULL DEFAULT 0,
  faction_id INTEGER NOT NULL REFERENCES faction(id),
  age_id     INTEGER NOT NULL REFERENCES age(id),
  home_body_id INTEGER,                  -- home planet; NULL = none recorded
  capital_entity_id INTEGER,             -- first founded city
  status     TEXT NOT NULL DEFAULT 'playing' CHECK (status IN ('playing','defeated','won','ascended','dormant')), -- 'dormant': a free slot of an open world (task 260, format 45)
  land_owned INTEGER,                    -- land tiles owned (territory victory)
  owned_tiles INTEGER,                   -- tiles owned over all surfaces
  hold_team  INTEGER,                    -- enemy team occupying the capital, and since when
  hold_start INTEGER,
  kills      INTEGER,                    -- enemy kills credited / combat deaths (match statistics)
  losses     INTEGER,
  -- Task 76: the faction the player started with (restored on descent), the tick of its
  -- current ascension (NULL while it is material) and how many times it has ascended.
  origin_faction_id INTEGER REFERENCES faction(id),
  ascended_tick INTEGER,
  ascensions INTEGER NOT NULL DEFAULT 0 CHECK (ascensions >= 0),
  CHECK ((hold_team IS NULL) = (hold_start IS NULL)),
  CHECK ((status = 'ascended') = (ascended_tick IS NOT NULL))
) STRICT;

-- A computer player's memory (plans, known enemy positions, army groups),
-- serialised by the computer-player crate; the save stores the bytes as given.
CREATE TABLE player_ai_state (
  player_id  INTEGER PRIMARY KEY REFERENCES player(id),
  profile_key TEXT NOT NULL,             -- ai_profile.key
  difficulty_key TEXT NOT NULL,          -- ai_difficulty.key
  version    INTEGER NOT NULL,           -- format version of data, the AI crate's own
  rng_state  INTEGER NOT NULL,           -- the computer player's own random generator
  opening_seq INTEGER NOT NULL,          -- index of the current opening-book step
  data       BLOB NOT NULL
) STRICT;

CREATE TABLE player_resource (
  player_id   INTEGER NOT NULL REFERENCES player(id),
  resource_id INTEGER NOT NULL REFERENCES resource(id),
  amount      INTEGER NOT NULL,
  PRIMARY KEY (player_id, resource_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE player_tech (
  player_id INTEGER NOT NULL REFERENCES player(id),
  tech_id   INTEGER NOT NULL REFERENCES tech(id),
  times     INTEGER NOT NULL,
  PRIMARY KEY (player_id, tech_id)
) STRICT, WITHOUT ROWID;

-- Open worlds (task 260, format 45): the start site planned for every slot when the map was
-- made, in player order; the record each slot that may be dormant starts from (its team and
-- age, with its resources and technologies below); and the ascended wins, which an open world
-- records instead of ending. Empty in other matches.
CREATE TABLE open_world_site (
  player_id INTEGER PRIMARY KEY REFERENCES player(id),
  site_x    INTEGER NOT NULL,
  site_y    INTEGER NOT NULL,
  site_face INTEGER NOT NULL,
  site_body INTEGER NOT NULL
) STRICT;

CREATE TABLE open_world_slot (
  player_id  INTEGER PRIMARY KEY REFERENCES player(id),
  team       INTEGER NOT NULL,
  faction_id INTEGER NOT NULL REFERENCES faction(id),
  age_id     INTEGER NOT NULL REFERENCES age(id)
) STRICT;

CREATE TABLE open_world_slot_resource (
  player_id   INTEGER NOT NULL REFERENCES open_world_slot(player_id),
  resource_id INTEGER NOT NULL REFERENCES resource(id),
  amount      INTEGER NOT NULL,
  PRIMARY KEY (player_id, resource_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE open_world_slot_tech (
  player_id INTEGER NOT NULL REFERENCES open_world_slot(player_id),
  tech_id   INTEGER NOT NULL REFERENCES tech(id),
  times     INTEGER NOT NULL,
  PRIMARY KEY (player_id, tech_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE open_world_win (
  seq       INTEGER PRIMARY KEY,         -- the order the wins were reached in
  player_id INTEGER NOT NULL REFERENCES player(id),
  tick      INTEGER NOT NULL
) STRICT;

-- Suspension (task 264, format 46): the players the server suspended, frozen and protected
-- until it lifts the suspension. Empty while nobody is suspended.
CREATE TABLE player_suspended (
  player_id INTEGER PRIMARY KEY REFERENCES player(id)
) STRICT;

CREATE TABLE income_remainder (         -- fractional income carried between ticks
  player_id   INTEGER NOT NULL REFERENCES player(id),
  resource_id INTEGER NOT NULL REFERENCES resource(id),
  remainder   INTEGER NOT NULL,
  PRIMARY KEY (player_id, resource_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE gather_remainder (         -- gathered income below one unit at a gathering rate under 100 %, in hundredths (task 159, format 24)
  player_id   INTEGER NOT NULL REFERENCES player(id),
  resource_id INTEGER NOT NULL REFERENCES resource(id),
  remainder   INTEGER NOT NULL CHECK (remainder BETWEEN 1 AND 99),
  PRIMARY KEY (player_id, resource_id)
) STRICT, WITHOUT ROWID;

-- Market prices away from rest (task 107): `pressure` is in hundredths of a lot, positive
-- after buying, negative after selling; it drifts back to 0. Rows only where it is not 0.
CREATE TABLE market_pressure (
  player_id   INTEGER NOT NULL REFERENCES player(id),
  resource_id INTEGER NOT NULL REFERENCES resource(id),
  pressure    INTEGER NOT NULL,
  PRIMARY KEY (player_id, resource_id)
) STRICT, WITHOUT ROWID;

-- First contact (task 130, format 18): `player_id` (or its team) has seen a unit or building of
-- `other_id`, or known one of its buildings by a survey. One way: the other may not have met it.
CREATE TABLE player_contact (
  player_id INTEGER NOT NULL REFERENCES player(id),
  other_id  INTEGER NOT NULL REFERENCES player(id),
  PRIMARY KEY (player_id, other_id)
) STRICT, WITHOUT ROWID;

-- An enemy capital as a player knows it (task 130, format 18): the level (1 its star system,
-- 2 its planet, 3 the city), the city and where it stood when last known. Own and allied
-- capitals are always known in full and have no row.
CREATE TABLE capital_known (
  player_id INTEGER NOT NULL REFERENCES player(id),
  owner_id  INTEGER NOT NULL REFERENCES player(id),
  level     INTEGER NOT NULL CHECK (level BETWEEN 1 AND 3),
  city_id   INTEGER NOT NULL,
  pos_x     INTEGER NOT NULL,              -- milli-tiles
  pos_y     INTEGER NOT NULL,
  pos_face  INTEGER NOT NULL CHECK (pos_face BETWEEN 0 AND 5),
  pos_body  INTEGER NOT NULL,
  PRIMARY KEY (player_id, owner_id)
) STRICT, WITHOUT ROWID;

-- Switching teams during a match (task 196, format 33). A standing request to join a team: who
-- asks, the team asked and the tick it was made; it expires after `team.request_ticks`.
CREATE TABLE team_request (
  player_id INTEGER PRIMARY KEY REFERENCES player(id),
  team      INTEGER NOT NULL CHECK (team > 0),
  tick      INTEGER NOT NULL
) STRICT;

-- The members of the team asked who declined a standing request (task 196, format 33).
CREATE TABLE team_request_declined (
  player_id INTEGER NOT NULL REFERENCES team_request(player_id),
  member_id INTEGER NOT NULL REFERENCES player(id),
  PRIMARY KEY (player_id, member_id)
) STRICT, WITHOUT ROWID;

-- A player's capital move and its cooldown (task 221, format 34): the city that becomes the
-- capital, the tick the order was given and the tick it moves (all NULL when no move is under
-- way), and the tick from which the next move may be ordered (0 for any time).
CREATE TABLE capital_move (
  player_id  INTEGER PRIMARY KEY REFERENCES player(id),
  city_id    INTEGER,
  since_tick INTEGER,
  ends_tick  INTEGER,
  ready_tick INTEGER NOT NULL DEFAULT 0,
  CHECK ((city_id IS NULL) = (since_tick IS NULL) AND (city_id IS NULL) = (ends_tick IS NULL))
) STRICT;

-- The path of an ascended player (task 232, format 37): the side it chose on ascending and its
-- avatar on Empyrean (NULL in a world without the celestial planet's surface). A player that
-- descends or is defeated has no row. Task 233 (format 38): the good's progression (bodies
-- brought to life, created bodies brought to life, stars created) and the ticks its powers are
-- ready again.
CREATE TABLE ascended_path (
  player_id        INTEGER PRIMARY KEY REFERENCES player(id),
  side             TEXT NOT NULL CHECK (side IN ('good','evil')),
  avatar_entity_id INTEGER,
  terraformed      INTEGER NOT NULL DEFAULT 0 CHECK (terraformed >= 0),
  created_living   INTEGER NOT NULL DEFAULT 0 CHECK (created_living >= 0),
  stars            INTEGER NOT NULL DEFAULT 0 CHECK (stars >= 0),
  body_ready_tick  INTEGER NOT NULL DEFAULT 0,
  star_ready_tick  INTEGER NOT NULL DEFAULT 0,
  -- Task 234 (format 39): the evil's progression (cities, planets and star systems destroyed)
  -- and the ticks its powers are ready again.
  cities_destroyed  INTEGER NOT NULL DEFAULT 0 CHECK (cities_destroyed >= 0),
  planets_destroyed INTEGER NOT NULL DEFAULT 0 CHECK (planets_destroyed >= 0),
  systems_destroyed INTEGER NOT NULL DEFAULT 0 CHECK (systems_destroyed >= 0),
  city_ready_tick   INTEGER NOT NULL DEFAULT 0,
  planet_ready_tick INTEGER NOT NULL DEFAULT 0,
  system_ready_tick INTEGER NOT NULL DEFAULT 0,
  -- Task 235 (format 40): the tick the good may place a stellarator again.
  stellarator_ready_tick INTEGER NOT NULL DEFAULT 0,
  -- Task 252 (format 41): the tick the avatar's arrival grace ends on (0: none).
  grace_end_tick INTEGER NOT NULL DEFAULT 0
) STRICT;

-- The stellarators (task 235, format 40): each one's `entity` row is an ordinary building of the
-- neutral player; this row says who placed it and when. A link runs from the dialing stellarator,
-- belongs to the player that dialed `address` (a star system's address, 0 to 36^3 - 1: three
-- symbols 0-9A-Z), and opens at `open_tick` to the stellarator `to_id` of that system the
-- simulation chose; `to_id` is NULL while it dials. It closes by itself at `close_tick`.
CREATE TABLE stellarator (
  entity_id  INTEGER PRIMARY KEY,
  player_id  INTEGER NOT NULL,
  tick       INTEGER NOT NULL,
  -- Task 254 (format 42): which one on its planet, from 1 in the order placed; it numbers the name.
  ordinal    INTEGER NOT NULL DEFAULT 1 CHECK (ordinal >= 1)
) STRICT;

CREATE TABLE stellarator_link (
  from_id    INTEGER PRIMARY KEY REFERENCES stellarator(entity_id),
  to_id      INTEGER UNIQUE REFERENCES stellarator(entity_id),
  address    INTEGER NOT NULL CHECK (address >= 0 AND address < 46656),
  player_id  INTEGER NOT NULL,
  dial_tick  INTEGER NOT NULL,
  open_tick  INTEGER NOT NULL,
  close_tick INTEGER NOT NULL,
  CHECK ((to_id IS NULL OR from_id <> to_id) AND dial_tick <= open_tick AND open_tick <= close_tick)
) STRICT;

-- The addresses each player has found by a link that opened (task 235, format 40): its address
-- book, besides every address the Stellarator Survey shows.
CREATE TABLE stellarator_address (
  player_id  INTEGER NOT NULL,
  address    INTEGER NOT NULL CHECK (address >= 0 AND address < 46656),
  PRIMARY KEY (player_id, address)
) STRICT;

-- What the good path made (task 233, format 38): the planet bodies and the star systems
-- ascended players created during the match (their `body`, `star_system`, `route` and
-- `surface` rows are ordinary ones), and the dormant surface a created body is given (the
-- match's resource bodies' own, one row).
CREATE TABLE created_body (
  body_id   INTEGER PRIMARY KEY REFERENCES body(id),
  player_id INTEGER NOT NULL,            -- its creator
  tick      INTEGER NOT NULL
) STRICT;

CREATE TABLE created_star (
  system_id INTEGER PRIMARY KEY REFERENCES star_system(id),
  player_id INTEGER NOT NULL,            -- its creator
  tick      INTEGER NOT NULL,
  kind      INTEGER NOT NULL,            -- the star's kind, drawn at its creation; colours it
  reach     INTEGER NOT NULL CHECK (reach > 0) -- system units its plane is laid out for
) STRICT;

CREATE TABLE body_template (
  id         INTEGER PRIMARY KEY CHECK (id = 1),
  n          INTEGER NOT NULL CHECK (n >= 4),
  terrain_id INTEGER NOT NULL REFERENCES terrain(id)
) STRICT;

-- What the evil path destroyed (task 234, format 39). The cities, bodies and systems themselves
-- are gone from `entity`, `body`, `star_system`, `route` and `surface`, so these rows reference
-- none of them. A body lost with its system has `target` 0; ids are never given again.
CREATE TABLE destroyed_city (
  entity_id INTEGER PRIMARY KEY,         -- the city's id
  player_id INTEGER NOT NULL,            -- the ascended player that destroyed it
  owner_id  INTEGER NOT NULL,            -- whose city it was
  name      TEXT NOT NULL,
  x INTEGER NOT NULL, y INTEGER NOT NULL, face INTEGER NOT NULL, body_id INTEGER NOT NULL,
  tick      INTEGER NOT NULL
) STRICT;

CREATE TABLE destroyed_body (
  body_id          INTEGER PRIMARY KEY,
  player_id        INTEGER NOT NULL,
  tick             INTEGER NOT NULL,
  system_id        INTEGER NOT NULL,
  kind             TEXT NOT NULL CHECK (kind IN ('star','habitable','resource')),
  name             TEXT NOT NULL,
  orbit_radius     INTEGER NOT NULL,
  orbit_angle_mdeg INTEGER NOT NULL,
  target           INTEGER NOT NULL CHECK (target IN (0,1))
) STRICT;

CREATE TABLE destroyed_system (
  system_id  INTEGER PRIMARY KEY,
  player_id  INTEGER NOT NULL,
  tick       INTEGER NOT NULL,
  name       TEXT NOT NULL,
  x INTEGER NOT NULL, y INTEGER NOT NULL, z INTEGER NOT NULL,
  cluster_id INTEGER
) STRICT;

-- Timed effects in force on a player (task 221, format 34): the definition whose modifier rows
-- with a duration count (the capital lost) and the tick it ends.
CREATE TABLE player_effect (
  player_id INTEGER NOT NULL REFERENCES player(id),
  def_id    INTEGER NOT NULL,
  end_tick  INTEGER NOT NULL,
  PRIMARY KEY (player_id, def_id)
) STRICT, WITHOUT ROWID;

-- Former teammates whose grace time runs after a switch (task 196, format 33): neither harms the
-- other before `until_tick`. The lower id first.
CREATE TABLE team_grace (
  player_id  INTEGER NOT NULL REFERENCES player(id),
  other_id   INTEGER NOT NULL REFERENCES player(id),
  until_tick INTEGER NOT NULL,
  PRIMARY KEY (player_id, other_id),
  CHECK (player_id < other_id)
) STRICT, WITHOUT ROWID;

-- The last tick what one of two players owns damaged what the other owns (task 196, format 33):
-- computer players answer requests to join their team from it. The lower id first.
CREATE TABLE player_fight (
  player_id INTEGER NOT NULL REFERENCES player(id),
  other_id  INTEGER NOT NULL REFERENCES player(id),
  tick      INTEGER NOT NULL,
  PRIMARY KEY (player_id, other_id),
  CHECK (player_id < other_id)
) STRICT, WITHOUT ROWID;

-- How a match ends (task 117; docs/ascension.md "How a match ends"). The players people play,
-- from the setup: the match ends when every one of them is defeated, or when only they are left.
CREATE TABLE match_human (
  player_id INTEGER PRIMARY KEY REFERENCES player(id)
) STRICT;

-- The end of the match, once reached; at most one row.
CREATE TABLE match_end (
  id     INTEGER PRIMARY KEY CHECK (id = 1),
  tick   INTEGER NOT NULL,
  reason TEXT NOT NULL CHECK (reason IN ('no_human_left','last_standing','ascended_victory')),
  team   INTEGER,                        -- the remaining team of 'last_standing'
  player INTEGER,                        -- the winner of 'ascended_victory' (task 233, format 38)
  CHECK ((reason = 'last_standing') = (team IS NOT NULL)),
  CHECK ((reason = 'ascended_victory') = (player IS NOT NULL))
) STRICT;

-- What each player did, for the match report (task 117): counters updated where the event
-- happens. Kills, losses and ascensions are in `player`.
CREATE TABLE player_stat (
  player_id           INTEGER PRIMARY KEY REFERENCES player(id),
  spent               INTEGER NOT NULL,  -- resources paid for orders when given
  units_trained       INTEGER NOT NULL,
  buildings_completed INTEGER NOT NULL,
  cities_founded      INTEGER NOT NULL,
  cities_captured     INTEGER NOT NULL,
  cities_lost         INTEGER NOT NULL,
  techs_researched    INTEGER NOT NULL,
  peak_land           INTEGER NOT NULL,  -- most tiles owned at the end of a tick
  peak_army           INTEGER NOT NULL,  -- most fighters at the end of a tick
  defeated_tick       INTEGER,           -- when the player was defeated
  defeated_by         INTEGER,           -- the player that took its capital, if any
  CHECK (defeated_by IS NULL OR defeated_tick IS NOT NULL)
) STRICT;

CREATE TABLE player_gathered (          -- resources credited by income and trade
  player_id   INTEGER NOT NULL REFERENCES player(id),
  resource_id INTEGER NOT NULL REFERENCES resource(id),
  amount      INTEGER NOT NULL,
  PRIMARY KEY (player_id, resource_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE player_age_reached (       -- the first tick each age was held
  player_id INTEGER NOT NULL REFERENCES player(id),
  age_id    INTEGER NOT NULL REFERENCES age(id),
  tick      INTEGER NOT NULL,
  PRIMARY KEY (player_id, age_id)
) STRICT, WITHOUT ROWID;

-- One sample per player every `stats.history_period_ticks` (the report's charts).
CREATE TABLE player_history (
  tick      INTEGER NOT NULL,
  player_id INTEGER NOT NULL REFERENCES player(id),
  score     INTEGER NOT NULL,
  land      INTEGER NOT NULL,            -- tiles owned
  army      INTEGER NOT NULL,            -- fighters
  cities    INTEGER NOT NULL,
  stock     INTEGER NOT NULL,            -- sum of the resource stores
  age_id    INTEGER NOT NULL REFERENCES age(id),
  PRIMARY KEY (tick, player_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE victory_timer (            -- territory (and similar) timers per team
  victory_id INTEGER NOT NULL REFERENCES victory(id),
  team       INTEGER NOT NULL,
  end_tick   INTEGER NOT NULL,
  PRIMARY KEY (victory_id, team)
) STRICT, WITHOUT ROWID;

-- Fog of war per surface and player: explored bits (one per tile, 64 per word,
-- little-endian), remembered buildings, and the building index by tile.
CREATE TABLE player_vision (
  body_id   INTEGER NOT NULL,
  player_id INTEGER NOT NULL,
  explored  BLOB NOT NULL,
  PRIMARY KEY (body_id, player_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE vision_memory (
  body_id   INTEGER NOT NULL,
  player_id INTEGER NOT NULL,
  tile      INTEGER NOT NULL,            -- position tile of the building
  entity_id INTEGER NOT NULL,
  entity_type_id INTEGER NOT NULL,
  owner_id  INTEGER NOT NULL,
  pos_x INTEGER NOT NULL, pos_y INTEGER NOT NULL, pos_face INTEGER NOT NULL, pos_body INTEGER NOT NULL,
  facing    INTEGER NOT NULL DEFAULT 0,  -- task 147, format 21
  PRIMARY KEY (body_id, player_id, tile, entity_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE vision_building (
  body_id   INTEGER NOT NULL,
  tile      INTEGER NOT NULL,
  entity_id INTEGER NOT NULL,
  PRIMARY KEY (body_id, tile, entity_id)
) STRICT, WITHOUT ROWID;

-- What each entity currently reveals; the per-tile viewer counts are rebuilt from these.
CREATE TABLE vision_viewer (
  entity_id INTEGER NOT NULL,
  orbit     INTEGER NOT NULL CHECK (orbit IN (0,1)),  -- 1: the footprint of an orbiting ship below it
  body_id   INTEGER NOT NULL,
  tile      INTEGER NOT NULL,
  los       INTEGER NOT NULL,
  owner_id  INTEGER NOT NULL,
  PRIMARY KEY (entity_id, orbit)
) STRICT, WITHOUT ROWID;

CREATE TABLE entity (
  id             INTEGER PRIMARY KEY,
  location       TEXT NOT NULL DEFAULT 'map' CHECK (location IN ('map','transit')),
  entity_type_id INTEGER NOT NULL REFERENCES entity_type(id),
  owner_id       INTEGER NOT NULL REFERENCES player(id),
  body_id        INTEGER NOT NULL,       -- surface or system-plane position
  face           INTEGER NOT NULL CHECK (face BETWEEN 0 AND 5),
  x              INTEGER NOT NULL,       -- milli-tiles
  y              INTEGER NOT NULL,
  facing         INTEGER NOT NULL,
  hp             INTEGER NOT NULL,
  max_hp         INTEGER NOT NULL,
  los            INTEGER NOT NULL,
  stance_id      INTEGER NOT NULL REFERENCES stance(id),
  energy         INTEGER NOT NULL,
  energy_remainder INTEGER NOT NULL,
  heal_remainder INTEGER NOT NULL,
  neutralised    INTEGER NOT NULL CHECK (neutralised IN (0,1)),
  assimilation_until INTEGER,            -- tick a captured building finishes assimilation
  killer_id      INTEGER,                -- player credited with the kill
  build_progress INTEGER NOT NULL,       -- ticks done; -1 = complete
  move_remainder TEXT NOT NULL,
  gather_slots   INTEGER NOT NULL,
  work_site_id   INTEGER,                -- gather site this worker occupies
  container_id   INTEGER,                -- carried or kept inside
  city_id        INTEGER,                -- city whose economy this building belongs to
  idle_ticks     INTEGER NOT NULL,
  aim_id         INTEGER                 -- enemy a defence keeps firing at (format 4)
) STRICT;
CREATE INDEX entity_owner ON entity(owner_id, entity_type_id);
CREATE INDEX entity_body  ON entity(body_id);

-- A ship in transit between systems (location 'transit'); it stands on no surface.
CREATE TABLE entity_transit (
  entity_id   INTEGER PRIMARY KEY REFERENCES entity(id),
  origin      INTEGER NOT NULL,          -- system ids
  destination INTEGER NOT NULL,
  departed    INTEGER NOT NULL,
  arrives     INTEGER NOT NULL
) STRICT;

-- Routes a player has charted or had revealed (task 70): a voyage along a route the
-- player does not know is slowed by `space.charting_pct` and charts it on arrival.
CREATE TABLE player_route (
  player_id INTEGER NOT NULL REFERENCES player(id),
  system_a  INTEGER NOT NULL,            -- system ids, system_a < system_b
  system_b  INTEGER NOT NULL,
  PRIMARY KEY (player_id, system_a, system_b)
) STRICT, WITHOUT ROWID;

-- A ship in orbit retains its system-plane position in entity; this row records
-- its body and moving surface footprint. Shots retain the last fire-time target.
CREATE TABLE entity_orbit (
  entity_id INTEGER PRIMARY KEY REFERENCES entity(id),
  body_id INTEGER NOT NULL REFERENCES body(id),
  face INTEGER NOT NULL CHECK (face BETWEEN 0 AND 5),
  x INTEGER NOT NULL,
  y INTEGER NOT NULL,
  facing INTEGER NOT NULL CHECK (facing BETWEEN 0 AND 359), -- degrees (format 4: any heading)
  move_remainder INTEGER NOT NULL DEFAULT 0,
  last_shot_tick INTEGER,
  last_shot_face INTEGER CHECK (last_shot_face BETWEEN 0 AND 5),
  last_shot_x INTEGER,
  last_shot_y INTEGER,
  CHECK ((last_shot_tick IS NULL AND last_shot_face IS NULL AND last_shot_x IS NULL AND last_shot_y IS NULL)
      OR (last_shot_tick IS NOT NULL AND last_shot_face IS NOT NULL AND last_shot_x IS NOT NULL AND last_shot_y IS NOT NULL))
) STRICT;

CREATE TABLE entity_cooldown (          -- earliest tick each weapon can fire again
  entity_id INTEGER NOT NULL REFERENCES entity(id),
  weapon_id INTEGER NOT NULL,            -- weapon.id of the entity's type
  ready_tick INTEGER NOT NULL,
  PRIMARY KEY (entity_id, weapon_id)
) STRICT, WITHOUT ROWID;

-- A producer's rally point (order `set_rally`): units it trains walk to the
-- point, or to the entity (a harvester to a gather site it can work harvests there).
CREATE TABLE entity_rally (
  entity_id INTEGER PRIMARY KEY REFERENCES entity(id),
  target_entity_id INTEGER,
  x INTEGER, y INTEGER, face INTEGER, body INTEGER,
  CHECK ((target_entity_id IS NULL) = (x IS NOT NULL AND y IS NOT NULL AND face IS NOT NULL AND body IS NOT NULL))
) STRICT;

-- Membership of the simulation's entity sets: 'landed' (ship standing on a
-- planet), 'neutralised' and 'assimilating' (captured buildings), 'idle' and
-- 'dirty' (economy), 'awake' (units to check for separation next tick),
-- 'governor_paused' (an automated colony whose governor its owner paused; task 73),
-- 'trade_held' (a trader its player stopped: no automatic route until given one; task 223).
CREATE TABLE entity_flag (
  entity_id INTEGER NOT NULL,
  flag      TEXT NOT NULL CHECK (flag IN ('landed','neutralised','assimilating','idle','dirty','awake','governor_paused','trade_held')),
  PRIMARY KEY (entity_id, flag)
) STRICT, WITHOUT ROWID;

-- An aircraft that is not fully in the air (task 123, format 15): ticks it has climbed toward
-- its flight height, 0 = landed, up to its type's `et_movement.takeoff_ticks` (then it is
-- airborne and has no row). Taking off counts up, landing counts down.
CREATE TABLE entity_flight (
  entity_id INTEGER PRIMARY KEY,
  climbed   INTEGER NOT NULL CHECK (climbed >= 0)
) STRICT;

-- A unit in the air after a jump or a drop (task 169, format 26): where it took off and comes
-- down (a dropped unit falls onto `to`, which `from` repeats), the tick it took off, its ticks in
-- the air, and 1 for a fall from orbit.
CREATE TABLE entity_leap (
  entity_id INTEGER PRIMARY KEY,
  from_x INTEGER NOT NULL, from_y INTEGER NOT NULL, from_face INTEGER NOT NULL, from_body INTEGER NOT NULL,
  to_x   INTEGER NOT NULL, to_y   INTEGER NOT NULL, to_face   INTEGER NOT NULL, to_body   INTEGER NOT NULL,
  start  INTEGER NOT NULL,
  ticks  INTEGER NOT NULL CHECK (ticks > 0),
  dropped INTEGER NOT NULL CHECK (dropped IN (0,1))
) STRICT;

-- The tick a unit that jumped lately may jump again (task 169, format 26); no row once passed.
CREATE TABLE entity_jump_ready (
  entity_id  INTEGER PRIMARY KEY,
  ready_tick INTEGER NOT NULL
) STRICT;

-- A type change waiting for its unit (task 172, format 27): the unit stood where the new type
-- cannot and no tile it can stand on was within reach; it becomes `type_id` once it can.
CREATE TABLE entity_retype (
  entity_id INTEGER PRIMARY KEY,
  type_id   INTEGER NOT NULL
) STRICT;

-- A building in the air (task 170, format 28): the ticks it has climbed toward its flight height
-- (0 on the ground, up to `air.building_climb_ticks`), where it flies to and hovers (`goal_*`,
-- NULL when it hovers where it is), where it lands and its facing there (`land_*`, NULL when it
-- is not landing), and the movement carried to the next tick (milli-tiles times the tick rate).
-- Its position, hit points, queue and rally point are the entity's own rows.
-- Task 170b (format 29): `stage`, where it is: in the air over a planet, climbing to orbit, in a
-- planet's orbit (its `entity_orbit` row), coming down from orbit, in a system's plane, charging
-- a jump there, or between two systems (its `entity_transit` row); `stage_ticks`, the
-- ticks spent climbing, coming down or charging. Its goal and landing may lie on another body.
CREATE TABLE entity_lift (
  entity_id   INTEGER PRIMARY KEY,
  climbed     INTEGER NOT NULL CHECK (climbed >= 0),
  goal_x INTEGER, goal_y INTEGER, goal_face INTEGER, goal_body INTEGER,
  land_x INTEGER, land_y INTEGER, land_face INTEGER, land_body INTEGER,
  land_facing INTEGER CHECK (land_facing BETWEEN 0 AND 359),
  remainder   INTEGER NOT NULL CHECK (remainder >= 0),
  stage       TEXT NOT NULL DEFAULT 'air' CHECK (stage IN
                ('air','climbing','orbit','descending','space','charging','transit')),
  stage_ticks INTEGER NOT NULL DEFAULT 0 CHECK (stage_ticks >= 0)
) STRICT;

-- The pool of a shield (task 157, format 23): the points it holds now and the tick it last
-- took damage (it recharges `et_shield.recharge_delay_ticks` after that). Only shields whose
-- pool has been charged have a row.
CREATE TABLE entity_shield (
  entity_id INTEGER PRIMARY KEY,
  pool      INTEGER NOT NULL CHECK (pool >= 0),
  hit_tick  INTEGER NOT NULL CHECK (hit_tick >= 0)
) STRICT;

-- The grid of a drone operator (tasks 120 and 128, format 17): where its centre is (on the
-- operator's body), which way it faces (degrees clockwise from +x of its face), the slots holding
-- a drone (bit k for slot k), the ticks worked toward the next drone while below capacity, and the
-- drone flying from the operator to its slot (slot and position, NULL when none).
CREATE TABLE entity_drone_cloud (
  entity_id INTEGER PRIMARY KEY,
  body      INTEGER NOT NULL,
  face      INTEGER NOT NULL CHECK (face BETWEEN 0 AND 5),
  x         INTEGER NOT NULL,              -- milli-tiles
  y         INTEGER NOT NULL,
  facing    INTEGER NOT NULL CHECK (facing BETWEEN 0 AND 359),
  ready     INTEGER NOT NULL,              -- slot bits (64 slots at most, stored as signed)
  rebuild   INTEGER NOT NULL CHECK (rebuild >= 0),
  join_slot INTEGER CHECK (join_slot BETWEEN 0 AND 63),
  join_face INTEGER CHECK (join_face BETWEEN 0 AND 5),
  join_x    INTEGER,
  join_y    INTEGER
) STRICT;

-- A struck-down city held by an attacking team (task 67): the team and the tick
-- its hold began; the city falls to it after `city.capture_hold_ticks`.
CREATE TABLE city_siege (
  city_id INTEGER PRIMARY KEY REFERENCES entity(id),
  team    INTEGER NOT NULL,
  since   INTEGER NOT NULL
) STRICT;

-- Income contributed by an entity: its terms sum to the per-player rates.
CREATE TABLE income_term (
  entity_id   INTEGER NOT NULL,
  seq         INTEGER NOT NULL,
  player_id   INTEGER NOT NULL,
  resource_id INTEGER NOT NULL,
  amount      INTEGER NOT NULL,
  PRIMARY KEY (entity_id, seq)
) STRICT, WITHOUT ROWID;

-- THE ORDER BOOK. Everything a player (or AI) asks for is an order: a unit's
-- command queue and a building's production queue are the same table. Orders in
-- `place` 'queue' belong to an executor's queue (seq 0 = active); orders in
-- 'pending' were submitted and wait for the next tick boundary.
CREATE TABLE "order" (
  ord           INTEGER PRIMARY KEY,     -- row number within this save; children refer to it
  place         TEXT NOT NULL CHECK (place IN ('queue','pending')),
  seq           INTEGER NOT NULL,        -- position in the queue
  append        INTEGER NOT NULL DEFAULT 0 CHECK (append IN (0,1)),  -- pending: queue behind existing
  id            INTEGER NOT NULL,        -- order id
  player_id     INTEGER NOT NULL,
  executor_id   INTEGER NOT NULL,
  kind          TEXT NOT NULL REFERENCES order_kind(key),
  status        TEXT NOT NULL CHECK (status IN ('queued','active','blocked','done','cancelled','failed')),
  reason        TEXT NOT NULL DEFAULT '',  -- 'blocked' or 'failed' reason
  subject_def_id INTEGER,
  target_entity_id INTEGER,
  target_x INTEGER, target_y INTEGER, target_face INTEGER, target_body INTEGER,
  home_x INTEGER, home_y INTEGER, home_face INTEGER, home_body INTEGER,
  progress_ticks INTEGER NOT NULL,
  total_ticks   INTEGER,
  issued_tick   INTEGER NOT NULL,
  build_remainder INTEGER NOT NULL,
  automatic     INTEGER NOT NULL CHECK (automatic IN (0,1)),
  -- a trade route in progress (all NULL otherwise)
  route_trader INTEGER, route_home INTEGER, route_target INTEGER,
  route_length INTEGER, route_income INTEGER, route_resource INTEGER,
  route_to_target INTEGER, route_started INTEGER,
  -- walking state (all NULL otherwise)
  move_origin_x INTEGER, move_origin_y INTEGER, move_origin_face INTEGER, move_origin_body INTEGER,
  move_goal_x INTEGER, move_goal_y INTEGER, move_goal_face INTEGER, move_goal_body INTEGER,
  move_distance INTEGER, move_traveled INTEGER, move_index INTEGER,
  move_request INTEGER, move_repaths INTEGER,
  pace          INTEGER,                 -- formation pace: walking speed cap (milli-tiles/s)
  engaged_id    INTEGER,                 -- guard: the enemy it is fighting off
  facing        INTEGER NOT NULL DEFAULT 0, -- a construction's facing, degrees (task 147, format 21)
  host_id       INTEGER,                 -- the ally a construction in its territory is raised for (task 192, format 32); NULL: the issuing player's own
  UNIQUE (place, executor_id, seq)
) STRICT;
CREATE INDEX order_by_player ON "order"(player_id, status);

CREATE TABLE order_payment (            -- what was actually charged (for refunds)
  ord         INTEGER NOT NULL REFERENCES "order"(ord),
  seq         INTEGER NOT NULL,
  resource_id INTEGER NOT NULL,
  amount      INTEGER NOT NULL,
  PRIMARY KEY (ord, seq)
) STRICT, WITHOUT ROWID;

-- Each player's latest failures of accepted orders (no path, no slot, target gone, ...),
-- oldest first: what World::order_failures reports to the player and its computer brain.
CREATE TABLE order_failure (
  player_id   INTEGER NOT NULL,
  seq         INTEGER NOT NULL,
  tick        INTEGER NOT NULL,
  order_id    INTEGER NOT NULL,
  executor_id INTEGER NOT NULL,
  kind        TEXT NOT NULL,
  subject_def_id INTEGER,
  target_entity_id INTEGER,
  target_x INTEGER, target_y INTEGER, target_face INTEGER, target_body INTEGER,
  reason      TEXT NOT NULL,
  PRIMARY KEY (player_id, seq)
) STRICT, WITHOUT ROWID;

CREATE TABLE order_waypoint (           -- intermediate points of a smoothed path
  ord  INTEGER NOT NULL REFERENCES "order"(ord),
  seq  INTEGER NOT NULL,
  x INTEGER NOT NULL, y INTEGER NOT NULL, face INTEGER NOT NULL, body INTEGER NOT NULL,
  PRIMARY KEY (ord, seq)
) STRICT, WITHOUT ROWID;

-- Weapon hits in flight, and firing decisions not yet rolled.
CREATE TABLE pending_hit (
  seq INTEGER PRIMARY KEY,
  land_tick INTEGER NOT NULL,
  attacker_id INTEGER NOT NULL,
  owner_id INTEGER NOT NULL,
  source_type_id INTEGER NOT NULL,
  weapon_id INTEGER NOT NULL,
  target_id INTEGER NOT NULL,
  damage INTEGER NOT NULL,
  drone INTEGER,                           -- the drone of the target's grid it aims at (format 17)
  -- a shot of `attack_ground` (task 142, format 19): the point it flies at; target_id is 0
  ground_x INTEGER, ground_y INTEGER, ground_face INTEGER, ground_body INTEGER
) STRICT;

CREATE TABLE pending_shot (
  seq INTEGER PRIMARY KEY,
  origin_x INTEGER NOT NULL, origin_y INTEGER NOT NULL, origin_face INTEGER NOT NULL, origin_body INTEGER NOT NULL,
  target_x INTEGER NOT NULL, target_y INTEGER NOT NULL, target_face INTEGER NOT NULL, target_body INTEGER NOT NULL,
  accuracy INTEGER NOT NULL,
  land_tick INTEGER NOT NULL,
  attacker_id INTEGER NOT NULL,
  owner_id INTEGER NOT NULL,
  source_type_id INTEGER NOT NULL,
  weapon_id INTEGER NOT NULL,
  target_id INTEGER NOT NULL,
  damage INTEGER NOT NULL,
  drone INTEGER                            -- the drone of the target's grid it aims at (format 17)
  -- a shot of `attack_ground` (task 142) has target_id 0 and flies at target_x..target_body
) STRICT;

-- System space: where each body sits on its system's plane, the neutral marker
-- entity standing there, and who holds a resource body.
CREATE TABLE body_position (
  body_id INTEGER PRIMARY KEY,
  x INTEGER NOT NULL, y INTEGER NOT NULL, face INTEGER NOT NULL, plane_body INTEGER NOT NULL
) STRICT;

CREATE TABLE body_marker (
  body_id   INTEGER PRIMARY KEY,
  entity_id INTEGER NOT NULL
) STRICT;

CREATE TABLE body_claim (
  body_id   INTEGER PRIMARY KEY,
  player_id INTEGER NOT NULL
) STRICT;

-- Borders and cities.
CREATE TABLE emitter (                  -- completed entities pushing borders
  entity_id INTEGER PRIMARY KEY,
  x INTEGER NOT NULL, y INTEGER NOT NULL, face INTEGER NOT NULL, body_id INTEGER NOT NULL,
  radius    INTEGER NOT NULL,            -- milli-tiles
  owner_id  INTEGER NOT NULL,
  completed INTEGER NOT NULL             -- tick; earlier wins ties
) STRICT;

CREATE TABLE city (                     -- city entities, complete or sites
  entity_id INTEGER PRIMARY KEY,
  economic_radius INTEGER,               -- milli-tiles; NULL when not computed
  name      TEXT                         -- task 144 (format 20); NULL in older saves: named on load
) STRICT;

CREATE TABLE city_widener (             -- completed non-city buildings that widen cities
  entity_id INTEGER PRIMARY KEY,
  owner_id  INTEGER NOT NULL,
  x INTEGER NOT NULL, y INTEGER NOT NULL, face INTEGER NOT NULL, body_id INTEGER NOT NULL
) STRICT;

-- ════════════════════════════════════════════════════════════════════════════
-- VIEWS — data lint and convenience
-- ════════════════════════════════════════════════════════════════════════════

-- Must return zero rows: every def needs its subtype row.
CREATE VIEW lint_def_without_subtype AS
SELECT d.id, d.kind, d.key FROM def d WHERE
     (d.kind='age'         AND d.id NOT IN (SELECT id FROM age))
  OR (d.kind='faction'     AND d.id NOT IN (SELECT id FROM faction))
  OR (d.kind='resource'    AND d.id NOT IN (SELECT id FROM resource))
  OR (d.kind='terrain'     AND d.id NOT IN (SELECT id FROM terrain))
  OR (d.kind='entity_type' AND d.id NOT IN (SELECT id FROM entity_type))
  OR (d.kind='tech'        AND d.id NOT IN (SELECT id FROM tech))
  OR (d.kind='ability'     AND d.id NOT IN (SELECT id FROM ability))
  OR (d.kind='formation'   AND d.id NOT IN (SELECT id FROM formation))
  OR (d.kind='stance'      AND d.id NOT IN (SELECT id FROM stance))
  OR (d.kind='material'    AND d.id NOT IN (SELECT id FROM material))
  OR (d.kind='mesh'        AND d.id NOT IN (SELECT id FROM mesh))
  OR (d.kind='map_style'   AND d.id NOT IN (SELECT id FROM map_style))
  OR (d.kind='victory'     AND d.id NOT IN (SELECT id FROM victory))
  OR (d.kind='brush'       AND d.id NOT IN (SELECT id FROM life_brush));

-- Must return zero rows: anything trainable/constructible needs a producer.
CREATE VIEW lint_unproducible AS
SELECT d.key FROM entity_type e JOIN def d ON d.id = e.id
WHERE e.class IN ('unit','building')
  AND e.id NOT IN (SELECT product_def_id FROM production)
  AND e.id NOT IN (SELECT target_def_id FROM tech_effect WHERE effect IN ('upgrade_type','spawn') AND target_def_id IS NOT NULL)
  AND e.id NOT IN (SELECT effect_def_id FROM ability WHERE effect_def_id IS NOT NULL)
  AND e.id NOT IN (SELECT militia_type_id FROM et_call_up)
  AND e.id NOT IN (SELECT entity_type_id FROM et_stellarator);

-- Command-panel contents per producer.
CREATE VIEW v_production AS
SELECT pd.key AS producer, p.mode, p.ui_page, p.ui_col, p.ui_row, xd.key AS product, xd.name AS product_name
FROM production p
JOIN def pd ON pd.id = p.producer_type_id
JOIN def xd ON xd.id = p.product_def_id
ORDER BY pd.key, p.ui_page, p.ui_row, p.ui_col;

CREATE VIEW v_cost AS
SELECT d.key AS item, rd.key AS resource, c.amount, c.ramp
FROM cost c JOIN def d ON d.id = c.def_id JOIN def rd ON rd.id = c.resource_id;
