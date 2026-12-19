// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Perception: what the player has and what it is allowed to know, gathered once per
//! thought through the simulation's public queries.

use crate::{catalogue::Catalogue, memory::EnemySighting};
use rom_rules::{ActiveSources, DefId, EntityClass, Owned, ProductionMode, RampMode, Rules};
use rom_sim::{Entity, EntityId, PlayerId, Pos, Sighting, Topology, World};
use std::collections::{BTreeMap, BTreeSet};

/// Side of a threat-map cell in milli-tiles (8×8 tiles).
pub(crate) const CELL: i32 = 8000;
/// A store this large of every earned resource is a surplus worth spending.
pub(crate) const SURPLUS_STOCK: i64 = 1000;
/// Ticks after which an enemy unit that was not seen again is forgotten.
pub(crate) const UNIT_MEMORY_TICKS: u64 = 2400;

/// One own city.
#[derive(Debug, Clone, Copy)]
pub(crate) struct City {
    pub id: EntityId,
    pub pos: Pos,
    /// Built, standing and not being assimilated.
    pub complete: bool,
    /// Economic radius in milli-tiles.
    pub radius: i64,
    /// Border radius of the city type in milli-tiles.
    pub border: i64,
}

/// A coarse map cell: body, face and cell coordinates.
pub(crate) type Cell = (u32, u8, i32, i32);

/// The cell a position falls in.
pub(crate) fn cell_of(pos: Pos) -> Cell {
    (
        pos.body.0,
        pos.face,
        pos.x.div_euclid(CELL),
        pos.y.div_euclid(CELL),
    )
}

/// The player's own state and the public facts around it at one tick.
pub(crate) struct View<'a> {
    pub world: &'a World,
    pub rules: &'a Rules,
    pub cat: &'a Catalogue,
    pub me: PlayerId,
    pub tick: u64,
    pub faction: DefId,
    pub age: DefId,
    pub active: ActiveSources,
    pub owned: Owned,
    /// Resource balances, reduced as the plan spends them.
    pub purse: BTreeMap<DefId, i64>,
    pub pop_used: i64,
    pub pop_cap: i64,
    /// Population of units still in training queues.
    pub queued_pop: i64,
    /// Own cities, the capital first, then by id (task 221).
    pub cities: Vec<City>,
    /// Own entities in id order.
    pub own: Vec<&'a Entity>,
    /// Own entities plus queued trainings, by type.
    pub have: BTreeMap<DefId, i64>,
    /// The same, by the first type of the upgrade line.
    pub line_have: BTreeMap<DefId, i64>,
    /// Technologies in a research queue.
    pub researching: BTreeSet<DefId>,
    /// Producers with a research in their queue.
    pub researching_at: BTreeSet<EntityId>,
    /// Orders in each own producer's queue.
    pub queue_len: BTreeMap<EntityId, usize>,
    /// Unfinished own buildings a builder is assigned to.
    pub tended: BTreeSet<EntityId>,
    /// Workers walking to each gather site.
    pub inbound: BTreeMap<EntityId, i64>,
    /// Own entities already given an order during this thought.
    pub busy: BTreeSet<EntityId>,
    /// The brain's own spacing for the cities it founds, in milli-tiles
    /// (`Brain::set_city_spacing`, task 241); `None` keeps to the rules'.
    pub city_spacing: Option<i64>,
    /// Whether no site nearer than that is taken (`Brain::set_city_spacing_strict`).
    pub city_spacing_strict: bool,
    /// The movie's options of the brain (task 248), all off by default.
    pub showcase: crate::showcase::Showcase,
}

/// Whether an entity can take part in the economy or produce now.
pub(crate) fn operational(e: &Entity) -> bool {
    e.build_progress.is_none() && !e.neutralised && e.assimilation_until.is_none()
}

