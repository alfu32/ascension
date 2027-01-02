// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Owned simulation state and the fixed tick pipeline.

use crate::{
    BodyId, SimError,
    avoidance::Avoidance,
    construction::footprint,
    entity::{Entity, EntityId, Player, PlayerId},
    geometry::{Geometry, Topology},
    income::EconomyIndex,
    map::MapGrid,
    math::Pos,
    order::{Command, Order, OrderId, OrderStatus, has_component, target_matches},
    pathing::PathStats,
    rng::SimRng,
    surface::Surface,
    territory::Territory,
    universe::UniverseData,
    vision::Vision,
};
use rom_geo::{CubeSurface, SurfacePos};
use rom_rules::{DefId, Rules};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::Arc,
};

/// Aggregate order counts and per-player combat totals.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Stats {
    /// Paid trade arrivals, excluding the initial walk to the home city.
    pub trade_trips: u64,
    /// Enemy cities captured during the match.
    pub cities_captured: u64,
    /// Successfully completed orders, including stop.
    pub orders_done: u64,
    /// Enemy kills credited to each player.
    pub kills: BTreeMap<PlayerId, u64>,
    /// Combat deaths, including consumed attackers, for each player.
    pub losses: BTreeMap<PlayerId, u64>,
    /// Failed orders of all kinds.
    pub orders_failed: u64,
    /// Orders cancelled by replacement, stop, or despawning.
    pub orders_cancelled: u64,
    /// Orders failed because the next position was inaccessible.
    pub orders_no_path: u64,
    /// Orders failed because their behavior is not implemented yet.
    pub orders_unsupported: u64,
    /// Harvest orders failed because no slot was free on arrival.
    pub orders_no_slot: u64,
    /// Orders failed because their target disappeared.
    pub orders_target_gone: u64,
}

/// Deterministic match state, mutated through setup operations and commands.
#[derive(Debug)]
pub struct World {
    pub(crate) victory: crate::victory::VictoryState,
    /// Ascended players, starting factions and ascensions completing this tick (task 76).
    pub(crate) ascension: crate::ascension::AscensionState,
    /// Dormant surfaces of resource bodies and the bodies brought to life (task 77).
    pub(crate) life: crate::life::LifeState,
    /// What the good path made (task 233).
    pub(crate) creation: crate::creation::CreationState,
    /// What the evil path destroyed (task 234).
    pub(crate) destruction: crate::destruction::DestructionState,
    /// The stellarators and their links (task 235).
    pub(crate) stellarators: crate::stellarator::StellaratorState,
    pub(crate) capture: crate::capture::CaptureState,
    /// First contacts and what each player knows of the others' capitals (task 130; hashed,
    /// saved); the surveys in it are derived.
    pub(crate) intel: crate::intel::IntelState,
    /// Per-player statistics and their history (task 117; hashed, saved).
    pub(crate) tally: crate::tally::TallyState,
    pub(crate) hits: Vec<crate::combat::PendingHit>,
    pub(crate) shots: Vec<crate::combat::PendingShot>,
    pub(crate) tick: u64,
    pub(crate) rng: SimRng,
    pub(crate) rules: Arc<Rules>,
    /// Every generated surface, in body order; transit ships stand on none.
    pub(crate) surfaces: Vec<Surface>,
    /// Index into `surfaces` by body id; `u32::MAX` where a body has no surface.
    pub(crate) slots: Vec<u32>,
    /// Star systems, bodies and routes; empty for a world built from one map.
    pub(crate) universe: UniverseData,
    /// System positions, markers, claims and ships between surfaces.
    pub(crate) space: crate::space::Space,
    /// Each player's home body.
    pub(crate) homes: BTreeMap<PlayerId, BodyId>,
    /// Simulation ticks per second.
    pub(crate) tick_rate: i64,
    pub(crate) players: BTreeMap<PlayerId, Player>,
    pub(crate) entities: Vec<Option<Entity>>,
    pub(crate) pending: Vec<(Order, bool)>,
    pub(crate) next_entity_id: u32,
    pub(crate) next_order_id: u64,
    pub(crate) stats: Stats,
    pub(crate) income_remainders: BTreeMap<(PlayerId, DefId), i64>,
    /// Gathered income below one unit at a gathering rate under 100 % (task 159), in hundredths.
    pub(crate) gather_remainders: BTreeMap<(PlayerId, DefId), i64>,
    /// Whether a curfew is in force (task 184): switched only by the leader's host entry.
    pub(crate) curfew: bool,
    /// Players suspended by the server (task 264): frozen, protected both ways; switched only
    /// by the leader's entries (hashed, saved).
    pub(crate) suspended: BTreeSet<PlayerId>,
    pub(crate) avoid: Avoidance,
    pub(crate) economy: EconomyIndex,
    /// Positions by entity id as they stood when the order phase began; empty
    /// between ticks. Combat reads other entities here so update order cannot matter.
    pub(crate) seen: Vec<Pos>,
    /// Attackers that spent themselves this tick; emptied when hits land.
    pub(crate) spent: Vec<EntityId>,
    pub(crate) territory: Territory,
    pub(crate) vision: Vision,
    /// Rally points of producers (`set_rally`), by producer.
    pub(crate) rallies: BTreeMap<EntityId, crate::rally::Rally>,
    /// Automated colonies whose owner paused the governor (`pause_governor`).
    pub(crate) governors_paused: BTreeSet<EntityId>,
    /// Traders their player stopped (task 223): they take no automatic route until given one.
    pub(crate) trade_held: BTreeSet<EntityId>,
    /// Aircraft on or near the ground (task 123): ticks climbed toward their flight height,
    /// 0 when landed. Airborne aircraft have no entry.
    pub(crate) flight: BTreeMap<EntityId, u64>,
    /// Units whose type change waits until they stand where the new type can, with that type
    /// (task 172; hashed and saved).
    pub(crate) retype_waiting: BTreeMap<EntityId, DefId>,
    /// The clouds of drone operators (task 120), by operator.
    pub(crate) clouds: BTreeMap<EntityId, crate::drones::Cloud>,
    /// Legs of space trade routes queued this tick in front of their routes; empty between
    /// ticks.
    pub(crate) legs: Vec<Order>,
    /// Units whose queued `disband` came up this tick; empty between ticks.
    pub(crate) disbanded: Vec<EntityId>,
    /// Each player's latest failures of accepted orders, oldest first (a report, not hashed).
    pub(crate) failures: BTreeMap<PlayerId, std::collections::VecDeque<crate::OrderFailure>>,
    /// Entities by owner and type, sites and producers; derived, not hashed.
    pub(crate) types: crate::index::TypeIndex,
    /// The largest building footprint in the rules, in tiles across and down.
    pub(crate) max_footprint: (i64, i64),
    /// The farthest any drone cloud of the rules flies from its operator, milli-tiles.
    pub(crate) max_leash: i64,
    /// The minefield types of the rules, in id order (task 147).
    pub(crate) mine_types: Vec<DefId>,
    /// Shield pools (hashed, saved), the shield types of the rules and the recent
    /// interceptions and blows on pools for the views (task 157).
    pub(crate) shield: crate::shields::ShieldState,
    /// The field emitter types of the rules and the fields standing (task 156; derived from
    /// the entities, not hashed, not saved).
    pub(crate) fields: crate::fields::FieldState,
    /// Recent blasts of area weapons, for the views (task 75; not hashed, not saved).
    pub(crate) blasts: Vec<crate::combat::Blast>,
    /// Buildings that fell lately, for the views (task 75; not hashed, not saved).
    pub(crate) wrecks: Vec<crate::combat::Wreck>,
    /// Recent blows of jump inhibitors on arriving ships, for the views (task 104; not hashed,
    /// not saved).
    pub(crate) strikes: Vec<crate::jumps::ArrivalStrike>,
    /// Alerts of attacks and jump arrivals, for the views (task 118; not hashed, not saved).
    pub(crate) alert: crate::alerts::AlertState,
    /// Stain lifetime and cap per surface, from the rules (task 80).
    pub(crate) stain_rules: crate::stains::StainRules,
    /// Who swims where (task 168), derived from the rules.
    pub(crate) swim: crate::swimming::SwimRules,
    /// Units in the air after a jump or a drop and the jetpacks cooling down (task 169).
    pub(crate) leap: crate::leap::LeapState,
    /// Buildings in the air (task 170; hashed while not empty, saved).
    pub(crate) lifted: BTreeMap<EntityId, crate::airlift::BuildingFlight>,
    /// Buildings pulled down by their owners this tick (no stain); empty between ticks.
    pub(crate) razed: Vec<EntityId>,
    /// Market constants from the rules; `None` when the rules have no complete set (task 107).
    pub(crate) market_rules: Option<crate::market::MarketRules>,
    /// Market pressure by player and resource, hundredths of a lot; only where it is not 0.
    pub(crate) market: BTreeMap<(PlayerId, DefId), i64>,
    /// Requests to join a team, grace times after a switch and the last fight between players
    /// (task 196).
    pub(crate) teams: crate::diplomacy::TeamState,
    /// Copies of the commands `submit` accepted since the last `take_accepted`, in order, while
    /// the leader of a match records them (its journal); `None` when nobody does. Not hashed,
    /// not saved.
    pub(crate) accepted: Option<Vec<Command>>,
    /// The planet generator `regenerate` calls, with the match's map style (task 258); installed
    /// when a match is set up or loaded. Not hashed, not saved.
    pub(crate) surface_generator: Option<(crate::SurfaceGenerator, DefId)>,
}