impl<'a> View<'a> {
    /// Gathers the view, or `None` when the player is not in the world.
    pub fn new(world: &'a World, cat: &'a Catalogue, me: PlayerId) -> Option<Self> {
        let rules: &Rules = world.rules();
        let player = world.players().find(|p| p.id == me)?;
        let active = player.active_sources();
        let own: Vec<&Entity> = world.entities().filter(|e| e.owner == me).collect();
        let owned: Owned = own
            .iter()
            .filter(|e| e.build_progress.is_none())
            .map(|e| e.type_id)
            .collect();
        let mut have: BTreeMap<DefId, i64> = BTreeMap::new();
        let mut researching = BTreeSet::new();
        let mut researching_at = BTreeSet::new();
        let mut queue_len = BTreeMap::new();
        let mut tended = BTreeSet::new();
        let mut inbound: BTreeMap<EntityId, i64> = BTreeMap::new();
        let mut queued_pop = 0;
        for e in &own {
            *have.entry(e.type_id).or_default() += 1;
            if !e.orders().is_empty() {
                queue_len.insert(e.id, e.orders().len());
            }
            for order in e.orders() {
                match (order.kind.as_str(), order.subject, order.target_entity) {
                    ("train", Some(subject), _) => {
                        *have.entry(subject).or_default() += 1;
                        queued_pop += rules.entity_types.get(&subject).map_or(0, |t| t.pop_cost);
                    }
                    ("research", Some(subject), _) => {
                        researching.insert(subject);
                        researching_at.insert(e.id);
                    }
                    ("construct" | "repair", _, Some(site)) => {
                        tended.insert(site);
                    }
                    ("harvest", _, Some(site)) if e.work_site != Some(site) => {
                        *inbound.entry(site).or_default() += 1;
                    }
                    _ => {}
                }
            }
        }
        let mut line_have: BTreeMap<DefId, i64> = BTreeMap::new();
        for (type_id, count) in &have {
            *line_have.entry(cat.root_of(*type_id)).or_default() += count;
        }
        // Automated colonies are their governors' business, not the brain's towns. The capital
        // comes first, then the others in id order: home is where the capital is (task 221).
        let capital = world.capital(me);
        let mut cities: Vec<City> = world
            .cities(me)
            .into_iter()
            .filter_map(|id| world.entity(id))
            .filter(|e| !world.is_colony_type(e.type_id))
            .map(|e| City {
                id: e.id,
                pos: e.pos,
                complete: operational(e),
                radius: world.city_economic_radius(e.id),
                border: rules.entity_types[&e.type_id]
                    .territory
                    .as_ref()
                    .map_or(0, |t| t.border_radius),
            })
            .collect();
        cities.sort_by_key(|c| (Some(c.id) != capital, c.id));
        Some(Self {
            world,
            rules,
            cat,
            me,
            tick: world.tick(),
            faction: player.faction,
            age: player.age,
            purse: player.resources.clone(),
            pop_used: world.population_used(me),
            pop_cap: world.population_cap(me),
            queued_pop,
            cities,
            own,
            owned,
            active,
            have,
            line_have,
            researching,
            researching_at,
            queue_len,
            tended,
            inbound,
            busy: BTreeSet::new(),
            city_spacing: None,
            city_spacing_strict: false,
            showcase: crate::showcase::Showcase::default(),
        })
    }

    /// The brain's own city spacing where it is wider than the rules' `city.spacing`
    /// (task 241); `None` otherwise.
    pub fn wide_spacing(&self) -> Option<i64> {
        let rules = self.rules.constant("city.spacing").unwrap_or(0);
        self.city_spacing.filter(|d| *d > rules)
    }

    /// How many times longer than at the default pace an income takes to pay a price, in
    /// percent: 100 at the default gathering rate, 1000 at 10 % (task 166). The pace is match
    /// setup, which every player sees.
    pub fn slowness(&self) -> i64 {
        10_000 / i64::from(self.world.pace().gather_rate.max(1))
    }

    /// `ticks` stretched by [`View::slowness`]: a span measured at the default pace.
    pub fn paced(&self, ticks: u64) -> u64 {
        ticks.saturating_mul(self.slowness().max(1) as u64) / 100
    }

    /// Ordinal of the player's age.
    /// How far the player's stores run over: the least store, in thousands, of the base
    /// resources it earns (0 when any of them is short or none is earned).
    pub fn surplus(&self) -> i64 {
        self.rules
            .resources
            .values()
            .filter(|r| {
                r.kind == rom_rules::ResourceKind::Base
                    && self.world.income(self.me, r.id).effective > 0
            })
            .map(|r| self.purse.get(&r.id).copied().unwrap_or(0).max(0) / SURPLUS_STOCK)
            .min()
            .unwrap_or(0)
    }

    pub fn age_ordinal(&self) -> i64 {
        self.rules.ages.get(&self.age).map_or(0, |a| a.ordinal)
    }

    /// Whether the roster lists a definition and its prerequisites are met.
    pub fn unlocked(&self, def: DefId) -> bool {
        self.rules.is_available(def, self.faction)
            && self.rules.is_unlocked(def, &self.active, &self.owned)
    }

    /// Whether a successor in the type's upgrade line is already unlocked.
    pub fn obsolete(&self, def: DefId) -> bool {
        self.cat
            .successors
            .get(&def)
            .into_iter()
            .flatten()
            .any(|next| self.rules.is_unlocked(*next, &self.active, &self.owned))
    }

    /// Whether a technology has been researched.
    pub fn researched(&self, tech: DefId) -> bool {
        self.active.contains(&tech)
    }

    /// Entities and queued trainings of a type.
    pub fn count(&self, type_id: DefId) -> i64 {
        self.have.get(&type_id).copied().unwrap_or(0)
    }

    /// Entities and queued trainings of a whole upgrade line.
    pub fn line_count(&self, type_id: DefId) -> i64 {
        self.line_have
            .get(&self.cat.root_of(type_id))
            .copied()
            .unwrap_or(0)
    }

    /// Whether a type is a city.
    pub fn is_city(&self, type_id: DefId) -> bool {
        self.rules
            .entity_types
            .get(&type_id)
            .and_then(|t| t.territory.as_ref())
            .is_some_and(|t| t.is_city)
    }

    /// Whether a type is an automated colony: a city outside the limit, with a governor.
    pub fn is_colony(&self, type_id: DefId) -> bool {
        self.world.is_colony_type(type_id)
    }

    /// Whether an entity type is a building.
    pub fn is_building(&self, type_id: DefId) -> bool {
        self.rules
            .entity_types
            .get(&type_id)
            .is_some_and(|t| t.class == EntityClass::Building)
    }

    /// Own working entities whose type has a production row for `product` in `mode`.
    pub fn producers(&self, mode: ProductionMode, product: DefId) -> Vec<&'a Entity> {
        self.own
            .iter()
            .copied()
            // A building in the air produces nothing until it lands (task 170).
            .filter(|e| operational(e) && e.container_id.is_none() && !self.world.airborne(e.id))
            .filter(|e| {
                self.rules
                    .production
                    .get(&e.type_id)
                    .into_iter()
                    .flatten()
                    .any(|p| p.mode == mode && p.product_def_id == product)
            })
            .collect()
    }

    /// Whether an own unit has nothing to do.
    pub fn is_idle(&self, e: &Entity) -> bool {
        e.orders().is_empty()
            && e.work_site.is_none()
            && e.container_id.is_none()
            && e.build_progress.is_none()
            && !self.busy.contains(&e.id)
    }

    /// Records one more planned entity of a type, with its population.
    pub fn note_planned(&mut self, type_id: DefId) {
        *self.have.entry(type_id).or_default() += 1;
        *self.line_have.entry(self.cat.root_of(type_id)).or_default() += 1;
    }

    /// The price of a definition as the simulation asks it now: base cost raised by the
    /// ramp for what the player owns or has queued of the type or its ramp group, then the
    /// player's cost modifiers.
    pub fn price(&self, def: DefId) -> Vec<(DefId, i64)> {
        let owned = self.rules.entity_type(def).map_or(0, |et| {
            self.have
                .iter()
                .filter(|(other, _)| match et.ramp_mode {
                    RampMode::None => false,
                    RampMode::PerType => **other == def,
                    RampMode::PerGroup => self
                        .rules
                        .entity_type(**other)
                        .is_some_and(|o| o.ramp_group == et.ramp_group),
                })
                .map(|(_, count)| *count)
                .sum::<i64>()
        });
        self.rules
            .cost_of_ramped(def, &self.active, u64::try_from(owned).unwrap_or(0))
    }

    /// The player's commerce cap: the most a capped resource pays per income period.
    pub fn commerce_cap(&self) -> i64 {
        let base = self.rules.constant("player.commerce_cap.base").unwrap_or(0);
        self.rules.player_stat("commerce_cap", base, &self.active)
    }

    /// What `raw` income of a base resource pays after the player's income modifiers, before
    /// the commerce cap (task 209: the age advances raise both).
    pub fn modified_income(&self, resource: DefId, raw: i64) -> i64 {
        self.rules
            .key(resource)
            .strip_prefix("res.")
            .map(|suffix| format!("income.{suffix}"))
            .filter(|stat| self.rules.stats.contains_key(stat))
            .map_or(raw, |stat| self.rules.player_stat(&stat, raw, &self.active))
    }

    /// How many cities the player may have.
    pub fn city_limit(&self) -> i64 {
        let base = self.rules.constant("player.city_limit.base").unwrap_or(0);
        self.rules.player_stat("city_limit", base, &self.active)
    }

    /// How many trade routes the player may run: two per own city and one per Commerce level
    /// (task 223).
    pub fn caravan_limit(&self) -> i64 {
        self.world.caravan_limit(self.me)
    }

    /// Distance between two positions in milli-tiles, or a large number when out of reach.
    pub fn distance(&self, a: Pos, b: Pos) -> u64 {
        self.world.distance(a, b).unwrap_or(u64::MAX / 4)
    }

    /// Distance between two positions for ordering by nearness (task 173): as [`View::distance`]
    /// where the simulation measures it (on a sphere, within half a face of each other); farther
    /// apart on one sphere, the chord between them in milli-tiles of its surface, a little short
    /// of the way round but in the same order.
    pub fn far(&self, a: Pos, b: Pos) -> u64 {
        far(self.world, a, b)
    }
}