impl World {
    /// Establishes a checked flat map and players before the first tick.
    pub fn new(
        rules: Arc<Rules>,
        map: MapGrid,
        seed: u64,
        players: Vec<Player>,
    ) -> Result<Self, SimError> {
        let topology = Topology::Flat {
            width: map.width,
            height: map.height,
        };
        Self::with_topology(rules, map, topology, seed, players)
    }

    /// Establishes a cube-sphere planet: `terrain` holds one definition per tile in the
    /// surface's dense order. Each node is spawned for the neutral player 0, which must
    /// then be among `players`; see `spawn_nodes`.
    pub fn from_sphere(
        rules: Arc<Rules>,
        surface: CubeSurface,
        terrain: Vec<DefId>,
        nodes: &[(DefId, SurfacePos)],
        seed: u64,
        players: Vec<Player>,
    ) -> Result<Self, SimError> {
        if !(4..=4096).contains(&surface.n) {
            return Err(SimError::InvalidMap);
        }
        let map = MapGrid::new(surface.n, surface.n * 6, terrain)?;
        let mut world = Self::with_topology(rules, map, Topology::Cube(surface), seed, players)?;
        world.spawn_nodes(nodes)?;
        Ok(world)
    }

    /// Spawns map nodes (a type and a tile position each) on body 0 for the neutral
    /// player 0.
    pub fn spawn_nodes(
        &mut self,
        nodes: &[(DefId, SurfacePos)],
    ) -> Result<Vec<EntityId>, SimError> {
        nodes
            .iter()
            .map(|(type_id, at)| self.spawn(*type_id, PlayerId(0), Self::pos_of(*at)?))
            .collect()
    }

    /// A simulation position on body 0 for a `rom_geo` surface position.
    pub fn pos_of(at: SurfacePos) -> Result<Pos, SimError> {
        Ok(Pos {
            x: i32::try_from(at.x).map_err(|_| SimError::OutsideMap)?,
            y: i32::try_from(at.y).map_err(|_| SimError::OutsideMap)?,
            face: at.face,
            body: BodyId(0),
        })
    }

    /// A one-surface world: the map is body 0 and every player's home.
    fn with_topology(
        rules: Arc<Rules>,
        map: MapGrid,
        topology: Topology,
        seed: u64,
        players: Vec<Player>,
    ) -> Result<Self, SimError> {
        let mut world = Self::empty(rules, seed, players)?;
        world.insert_map(BodyId(0), map, topology)?;
        world.homes = world.players.keys().map(|id| (*id, BodyId(0))).collect();
        Ok(world)
    }

    /// Checks the rules and players and builds a world without surfaces.
    pub(crate) fn empty(
        rules: Arc<Rules>,
        seed: u64,
        players: Vec<Player>,
    ) -> Result<Self, SimError> {
        if rules
            .constant("sim.ticks_per_second")
            .is_none_or(|v| v <= 0)
            || rules
                .entity_types
                .values()
                .filter_map(|e| e.movement.as_ref())
                .any(|m| m.speed < 0)
            || rules
                .movement_class_terrain
                .values()
                .flatten()
                .any(|row| row.speed_pct < 0)
        {
            return Err(SimError::InvalidRules(
                "tick rate must be positive and movement nonnegative",
            ));
        }
        for (key, minimum, maximum) in [
            ("combat.min_damage", 1, i64::MAX),
            ("city.assimilate_ticks", 0, i64::MAX),
            ("city.capture_hold_ticks", 0, i64::MAX),
            ("victory.capital_hold_ticks", 0, i64::MAX),
            ("unit.respond_range", 0, i64::MAX),
            ("player.pop_cap.base", 0, i64::MAX),
            ("build.site_start_hp_pct", 0, 100),
            ("build.reach", 0, i64::MAX),
            ("economy.cancel_refund_pct", 0, 100),
            ("economy.income_period_ticks", 1, i64::MAX),
            ("player.commerce_cap.base", 0, i64::MAX),
            ("citizen.auto_work_delay_ticks", 0, i64::MAX),
            ("citizen.auto_build_delay_ticks", 1, i64::MAX),
            ("citizen.auto_build_radius", 0, i64::MAX),
            ("player.caravan_limit.per_city", 0, i64::MAX),
            ("trade.auto_route_ticks", 1, i64::MAX),
            ("trade.auto_route_retry_ticks", 0, i64::MAX),
            ("trade.route_unit", 1, i64::MAX),
            ("trade.min_route", 1, i64::MAX),
            ("city.spacing", 0, i64::MAX),
            ("player.city_limit.base", 0, i64::MAX),
            ("world.stain_days", 0, i64::MAX),
            ("world.stain_cap", 0, i64::MAX),
        ] {
            if rules
                .constant(key)
                .is_none_or(|v| v < minimum || v > maximum)
            {
                return Err(SimError::InvalidRules(key));
            }
        }
        if rules.constant("path.nodes_per_tick").is_some_and(|v| v < 1) {
            return Err(SimError::InvalidRules("path.nodes_per_tick"));
        }
        if !rules
            .stances
            .values()
            .any(|s| s.family == rom_rules::StanceFamily::Combat && s.behavior == "aggressive")
        {
            return Err(SimError::InvalidRules("aggressive combat stance"));
        }
        let mut by_id = BTreeMap::new();
        for player in players {
            if !rules.factions.contains_key(&player.faction)
                || !rules.ages.contains_key(&player.age)
                || by_id.insert(player.id, player).is_some()
            {
                return Err(SimError::InvalidPlayer);
            }
        }
        let avoid = Avoidance::new(&rules);
        let tick_rate = rules.constant("sim.ticks_per_second").unwrap_or(1).max(1);
        let victory = crate::victory::VictoryState::new(&rules, &by_id)?;
        let ascension = crate::ascension::AscensionState {
            origins: by_id.values().map(|p| (p.id, p.faction)).collect(),
            ..Default::default()
        };
        let max_footprint = rules
            .entity_types
            .values()
            .filter(|et| et.class == rom_rules::EntityClass::Building)
            .fold((0, 0), |(w, h), et| {
                // A building may face any way (task 147): its longer side may run either way,
                // and turned 45 degrees it reserves a wider square (task 179).
                let side = et
                    .footprint_w
                    .max(et.footprint_h)
                    .max(crate::construction::turned_footprint(et, 45).0)
                    .max(0);
                (w.max(side), h.max(side))
            });
        let max_leash = Self::max_leash_of(&rules);
        // Minefield types, in id order (task 147); rules with one name how far mines are seen.
        let mine_types: Vec<DefId> = rules
            .entity_types
            .values()
            .filter(|et| et.minefield.is_some())
            .map(|et| et.id)
            .collect();
        if !mine_types.is_empty()
            && rules
                .constant("mine.detection_radius")
                .is_none_or(|v| v < 0)
        {
            return Err(SimError::InvalidRules("mine.detection_radius"));
        }
        let shield = crate::shields::ShieldState::of(&rules);
        let fields = crate::fields::FieldState::of(&rules);
        let stain_rules = crate::stains::StainRules::of(&rules);
        let swim = crate::swimming::SwimRules::of(&rules);
        let leap = crate::leap::LeapState::of(&rules);
        // Rules with a market need a complete, valid set of market constants (task 107).
        let market_rules = crate::market::MarketRules::of(&rules);
        if market_rules.is_none() && rules.entity_types.values().any(|e| e.market.is_some()) {
            return Err(SimError::InvalidRules("market constants"));
        }
        Ok(Self {
            victory,
            ascension,
            life: crate::life::LifeState::default(),
            creation: crate::creation::CreationState::default(),
            destruction: crate::destruction::DestructionState::default(),
            stellarators: crate::stellarator::StellaratorState::default(),
            capture: crate::capture::CaptureState::default(),
            intel: crate::intel::IntelState::default(),
            tally: crate::tally::TallyState::default(),
            hits: Vec::new(),
            shots: Vec::new(),
            tick: 0,
            rng: SimRng::new(seed),
            rules,
            surfaces: Vec::new(),
            slots: Vec::new(),
            universe: UniverseData::default(),
            homes: BTreeMap::new(),
            space: crate::space::Space::default(),
            tick_rate,
            avoid,
            economy: EconomyIndex::default(),
            seen: Vec::new(),
            spent: Vec::new(),
            players: by_id,
            entities: vec![None],
            pending: Vec::new(),
            next_entity_id: 1,
            next_order_id: 1,
            stats: Stats::default(),
            income_remainders: BTreeMap::new(),
            gather_remainders: BTreeMap::new(),
            curfew: false,
            suspended: BTreeSet::new(),
            territory: Territory::default(),
            vision: Vision::default(),
            rallies: BTreeMap::new(),
            governors_paused: BTreeSet::new(),
            trade_held: BTreeSet::new(),
            flight: BTreeMap::new(),
            retype_waiting: BTreeMap::new(),
            clouds: BTreeMap::new(),
            disbanded: Vec::new(),
            legs: Vec::new(),
            failures: BTreeMap::new(),
            types: crate::index::TypeIndex::default(),
            max_footprint,
            max_leash,
            mine_types,
            shield,
            fields,
            blasts: Vec::new(),
            wrecks: Vec::new(),
            strikes: Vec::new(),
            alert: crate::alerts::AlertState::default(),
            stain_rules,
            swim,
            leap,
            lifted: BTreeMap::new(),
            razed: Vec::new(),
            market_rules,
            market: BTreeMap::new(),
            teams: Default::default(),
            accepted: None,
            surface_generator: None,
        })
    }