/// [`View::far`] for any world: the simulation's distance where it measures one, else the chord
/// on one sphere; the most for points on different bodies.
pub(crate) fn far(world: &World, a: Pos, b: Pos) -> u64 {
    if let Some(d) = world.distance(a, b) {
        return d;
    }
    let Some(Topology::Cube(cube)) = world
        .surface(a.body)
        .filter(|_| a.body == b.body)
        .map(|s| s.topology())
    else {
        return u64::MAX / 4;
    };
    let point = |p: Pos| {
        cube.sphere_point(rom_geo::SurfacePos {
            face: p.face,
            x: i64::from(p.x),
            y: i64::from(p.y),
        })
    };
    let (p, q) = (point(a), point(b));
    let square: i128 = (0..3)
        .map(|i| (i128::from(p[i]) - i128::from(q[i])).pow(2))
        .sum();
    let chord = i128::from(rom_sim::integer_sqrt(square.max(0) as u128));
    // The sphere's radius is 2 n / π tiles.
    let n = i128::from(cube.n);
    (chord * 2 * n * 1_000_000_000 / (3_141_593 * i128::from(rom_geo::SPHERE_SCALE))) as u64
}

/// Entities of other players the brain may know about now, in a stable order.
pub(crate) fn sightings(
    world: &World,
    me: PlayerId,
    sees_all: bool,
) -> Vec<(EntityId, DefId, PlayerId, Pos)> {
    let hostile = |owner: PlayerId| owner != PlayerId(0) && world.enemies(me, owner);
    if sees_all {
        return world
            .entities()
            .filter(|e| hostile(e.owner) && e.container_id.is_none())
            .map(|e| (e.id, e.type_id, e.owner, e.pos))
            .collect();
    }
    world
        .visible_entities(me)
        .into_iter()
        .filter_map(|s| match s {
            Sighting::Live(e) if hostile(e.owner) => Some((e.id, e.type_id, e.owner, e.pos)),
            Sighting::Remembered(b) if hostile(b.owner) => Some((b.id, b.type_id, b.owner, b.pos)),
            _ => None,
        })
        .collect()
}