    /// The index of a body's surface, if it has one.
    #[inline]
    pub(crate) fn slot_of(&self, body: BodyId) -> Option<usize> {
        match self.slots.get(body.0 as usize) {
            Some(&slot) if slot != u32::MAX => Some(slot as usize),
            _ => None,
        }
    }

    /// The index of the surface of a body that entities stand on.
    #[inline]
    pub(crate) fn slot(&self, body: BodyId) -> usize {
        self.slot_of(body).expect("body has a surface")
    }

    /// The surface of a body that entities stand on.
    #[inline]
    pub(crate) fn surf(&self, body: BodyId) -> &Surface {
        &self.surfaces[self.slot(body)]
    }

    /// The geometry of a body that entities stand on.
    #[inline]
    pub(crate) fn geo(&self, body: BodyId) -> &Geometry {
        &self.surf(body).geo
    }

    /// Returns the number of completed simulation ticks.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Returns the immutable rules catalogue.
    pub fn rules(&self) -> &Arc<Rules> {
        &self.rules
    }

    /// Returns the first surface's terrain storage (the only one of a one-surface
    /// world); a sphere's faces are stacked as one strip.
    pub fn map(&self) -> &MapGrid {
        &self.surfaces[0].map
    }

    /// Returns the first surface's shape (the only one of a one-surface world).
    pub fn topology(&self) -> Topology {
        self.surfaces[0].geo.topology
    }

    /// Returns the terrain under a position on its body, or None off every surface.
    pub fn terrain_at(&self, pos: Pos) -> Option<DefId> {
        let surface = self.surface(pos.body)?;
        surface
            .geo
            .pos_index(pos)
            .map(|index| surface.map.terrain[index])
    }

    /// Returns the terrain of a tile on a face of a body, or None off its surface.
    pub fn terrain_on_body(
        &self,
        body: BodyId,
        face: u8,
        tile_x: i32,
        tile_y: i32,
    ) -> Option<DefId> {
        let surface = self.surface(body)?;
        surface
            .geo
            .index_of(crate::geometry::Tile::new(face, tile_x, tile_y))
            .map(|index| surface.map.terrain[index])
    }

    /// Distance between two positions in milli-tiles, measured across face edges on a
    /// sphere; None there when they are farther apart than half a face, and always None
    /// between different bodies.
    pub fn distance(&self, a: Pos, b: Pos) -> Option<u64> {
        self.surface(a.body)?.geo.distance(a, b)
    }

    /// The local vector from `a` to `b` in milli-tiles in the frame of `a`'s face, across face
    /// edges on a sphere; None between bodies or out of reach (as [`World::distance`]).
    pub fn vector(&self, a: Pos, b: Pos) -> Option<(i64, i64)> {
        if a.body != b.body {
            return None;
        }
        self.surface(a.body)?.geo.vector(a, b)
    }

    /// Steps a position by a local vector in milli-tiles, crossing face edges; a position
    /// on a body without a surface is returned unchanged.
    pub fn offset(&self, pos: Pos, dx: i64, dy: i64) -> Pos {
        self.surface(pos.body)
            .map_or(pos, |surface| surface.geo.offset(pos, dx, dy).0)
    }

    /// Iterates players in ascending id order.
    pub fn players(&self) -> impl Iterator<Item = &Player> {
        self.players.values()
    }

    /// Returns the complete random generator state without advancing it.
    pub fn rng(&self) -> &SimRng {
        &self.rng
    }

    /// Returns the next entity id, which never decreases.
    pub fn next_entity_id(&self) -> EntityId {
        EntityId(self.next_entity_id)
    }

    /// Returns the next order id, which never decreases.
    pub fn next_order_id(&self) -> OrderId {
        OrderId(self.next_order_id)
    }

    /// Looks up an entity in constant time.
    pub fn entity(&self, id: EntityId) -> Option<&Entity> {
        self.entities.get(id.0 as usize).and_then(Option::as_ref)
    }

    /// Iterates live entities in ascending id order, skipping vacant slots.
    pub fn entities(&self) -> impl Iterator<Item = &Entity> {
        self.entities.iter().flatten()
    }

    /// Returns terminal-order counters and per-player kills and losses.
    pub fn stats(&self) -> &Stats {
        &self.stats
    }

    /// Returns path-search counters summed over every surface.
    pub fn path_stats(&self) -> PathStats {
        self.surfaces
            .iter()
            .fold(PathStats::default(), |sum, s| PathStats {
                searches: sum.searches + s.pathing.stats.searches,
                nodes: sum.nodes + s.pathing.stats.nodes,
                repaths: sum.repaths + s.pathing.stats.repaths,
            })
    }

    /// Spawns a checked, complete entity with its type's full hit points.
    pub fn spawn(
        &mut self,
        type_id: DefId,
        owner: PlayerId,
        pos: Pos,
    ) -> Result<EntityId, SimError> {
        self.spawn_entity(type_id, owner, pos, false)
    }

    /// Spawns a complete entity, or an unfinished building site when `site` is true.
    pub(crate) fn spawn_entity(
        &mut self,
        type_id: DefId,
        owner: PlayerId,
        pos: Pos,
        site: bool,
    ) -> Result<EntityId, SimError> {
        self.spawn_turned(type_id, owner, pos, site, 0)
    }

    /// [`World::spawn_entity`] facing `facing`: a building's footprint turns with it (task 147).
    pub(crate) fn spawn_turned(
        &mut self,
        type_id: DefId,
        owner: PlayerId,
        pos: Pos,
        site: bool,
        facing: u16,
    ) -> Result<EntityId, SimError> {
        let hp = self
            .rules
            .entity_type(type_id)
            .ok_or(SimError::UnknownType(type_id))?
            .hp;
        if !self.players.contains_key(&owner) {
            return Err(SimError::UnknownPlayer(owner));
        }
        let Some(slot) = self
            .slot_of(pos.body)
            .filter(|slot| self.surfaces[*slot].geo.contains(pos))
        else {
            return Err(SimError::OutsideMap);
        };
        self.check_space_placement(type_id, owner, pos)?;
        let next = self
            .next_entity_id
            .checked_add(1)
            .ok_or(SimError::IdExhausted)?;
        let id = EntityId(self.next_entity_id);
        let gather_slots = self.gather_slots(type_id, pos);
        self.entities.push(Some(Entity {
            id,
            type_id,
            owner,
            pos,
            facing,
            hp,
            max_hp: hp,
            los: 0,
            stance: self.default_stance(),
            cooldowns: BTreeMap::new(),
            // A satellite with a life (task 215) keeps the tick it decays at.
            energy: self.rules.entity_types[&type_id]
                .energy
                .as_ref()
                .map_or_else(|| self.decay_tick(type_id).unwrap_or(0), |e| e.max),
            energy_remainder: 0,
            heal_remainder: 0,
            neutralised: false,
            assimilation_until: None,
            killer: None,
            build_progress: site.then_some(0),
            move_remainder: 0,
            gather_slots,
            work_site: None,
            city_id: None,
            container_id: None,
            idle_ticks: 0,
            aim: None,
            orders: VecDeque::new(),
        }));
        self.index_entity(owner, type_id, id, site);
        self.note_capital(id);
        self.refresh_entity_stats(id);
        self.next_entity_id = next;
        let side = self.side_of(owner);
        let surface = &mut self.surfaces[slot];
        surface.spatial.insert(id, pos);
        let et = &self.rules.entity_types[&type_id];
        surface
            .pathing
            .occupy(et, pos.face, footprint(et, pos, facing), true, side);
        let motion = self.motion_of(id);
        self.avoid.set(id, motion, pos);
        if self.rules.entity_types[&type_id].gather_site.is_some() {
            self.economy.sites.insert(id);
        }
        self.refresh_income(id);
        self.economy.dirty.insert(id);
        self.assign_city(id);
        self.refresh_territory(id);
        if self.is_building(type_id) {
            self.index_building(id, pos, true);
        }
        if !site {
            self.refresh_cloud(id);
        }
        Ok(id)
    }

    /// Updates grids and indexes after an entity's type changed from `old`.
    pub(crate) fn retyped(&mut self, id: EntityId, old: DefId) {
        let entity = self.entity(id).expect("retyped entity");
        let (pos, new, facing) = (entity.pos, entity.type_id, entity.facing);
        let (owner, site) = (entity.owner, entity.build_progress.is_some());
        self.types.remove(owner, old, id, site);
        self.index_entity(owner, new, id, site);
        let slot = self.slot(pos.body);
        let side = self.side_of(owner);
        // A building in the air (task 170) holds no footprint until it lands.
        let grounded = !self.airborne(id);
        let pathing = &mut self.surfaces[slot].pathing;
        let before = &self.rules.entity_types[&old];
        let after = &self.rules.entity_types[&new];
        if grounded {
            pathing.occupy(
                before,
                pos.face,
                footprint(before, pos, facing),
                false,
                side,
            );
            pathing.occupy(after, pos.face, footprint(after, pos, facing), true, side);
        }
        let motion = self.walks(id).then(|| self.motion_of(id)).flatten();
        self.avoid.set(id, motion, pos);
        if after.gather_site.is_some() {
            self.economy.sites.insert(id);
        } else {
            self.economy.sites.remove(&id);
        }
        let slots = if self
            .entity(id)
            .expect("retyped entity")
            .build_progress
            .is_none()
        {
            self.gather_slots(new, pos)
        } else {
            0
        };
        if slots == 0 {
            self.release_site_workers(id);
        }
        self.entities[id.0 as usize]
            .as_mut()
            .expect("retyped entity")
            .gather_slots = slots;
        self.refresh_site(id);
        self.refresh_trade_income(id);
        self.economy.dirty.insert(id);
        if self.is_building(old) && grounded {
            self.index_building(id, pos, false);
        }
        if self.is_building(new) && grounded {
            self.index_building(id, pos, true);
        }
        if self.is_city_type(old) && !self.is_city_type(new) {
            self.release_city(id);
        }
        self.refresh_territory(id);
        self.refresh_cloud(id);
    }

    /// Moves an entity between spatial cells of its surface after its position changed.
    pub(crate) fn relocate(&mut self, id: EntityId, from: Pos, to: Pos) {
        let slot = self.slot(to.body);
        if from.body != to.body {
            let from_slot = self.slot(from.body);
            self.surfaces[from_slot].spatial.remove(id, from);
            self.surfaces[slot].spatial.insert(id, to);
            let motion = self.walks(id).then(|| self.motion_of(id)).flatten();
            self.avoid.set(id, motion, to);
            self.refresh_viewer(id);
            return;
        }
        let surface = &mut self.surfaces[slot];
        surface.spatial.relocate(id, from, to);
        self.avoid.pos[id.0 as usize] = to;
        if surface.geo.tile_of(from) != surface.geo.tile_of(to) {
            self.refresh_viewer(id);
        }
    }