/// Updates the memory of enemies: what is seen now is refreshed, units not seen for a
/// while (or missing from a place in sight) fade, and buildings last as long as the
/// simulation's own fog memory keeps them.
pub(crate) fn remember(
    enemies: &mut BTreeMap<u32, EnemySighting>,
    world: &World,
    me: PlayerId,
    sees_all: bool,
) {
    let rules = world.rules();
    let tick = world.tick();
    let seen = sightings(world, me, sees_all);
    let mut now = BTreeSet::new();
    for (id, type_id, owner, pos) in seen {
        now.insert(id.0);
        enemies.insert(
            id.0,
            EnemySighting {
                type_id,
                owner,
                pos,
                tick,
                building: rules
                    .entity_types
                    .get(&type_id)
                    .is_some_and(|t| t.class == EntityClass::Building),
            },
        );
    }
    // A unit not seen again fades; one whose last place is in sight now has gone (or died).
    // What a player who is no longer an enemy owns is forgotten: it switched team (task 196).
    enemies.retain(|id, e| {
        world.enemies(me, e.owner)
            && (now.contains(id)
                || (!e.building
                    && tick.saturating_sub(e.tick) < UNIT_MEMORY_TICKS
                    && (sees_all
                        || !world.is_visible_on_body(
                            me,
                            e.pos.body,
                            e.pos.face,
                            e.pos.x.div_euclid(1000),
                            e.pos.y.div_euclid(1000),
                        ))))
    });
}

/// Whether a type has a weapon that strikes the ground from orbit (task 75).
pub(crate) fn bombards(rules: &Rules, type_id: DefId) -> bool {
    rules
        .entity_types
        .get(&type_id)
        .is_some_and(|t| t.weapons.iter().any(|w| w.orbit_only))
}

/// Whether a type fires up at what orbits its planet: a weapon at the `orbit` layer that is
/// not itself an orbital one (a ground battery).
pub(crate) fn guards_orbit(rules: &Rules, type_id: DefId) -> bool {
    rules.entity_types.get(&type_id).is_some_and(|t| {
        t.weapons
            .iter()
            .any(|w| !w.orbit_only && w.targets.iter().any(|l| l.layer == rom_rules::Layer::Orbit))
    })
}

/// Planets where the player has a city and sees an enemy that bombards from orbit over them,
/// or a blast of an enemy's area weapon on its own ground (task 75).
pub(crate) fn bombarded_bodies(view: &View<'_>) -> BTreeSet<rom_sim::BodyId> {
    let mine: BTreeSet<rom_sim::BodyId> = view.cities.iter().map(|c| c.pos.body).collect();
    let mut out = BTreeSet::new();
    let sees = |pos: Pos| {
        view.world.is_visible_on_body(
            view.me,
            pos.body,
            pos.face,
            pos.x.div_euclid(1000),
            pos.y.div_euclid(1000),
        )
    };
    for e in view.world.entities() {
        if !bombards(view.rules, e.type_id) || !view.world.enemies(view.me, e.owner) {
            continue;
        }
        if let Some(orbit) = view.world.orbit(e.id)
            && mine.contains(&orbit.body)
            && sees(orbit.pos)
        {
            out.insert(orbit.body);
        }
    }
    for blast in view.world.blasts() {
        if mine.contains(&blast.pos.body)
            && view.world.enemies(view.me, blast.owner)
            && sees(blast.pos)
        {
            out.insert(blast.pos.body);
        }
    }
    out
}

/// Fighting strength of a type: hit points times damage per second, scaled down.
pub(crate) fn strength(rules: &Rules, type_id: DefId) -> i64 {
    let Some(et) = rules.entity_types.get(&type_id) else {
        return 0;
    };
    let dps: i64 = et
        .weapons
        .iter()
        .map(|w| w.damage * w.shots.max(1) * 20 / crate::production::interval(et, w))
        .sum();
    et.hp * dps / 100
}

/// Known enemy strength per coarse cell.
pub(crate) fn threat_map(
    rules: &Rules,
    enemies: &BTreeMap<u32, EnemySighting>,
) -> BTreeMap<Cell, i64> {
    let mut map = BTreeMap::new();
    for enemy in enemies.values() {
        let value = strength(rules, enemy.type_id);
        if value > 0 {
            *map.entry(cell_of(enemy.pos)).or_default() += value;
        }
    }
    map
}