    /// Removes an entity and cancels both its live and pending orders.
    pub fn despawn(&mut self, id: EntityId) -> Result<(), SimError> {
        let (pos, type_id) = self
            .entity(id)
            .map(|e| (e.pos, e.type_id))
            .ok_or(SimError::UnknownExecutor(id))?;
        if self.may_hold_nodes(type_id) {
            self.drop_nodes(id, pos);
        }
        // Units aboard a carrier go down with it.
        for passenger in self.passengers(id) {
            self.despawn(passenger)?;
        }
        let entity = self
            .entities
            .get_mut(id.0 as usize)
            .and_then(Option::take)
            .ok_or(SimError::UnknownExecutor(id))?;
        self.types.remove(
            entity.owner,
            entity.type_id,
            id,
            entity.build_progress.is_some(),
        );
        self.types.producers.remove(&id);
        self.rallies.remove(&id);
        self.governors_paused.remove(&id);
        self.trade_held.remove(&id);
        self.flight.remove(&id);
        self.retype_waiting.remove(&id);
        self.leap.flights.remove(&id);
        self.leap.ready.remove(&id);
        // A building in the air holds no footprint and is in no building index (task 170).
        let airborne = self.lifted.remove(&id).is_some();
        self.shield.pools.remove(&id);
        // An operator's death ends its grid and the drones it sent (task 128).
        if self.clouds.remove(&id).is_some() {
            self.hits.retain(|h| h.attacker != id);
            self.shots.retain(|s| s.hit.attacker != id);
        }
        self.space.orbits.remove(&id);
        self.space.landed.remove(&id);
        self.capture.neutralised.remove(&id);
        self.capture.assimilating.remove(&id);
        self.capture.sieges.remove(&id);
        let slot = self.slot(entity.pos.body);
        let side = self.side_of(entity.owner);
        let surface = &mut self.surfaces[slot];
        surface.spatial.remove(id, entity.pos);
        let et = &self.rules.entity_types[&entity.type_id];
        if !airborne {
            surface.pathing.occupy(
                et,
                entity.pos.face,
                footprint(et, entity.pos, entity.facing),
                false,
                side,
            );
        }
        self.avoid.set(id, None, entity.pos);
        self.economy.idle.remove(&id);
        self.economy.dirty.remove(&id);
        self.economy.sites.remove(&id);
        self.refresh_income(id);
        if let Some(container) = entity.container_id {
            self.refresh_income(container);
        }
        if let Some(site) = entity.work_site
            && let Some(set) = self.economy.occupants.get_mut(&site)
        {
            set.remove(&id);
            if set.is_empty() {
                self.economy.occupants.remove(&site);
            }
        }
        self.release_site_workers(id);
        self.refresh_viewer(id);
        self.refresh_territory(id);
        if self.is_city_type(entity.type_id) {
            self.release_city(id);
        }
        if self.is_building(entity.type_id) && !airborne {
            self.index_building(id, entity.pos, false);
        }
        self.stats.orders_cancelled += entity.orders.len() as u64;
        self.pending.retain(|(order, _)| {
            if order.executor == id {
                self.stats.orders_cancelled += 1;
                false
            } else {
                true
            }
        });
        Ok(())
    }

    /// Returns exact radius matches on the centre's body in ascending id order, including
    /// the boundary; on a sphere the radius is measured across face edges and limited to
    /// half a face.
    pub fn entities_in_radius(&self, center: Pos, radius: u32) -> Vec<EntityId> {
        let Some(surface) = self.surface(center.body) else {
            return Vec::new();
        };
        let geo = &surface.geo;
        let radius = geo.clamp_radius(i64::from(radius)) as u32;
        let mut ids: Vec<_> = surface
            .spatial
            .candidates(geo, center, radius)
            .filter(|id| {
                self.entity(*id)
                    .is_some_and(|e| geo.within(e.pos, center, i64::from(radius)))
            })
            .collect();
        ids.sort_unstable();
        ids
    }

    /// Validates now and defers queue mutation until the next step. While commands are
    /// recorded ([`World::record_accepted`]), an accepted one is kept for [`World::take_accepted`].
    pub fn submit(&mut self, command: Command) -> Result<OrderId, SimError> {
        if self.accepted.is_none() {
            return self.submit_now(command);
        }
        let copy = command.clone();
        let id = self.submit_now(command)?;
        if let Some(accepted) = self.accepted.as_mut() {
            accepted.push(copy);
        }
        Ok(id)
    }

    /// Starts or stops keeping a copy of every command [`World::submit`] accepts between steps,
    /// for the journal of a match's leader. Stopping drops what was kept.
    pub fn record_accepted(&mut self, on: bool) {
        match (on, self.accepted.is_some()) {
            (true, false) => self.accepted = Some(Vec::new()),
            (false, _) => self.accepted = None,
            (true, true) => {}
        }
    }

    /// The commands accepted since the last call, in submit order; empty when none are
    /// recorded.
    pub fn take_accepted(&mut self) -> Vec<Command> {
        self.accepted
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    fn submit_now(&mut self, mut command: Command) -> Result<OrderId, SimError> {
        // A suspended player gives no order at all (task 264).
        if self.is_suspended(command.player) {
            return Err(SimError::Suspended);
        }
        // A city's new name is a setting given at once (task 144).
        if command.kind == crate::city_names::RENAME_CITY {
            return self.submit_rename(command);
        }
        // So is a capital move, which waits in the world, not in the city's queue (task 221).
        if command.kind == crate::succession::MOVE_CAPITAL {
            return self.submit_capital_move(command);
        }
        // An ascended player's only order needs no executor (task 76).
        if command.kind == "descend" {
            return self.submit_descent(command);
        }
        // So is the choice of a side and an avatar on ascending (task 232).
        if crate::Side::of_order(&command.kind).is_some() {
            return self.submit_path(command);
        }
        // And the orders that switch teams, applied at once (task 196).
        if matches!(
            command.kind.as_str(),
            crate::REQUEST_TEAM | crate::ACCEPT_TEAM | crate::DECLINE_TEAM | crate::LEAVE_TEAM
        ) {
            return self.submit_team(command);
        }
        // So do the orders that bring a body to life and paint it (task 77).
        // And the one that generates such a planet at random (task 258).
        if matches!(
            command.kind.as_str(),
            "bring_life" | "paint" | crate::REGENERATE
        ) {
            return self.submit_life(command);
        }
        // The good's powers of creation, applied at once (task 233).
        if matches!(
            command.kind.as_str(),
            crate::CREATE_BODY | crate::CREATE_STAR
        ) {
            return self.submit_creation(command);
        }
        // The evil's powers of destruction, applied at the next tick (task 234).
        if crate::is_destruction(&command.kind) {
            return self.submit_destruction(command);
        }
        // Placing, dialing and closing a stellarator, applied at once (task 235).
        if crate::is_stellarator_order(&command.kind) {
            return self.submit_stellarator(command);
        }
        // An ascended player's avatar moves and fights (task 232).
        if !self.avatar_order(command.player, command.executor, &command.kind) {
            self.check_orders_open(command.player)?;
        }
        let entity = self
            .entity(command.executor)
            .ok_or(SimError::UnknownExecutor(command.executor))?;
        if entity.neutralised {
            return Err(SimError::InactiveExecutor);
        }
        if entity.owner != command.player {
            return Err(SimError::ForeignOwner(command.executor));
        }
        // A unit aboard acts only once its carrier stands on a planet; it then steps out.
        if self.aboard_in_space(entity) {
            return Err(SimError::Aboard);
        }
        let kind = self
            .rules
            .order_kinds
            .get(&command.kind)
            .ok_or_else(|| SimError::UnknownKind(command.kind.clone()))?;
        let et = self
            .rules
            .entity_type(entity.type_id)
            .expect("spawn validates type");
        if !has_component(et, &kind.needs) {
            return Err(SimError::MissingComponent(kind.needs.clone()));
        }
        if !target_matches(&command, kind.target) {
            return Err(SimError::WrongTargetShape);
        }
        self.validate_craft(&command)?;
        self.validate_aircraft(&command)?;
        self.validate_space_order(&command)?;
        self.validate_transport(&command)?;
        self.validate_leap(&command)?;
        self.validate_go_through(&command)?;
        self.validate_airlift(&command)?;
        // Orbit can name a body's surface; an orbiting ship can attack that surface, and what
        // stands on a planet can attack what orbits it.
        let body = entity.pos.body;
        let orbital_attack = command.kind == "attack"
            && command
                .target_entity
                .is_some_and(|target| self.across_orbit(command.executor, target));
        // A ship in orbit fires at the ground of the planet below (task 142).
        let orbital_ground = command.kind == "attack_ground"
            && self.orbit(command.executor).is_some_and(|orbit| {
                command
                    .target_pos
                    .is_some_and(|p| p.body == orbit.body && self.geo(orbit.body).contains(p))
            });
        // Within the orbit it holds a ship moves, attack-moves and patrols over its planet.
        let orbit_move = matches!(command.kind.as_str(), "move" | "attack_move" | "patrol")
            && self.orbit(command.executor).is_some_and(|orbit| {
                command
                    .target_pos
                    .is_some_and(|p| p.body == orbit.body && self.geo(orbit.body).contains(p))
            });
        // Boarding, landing, unloading and trade check their own bodies.
        // So do a building's flight and landing (task 170b).
        let cross_body = matches!(
            command.kind.as_str(),
            "travel"
                | "orbit"
                | "enter"
                | "land"
                | "unload"
                | "trade"
                | "drop"
                | "fly"
                | "touch_down"
        ) || orbital_attack
            || orbital_ground
            || orbit_move;
        if !cross_body
            && (command.target_pos.is_some_and(|pos| pos.body != body)
                || command
                    .target_entity
                    .and_then(|id| self.entity(id))
                    .is_some_and(|target| target.pos.body != body))
        {
            return Err(SimError::OtherBody);
        }
        // A flat map clamps far goals onto itself; a sphere has no outside to clamp from.
        let geo = self.geo(body);
        if !cross_body && !geo.is_flat() && command.target_pos.is_some_and(|pos| !geo.contains(pos))
        {
            return Err(SimError::OutsideMap);
        }
        if command.kind == "harvest" {
            self.validate_harvest(&command)?;
        }
        if command.kind == "carry" {
            self.validate_carry(&command)?;
        }
        let route = if command.kind == "trade" {
            Some(self.validate_trade(&command)?)
        } else {
            None
        };
        self.validate_curfew(&command)?;
        self.validate_combat_order(&command)?;
        self.validate_rally_and_disband(&command)?;
        self.validate_tactics(&command)?;
        if matches!(
            command.kind.as_str(),
            crate::militia::CALL_UP | crate::militia::STAND_DOWN
        ) {
            self.militia_change(command.executor, &command.kind)?;
        }
        self.validate_trade_order(&command)?;
        let (payment, host) = self.validate_economy_order(&mut command)?;
        let next = self
            .next_order_id
            .checked_add(1)
            .ok_or(SimError::IdExhausted)?;
        let id = OrderId(self.next_order_id);
        self.entities[command.executor.0 as usize]
            .as_mut()
            .expect("checked executor")
            .idle_ticks = 0;
        self.economy.dirty.insert(command.executor);
        for (resource, amount) in &payment {
            *self
                .players
                .get_mut(&command.player)
                .expect("checked owner")
                .resources
                .entry(*resource)
                .or_default() -= amount;
        }
        let paid = payment
            .iter()
            .fold(0i64, |sum, (_, amount)| sum.saturating_add(*amount));
        if paid > 0
            && let Some(t) = self.tally_mut(command.player)
        {
            t.spent = t.spent.saturating_add(paid);
        }
        let total_ticks = if command.kind == "repair" {
            command
                .target_entity
                .and_then(|id| self.entity(id))
                .filter(|site| site.build_progress.is_some() && self.works_on(command.player, site))
                .map(|_| 0)
        } else {
            None
        };
        // Only a construction and a building's landing keep a facing (tasks 147, 170).
        let facing = if matches!(command.kind.as_str(), "construct" | "touch_down") {
            command.facing.unwrap_or(0)
        } else {
            0
        };
        self.pending.push((
            Order {
                id,
                player: command.player,
                executor: command.executor,
                kind: command.kind,
                subject: command.subject,
                target_entity: command.target_entity,
                target_pos: command.target_pos,
                facing,
                host,
                status: OrderStatus::Queued,
                progress_ticks: 0,
                issued_tick: self.tick,
                automatic: false,
                home: None,
                pace: None,
                engaged: None,
                movement: None,
                route: route.map(Box::new),
                payment,
                total_ticks,
                build_remainder: 0,
            },
            command.queue,
        ));
        self.next_order_id = next;
        Ok(id)
    }

    /// Finds idle work, applies inputs, chooses attack-move targets, advances entities
    /// by id, runs path searches, separates overlapping units, lands every hit of the
    /// tick together, and distributes income. Combat decisions see other entities as
    /// they were when the order phase began, so the id order of updates cannot decide
    /// who strikes first. Orders the step gives itself (idle work, automatic attacks) are
    /// not recorded for the journal: every world makes them alike.
    pub fn step(&mut self) {
        let recording = self.accepted.take();
        self.step_unrecorded();
        self.accepted = recording;
    }

    fn step_unrecorded(&mut self) {
        if self.tick == 0 {
            self.record_ages();
        }
        self.settle_teams();
        self.find_idle_work();
        self.find_trade_routes();
        self.acquire_idle();
        self.regenerate_energy();
        // Prices drift before this tick's trades, which then meet the drifted prices.
        self.drift_market();
        // The evil's powers first, so no order of the tick reaches what they destroy (task 234).
        if self
            .pending
            .iter()
            .any(|(o, _)| crate::is_destruction(&o.kind))
        {
            self.apply_destructions();
        }
        // Stellarators gone with a planet are forgotten and spent links close (task 235).
        if !self.stellarators.rings.is_empty() {
            self.advance_stellarators();
        }
        let mut applied = Vec::new();
        for (mut order, append) in std::mem::take(&mut self.pending) {
            if order.kind == "descend" {
                self.apply_descent(&order);
                continue;
            }
            if crate::Side::of_order(&order.kind).is_some() {
                self.apply_path(&order);
                continue;
            }
            if order.kind == "bring_life" {
                self.apply_bring_life(&order);
                continue;
            }
            if order.kind == "paint" {
                self.apply_paint(&order);
                continue;
            }
            if order.kind == crate::REGENERATE {
                self.apply_regenerate(&order);
                continue;
            }
            // An executor disbanded earlier in this loop takes no more orders.
            if self.entity(order.executor).is_none() {
                self.stats.orders_cancelled += 1;
                continue;
            }
            // A passenger given an order steps out of its landed carrier to obey it.
            if !self.step_out(order.executor) {
                self.stats.orders_cancelled += 1;
                continue;
            }
            // A rally point is a setting: it does not replace or join the producer's queue.
            if order.kind == "set_rally" {
                self.apply_rally(&order);
                continue;
            }
            // So are a combat stance and the order to pull down an own building.
            if order.kind == "stance" {
                self.apply_stance(&order);
                continue;
            }
            if order.kind == "raze" {
                self.apply_raze(&order);
                continue;
            }
            // Deleting is immediate too (task 142).
            if order.kind == "delete" {
                self.apply_delete(&order);
                continue;
            }
            // So are calling up militia and standing them down (task 141).
            if matches!(
                order.kind.as_str(),
                crate::militia::CALL_UP | crate::militia::STAND_DOWN
            ) {
                self.apply_militia(&order);
                continue;
            }
            // A trade at the market happens at once, at the price of that moment (task 107).
            if matches!(order.kind.as_str(), "buy" | "sell") {
                self.apply_trade(&order);
                continue;
            }
            // So are a building's lift-off, flight and landing (task 170): its queue stays.
            if matches!(order.kind.as_str(), "lift_off" | "fly" | "touch_down") {
                self.apply_airlift(&order);
                continue;
            }
            // A colony's governor switch is a setting too.
            if matches!(order.kind.as_str(), "pause_governor" | "resume_governor") {
                self.apply_governor(&order);
                continue;
            }
            if order.kind == "disband" && !append {
                self.despawn(order.executor).expect("checked executor");
                self.stats.orders_done += 1;
                continue;
            }
            if order.kind == "construct" {
                self.create_site(&mut order);
            }
            // A patrol never ends, so an order queued behind one could never run: it is refused.
            if append
                && order.kind != "patrol"
                && self
                    .entity(order.executor)
                    .and_then(|e| e.orders.back())
                    .is_some_and(|last| last.kind == "patrol")
            {
                self.stats.orders_cancelled += 1;
                continue;
            }
            // A trader's Stop switches its automatic route off, a route on again (task 223).
            self.note_trader_order(&order);
            if !append {
                self.cancel_orders(order.executor);
            } else {
                self.interrupt_harvest(order.executor);
            }
            if order.subject.is_some() {
                applied.push((order.executor, order.id));
            }
            self.entities[order.executor.0 as usize]
                .as_mut()
                .expect("despawn cancels pending orders")
                .orders
                .push_back(order);
        }
        if !applied.is_empty() {
            self.form_up(&applied);
            self.pace_formations(&applied);
        }
        self.acquire_attack_moves();
        self.settle_aircraft();
        self.settle_waiting_retypes();
        // `avoid.pos` mirrors every entity's position until the first move below.
        if self.has_enemies() {
            self.seen.clone_from(&self.avoid.pos);
        }
        let count = self.entities.len();
        let mut moved = Vec::new();
        for index in 1..count {
            let id = EntityId(index as u32);
            let Some(old) = self.entity(id).map(|e| e.pos) else {
                continue;
            };
            if self.entity(id).is_some_and(|e| e.container_id.is_some()) {
                continue;
            }
            // A unit in the air (task 169) flies on; its orders wait until it lands.
            let landed = if self.leaping(id) {
                self.fly_leap(id)
            } else if self.airborne(id) {
                // So does a building in the air (task 170): its queue is paused.
                self.fly_building(id);
                let new = self.entity(id).map(|e| e.pos);
                if let Some(new) = new.filter(|new| *new != old) {
                    self.relocate(id, old, new);
                }
                continue;
            } else if self.is_suspended(self.entity(id).expect("executor").owner) {
                // What a suspended player owns stands frozen (task 264).
                false
            } else {
                self.advance_executor(id);
                self.fire_turret(id);
                self.heal_idle(id);
                false
            };
            let new = self.entity(id).expect("executor persists").pos;
            if old != new {
                self.relocate(id, old, new);
            }
            if old != new || landed {
                moved.push(id);
            }
        }
        if !self.disbanded.is_empty() {
            self.remove_disbanded();
            moved.retain(|id| self.entity(*id).is_some());
        }
        self.run_path_searches();
        self.separate_units(&moved);
        self.trip_mines();
        self.depart_ships();
        self.seen.clear();
        self.fly_clouds();
        self.fire_shots();
        self.land_projectiles();
        self.raise_attack_alerts();
        self.remove_dead();
        if !self.ascension.fallen.is_empty() {
            self.defeat_fallen_avatars();
        }
        self.heal_avatars();
        self.decay_orbiters();
        self.recharge_shields();
        if !self.ascension.completing.is_empty() {
            self.complete_ascensions();
        }
        self.fade_stains();
        self.forget_blasts();
        self.forget_shield_events();
        self.forget_alerts();
        self.forget_jumps();
        self.update_captures();
        // The capital passes on, moves or is taken (task 221), before what players know of it.
        self.pass_capitals();
        self.remember_touched();
        self.update_intel();
        self.update_claims();
        self.reveal_routes();
        self.pay_income();
        for surface in &mut self.surfaces {
            surface.pathing.end_tick();
        }
        self.tick = self.tick.checked_add(1).expect("simulation tick exhausted");
        self.arrive_transits();
        self.update_victory();
        self.record_tally();
        // A suspended player's paid upkeep stands still (task 264).
        self.freeze_upkeep();
        // Last, so a world restored between two ticks blocks the same field tiles (task 156).
        self.power_fields();
        self.refresh_fields();
    }
}
