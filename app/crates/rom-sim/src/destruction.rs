// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The evil path (task 234, `docs/ascended-play.md` section 3): an ascended player of the evil
//! destroys cities of the players it is not allied with; once it has destroyed
//! `ascended.evil_city_n` cities it destroys planets and resource bodies; once it has destroyed
//! `ascended.evil_planet_n` of those it destroys star systems; `ascended.evil_star_n` systems
//! win the match for it (`EndReason::AscendedVictory`). The galactic centre, its black hole and
//! Empyrean cannot be destroyed.
//!
//! Destroying is an edit made by an order during the match (the owner's extension of hard rule
//! 9): checked when the order is given, applied at the start of the next tick in integers and
//! submission order, saved and hashed. It removes only what it touches: the city's area, the
//! body with its surface, or the system with its plane, bodies and routes. Whatever still
//! pointed there (orders, rally points, remembered capitals, alerts) is forgotten with it.

use crate::{
    BodyId, BodyInfo, Command, EntityId, Order, OrderId, OrderStatus, PlayerId, Pos, SimError,
    World, combat::Wreck,
};
use rom_rules::{BodyKind, EntityClass};
use std::collections::{BTreeMap, BTreeSet};

/// The order kind that destroys a city (task 234): the target is the city.
pub const DESTROY_CITY: &str = "destroy_city";
/// The order kind that destroys a planet or a resource body (task 234): the target is its
/// marker in its system's plane.
pub const DESTROY_PLANET: &str = "destroy_planet";
/// The order kind that destroys a star system (task 234): the target is a point of its plane.
pub const DESTROY_STAR: &str = "destroy_star";

/// Defaults of the constants, used when the rules give none.
const CITY_N: i64 = 5;
const PLANET_N: i64 = 5;
const STAR_N: i64 = 5;
const CITY_COOLDOWN: i64 = 12_000;
const PLANET_COOLDOWN: i64 = 36_000;
const STAR_COOLDOWN: i64 = 72_000;

/// Whether `kind` is one of the evil's powers.
pub fn is_destruction(kind: &str) -> bool {
    matches!(kind, DESTROY_CITY | DESTROY_PLANET | DESTROY_STAR)
}

/// A city the evil destroyed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestroyedCity {
    /// The ascended player that destroyed it.
    pub by: PlayerId,
    /// Whose city it was.
    pub owner: PlayerId,
    /// Its name.
    pub name: String,
    /// Where it stood.
    pub pos: Pos,
    /// The tick it was destroyed.
    pub tick: u64,
}

/// A body that left the universe: destroyed itself, or lost with its system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestroyedBody {
    /// The ascended player that destroyed it.
    pub by: PlayerId,
    /// The tick it was destroyed.
    pub tick: u64,
    /// The system it belonged to.
    pub system: u32,
    /// What it was.
    pub kind: BodyKind,
    /// Its name.
    pub name: String,
    /// Its orbit, system units; where its debris ring is drawn.
    pub orbit_radius: i32,
    /// Its place on the orbit, millidegrees.
    pub orbit_angle_mdeg: i32,
    /// Whether it was the target of the power (counted once), not lost with its system.
    pub target: bool,
}

/// A star system the evil destroyed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestroyedSystem {
    /// The ascended player that destroyed it.
    pub by: PlayerId,
    /// The tick it was destroyed.
    pub tick: u64,
    /// Its name.
    pub name: String,
    /// Where it stood on the star map, map units.
    pub x: i32,
    /// Where it stood on the star map, map units.
    pub y: i32,
    /// Where it stood on the star map, map units.
    pub z: i32,
    /// Its star cluster.
    pub cluster: Option<u32>,
}

/// What the evil destroyed (hashed while not empty, saved).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct DestructionState {
    pub cities: BTreeMap<EntityId, DestroyedCity>,
    pub bodies: BTreeMap<BodyId, DestroyedBody>,
    pub systems: BTreeMap<u32, DestroyedSystem>,
}

/// The evil path's state in a [`crate::Snapshot`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DestructionSnapshot {
    /// Destroyed cities, in the id order the cities had.
    pub cities: Vec<(EntityId, DestroyedCity)>,
    /// Bodies gone, in body order.
    pub bodies: Vec<(BodyId, DestroyedBody)>,
    /// Systems gone, in system order.
    pub systems: Vec<(u32, DestroyedSystem)>,
}

/// Where an ascended player of the evil stands on its path, for views and computer players.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvilProgress {
    /// Cities it destroyed.
    pub cities: u32,
    /// Cities it must destroy before it destroys planets.
    pub cities_needed: u32,
    /// Planets and resource bodies it destroyed.
    pub planets: u32,
    /// Planets it must destroy before it destroys star systems.
    pub planets_needed: u32,
    /// Star systems it destroyed.
    pub systems: u32,
    /// Systems that win the match.
    pub systems_needed: u32,
    /// The tick from which it may destroy a city again.
    pub city_ready: u64,
    /// The tick from which it may destroy a planet again.
    pub planet_ready: u64,
    /// The tick from which it may destroy a star system again.
    pub system_ready: u64,
    /// The length of the city cooldown, ticks.
    pub city_cooldown: u64,
    /// The length of the planet cooldown, ticks.
    pub planet_cooldown: u64,
    /// The length of the star system cooldown, ticks.
    pub system_cooldown: u64,
}

impl EvilProgress {
    /// Whether the power to destroy planets is open.
    pub fn planets_open(&self) -> bool {
        self.cities >= self.cities_needed
    }

    /// Whether the power to destroy star systems is open.
    pub fn systems_open(&self) -> bool {
        self.planets >= self.planets_needed
    }
}

impl World {
    fn evil_constant(&self, key: &str, default: i64) -> i64 {
        self.rules.constant(key).unwrap_or(default).max(0)
    }

    /// Where an ascended player of the evil stands on its path; `None` for anyone else.
    pub fn evil_progress(&self, player: PlayerId) -> Option<EvilProgress> {
        let path = self.ascended_path(player)?;
        if path.side != crate::Side::Evil || !self.is_ascended(player) {
            return None;
        }
        let count = |key: &str, default: i64| self.evil_constant(key, default).min(1 << 20) as u32;
        let ticks = |key: &str, default: i64| self.evil_constant(key, default) as u64;
        Some(EvilProgress {
            cities: path.cities_destroyed,
            cities_needed: count("ascended.evil_city_n", CITY_N),
            planets: path.planets_destroyed,
            planets_needed: count("ascended.evil_planet_n", PLANET_N),
            systems: path.systems_destroyed,
            systems_needed: count("ascended.evil_star_n", STAR_N).max(1),
            city_ready: path.city_ready,
            planet_ready: path.planet_ready,
            system_ready: path.system_ready,
            city_cooldown: ticks("ascended.destroy_city_cooldown", CITY_COOLDOWN),
            planet_cooldown: ticks("ascended.destroy_planet_cooldown", PLANET_COOLDOWN),
            system_cooldown: ticks("ascended.destroy_star_cooldown", STAR_COOLDOWN),
        })
    }

    /// Whether `player` has destroyed the star systems that win the match.
    pub(crate) fn evil_won(&self, player: PlayerId) -> bool {
        self.evil_progress(player)
            .is_some_and(|e| e.systems >= e.systems_needed)
    }

    fn evil_check(&self, player: PlayerId) -> Result<EvilProgress, SimError> {
        if !self.is_ascended(player) {
            return Err(SimError::OrdersClosed);
        }
        self.evil_progress(player).ok_or(SimError::NotEvil)
    }

    /// The destroyed cities, in the id order the cities had.
    pub fn destroyed_cities(&self) -> impl Iterator<Item = (EntityId, &DestroyedCity)> + '_ {
        self.destruction.cities.iter().map(|(id, c)| (*id, c))
    }

    /// The bodies that left the universe, in body order.
    pub fn destroyed_bodies(&self) -> impl Iterator<Item = (BodyId, &DestroyedBody)> + '_ {
        self.destruction.bodies.iter().map(|(id, b)| (*id, b))
    }

    /// The destroyed star systems, in system order.
    pub fn destroyed_systems(&self) -> impl Iterator<Item = (u32, &DestroyedSystem)> + '_ {
        self.destruction.systems.iter().map(|(id, s)| (*id, s))
    }

    /// Whether `body` was destroyed.
    pub fn is_destroyed(&self, body: BodyId) -> bool {
        self.destruction.bodies.contains_key(&body)
    }

    /// The highest body id the universe ever held, destroyed bodies included: ids are never
    /// given twice.
    pub(crate) fn last_body_id(&self) -> Option<u32> {
        let live = self.bodies().last().map(|b| b.id.0);
        let gone = self.destruction.bodies.keys().next_back().map(|b| b.0);
        live.max(gone)
    }

    /// The highest system id the universe ever held, destroyed systems included.
    pub(crate) fn last_system_id(&self) -> Option<u32> {
        let live = self.systems().iter().map(|s| s.id).max();
        let gone = self.destruction.systems.keys().next_back().copied();
        live.max(gone)
    }

    /// Whether a player allied with `player` (not `player` itself, nor the neutral player) has
    /// anything on the bodies `bodies`, in their orbits, in transit to or from `system`, or holds
    /// a claim on one of them.
    fn allies_there(&self, player: PlayerId, bodies: &[BodyId], system: Option<u32>) -> bool {
        let ally =
            |owner: PlayerId| owner != PlayerId(0) && owner != player && self.allied(player, owner);
        self.owned_there(bodies, system, ally)
    }

    /// Whether a suspended player (task 264) has anything on the bodies `bodies`, in their
    /// orbits, in transit to or from `system`, or holds a claim on one of them: its domain is
    /// protected.
    fn suspended_there(&self, bodies: &[BodyId], system: Option<u32>) -> bool {
        !self.suspended.is_empty()
            && self.owned_there(bodies, system, |owner| self.suspended.contains(&owner))
    }

    /// Whether an owner for whom `ally` holds has anything on the bodies `bodies`, in their
    /// orbits, in transit to or from `system`, or holds a claim on one of them.
    fn owned_there(
        &self,
        bodies: &[BodyId],
        system: Option<u32>,
        ally: impl Fn(PlayerId) -> bool,
    ) -> bool {
        self.entities().any(|e| {
            ally(e.owner)
                && (bodies.contains(&e.pos.body)
                    || self
                        .space
                        .orbits
                        .get(&e.id)
                        .is_some_and(|o| bodies.contains(&o.body)))
        }) || self
            .space
            .claims
            .iter()
            .any(|(b, holder)| bodies.contains(b) && ally(*holder))
            || system.is_some_and(|s| {
                self.space
                    .transits
                    .values()
                    .any(|t| ally(t.entity.owner) && (t.origin == s || t.destination == s))
            })
    }

    /// Checks that `player` may destroy the city `city` now: an ascended player of the evil
    /// whose power is ready, and a city of a player it is not allied with.
    pub fn destroy_city_check(&self, player: PlayerId, city: EntityId) -> Result<(), SimError> {
        let progress = self.evil_check(player)?;
        if self.tick < progress.city_ready {
            return Err(SimError::PowerCooling);
        }
        let e = self.entity(city).ok_or(SimError::NotAForeignCity)?;
        if !self.is_city_type(e.type_id) || e.owner == PlayerId(0) {
            return Err(SimError::NotAForeignCity);
        }
        if self.allied(player, e.owner) {
            return Err(SimError::AlliedTarget);
        }
        if self.is_suspended(e.owner) {
            return Err(SimError::SuspendedTarget);
        }
        Ok(())
    }

    /// Checks that `player` may destroy the body whose marker is `marker` now and returns the
    /// body: an ascended player of the evil whose power is open and ready, a habitable planet or
    /// a resource body (never Empyrean, a star or the black hole), where no ally of the player
    /// has anything.
    pub fn destroy_planet_check(
        &self,
        player: PlayerId,
        marker: EntityId,
    ) -> Result<BodyId, SimError> {
        let progress = self.evil_check(player)?;
        if !progress.planets_open() {
            return Err(SimError::PowerLocked);
        }
        if self.tick < progress.planet_ready {
            return Err(SimError::PowerCooling);
        }
        let body = self
            .body_of_marker(marker)
            .and_then(|b| self.body(b))
            .filter(|b| matches!(b.kind, BodyKind::Habitable | BodyKind::Resource))
            .ok_or(SimError::NotDestructible)?;
        if self.allies_there(player, &[body.id], None) {
            return Err(SimError::AlliedTarget);
        }
        if self.suspended_there(&[body.id], None) {
            return Err(SimError::SuspendedTarget);
        }
        Ok(body.id)
    }

    /// Checks that `player` may destroy the star system whose plane holds `at` now and returns
    /// the system: an ascended player of the evil whose power is open and ready, any system but
    /// the galactic centre, where no ally of the player has anything.
    pub fn destroy_star_check(&self, player: PlayerId, at: Pos) -> Result<u32, SimError> {
        let progress = self.evil_check(player)?;
        if !progress.systems_open() {
            return Err(SimError::PowerLocked);
        }
        if self.tick < progress.system_ready {
            return Err(SimError::PowerCooling);
        }
        let system = self
            .system_space(at.body)
            .ok_or(SimError::NotDestructible)?;
        let bodies: Vec<BodyId> = self
            .bodies()
            .iter()
            .filter(|b| b.system == system)
            .map(|b| b.id)
            .collect();
        if self.bodies().iter().any(|b| {
            b.system == system && matches!(b.kind, BodyKind::BlackHole | BodyKind::Celestial)
        }) {
            return Err(SimError::NotDestructible);
        }
        if self.allies_there(player, &bodies, Some(system)) {
            return Err(SimError::AlliedTarget);
        }
        if self.suspended_there(&bodies, Some(system)) {
            return Err(SimError::SuspendedTarget);
        }
        Ok(system)
    }

    /// Checks a `destroy_city`, `destroy_planet` or `destroy_star` command (no executor) and
    /// queues it for the next tick; a player has one power waiting at most.
    pub(crate) fn submit_destruction(&mut self, command: Command) -> Result<OrderId, SimError> {
        if !self.rules.order_kinds.contains_key(&command.kind) {
            return Err(SimError::UnknownKind(command.kind));
        }
        if command.subject.is_some() || command.text.is_some() {
            return Err(SimError::WrongTargetShape);
        }
        match (
            command.kind.as_str(),
            command.target_entity,
            command.target_pos,
        ) {
            (DESTROY_CITY, Some(city), None) => self.destroy_city_check(command.player, city)?,
            (DESTROY_PLANET, Some(marker), None) => {
                self.destroy_planet_check(command.player, marker)?;
            }
            (DESTROY_STAR, None, Some(at)) => {
                self.destroy_star_check(command.player, at)?;
            }
            _ => return Err(SimError::WrongTargetShape),
        }
        if self
            .pending
            .iter()
            .any(|(o, _)| o.player == command.player && is_destruction(&o.kind))
        {
            return Err(SimError::PowerCooling);
        }
        let next = self
            .next_order_id
            .checked_add(1)
            .ok_or(SimError::IdExhausted)?;
        let id = OrderId(self.next_order_id);
        let mut order = Order::internal(
            command.player,
            EntityId(0),
            &command.kind,
            command.target_entity,
            command.target_pos,
        );
        order.id = id;
        order.status = OrderStatus::Queued;
        order.issued_tick = self.tick;
        order.automatic = false;
        self.pending.push((order, false));
        self.next_order_id = next;
        Ok(id)
    }

    /// Applies the powers of the evil waiting at the start of a tick, in submission order,
    /// before every other order; then forgets every order, rally point and memory that pointed
    /// at what is gone.
    pub(crate) fn apply_destructions(&mut self) {
        let (powers, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|(o, _)| is_destruction(&o.kind));
        self.pending = rest;
        let mut gone = Gone::default();
        for (order, _) in powers {
            let player = order.player;
            let applied = match order.kind.as_str() {
                DESTROY_CITY => order
                    .target_entity
                    .filter(|c| self.destroy_city_check(player, *c).is_ok())
                    .map(|city| self.destroy_city(player, city)),
                DESTROY_PLANET => order
                    .target_entity
                    .and_then(|m| self.destroy_planet_check(player, m).ok())
                    .map(|body| self.destroy_planet(player, body, &mut gone)),
                _ => order
                    .target_pos
                    .and_then(|at| self.destroy_star_check(player, at).ok())
                    .map(|system| self.destroy_system(player, system, &mut gone)),
            };
            match applied {
                Some(()) => self.stats.orders_done += 1,
                None => self.stats.orders_failed += 1,
            }
        }
        if !gone.bodies.is_empty() {
            self.forget_gone(&gone);
        }
    }

    /// Removes an entity destroyed by a power: counted as its owner's loss, leaving ruins (a
    /// stain, and a wreck for a complete building) when `ruins`.
    fn annihilate(&mut self, id: EntityId, ruins: bool) {
        let Some(e) = self.entity(id) else {
            return; // aboard a carrier removed before it
        };
        let (owner, type_id, pos, facing, complete) = (
            e.owner,
            e.type_id,
            e.pos,
            e.facing,
            e.build_progress.is_none(),
        );
        if owner != PlayerId(0) {
            *self.stats.losses.entry(owner).or_default() += 1;
        }
        if ruins {
            self.leave_stain(id);
            if complete && self.rules.entity_types[&type_id].class == EntityClass::Building {
                self.wrecks.push(Wreck {
                    id,
                    tick: self.tick,
                    pos,
                    type_id,
                    owner,
                    facing,
                });
            }
        }
        self.despawn(id).expect("live entity");
    }

    /// Destroys a city: it and everything of every player within its area (its economic
    /// radius) and every building of its economy; buildings leave ruins. The nodes of nature
    /// stay.
    fn destroy_city(&mut self, player: PlayerId, city: EntityId) {
        let e = self.entity(city).expect("checked city");
        let (owner, pos) = (e.owner, e.pos);
        let radius = self.city_economic_radius(city).max(0);
        let name = self.city_name(city).map_or_else(String::new, str::to_owned);
        let mut victims: BTreeSet<EntityId> = self
            .entities_in_radius(pos, radius.min(i64::from(u32::MAX)) as u32)
            .into_iter()
            .chain(
                self.entities()
                    .filter(|e| e.city_id == Some(city))
                    .map(|e| e.id),
            )
            .filter(|id| {
                self.entity(*id)
                    .is_some_and(|e| e.owner != PlayerId(0) && !self.is_avatar(e.id))
            })
            .collect();
        victims.insert(city);
        for id in victims {
            self.annihilate(id, true);
        }
        let tick = self.tick;
        self.destruction.cities.insert(
            city,
            DestroyedCity {
                by: player,
                owner,
                name,
                pos,
                tick,
            },
        );
        let cooldown = self.evil_constant("ascended.destroy_city_cooldown", CITY_COOLDOWN) as u64;
        if let Some(path) = self.ascension.paths.get_mut(&player) {
            path.cities_destroyed += 1;
            path.city_ready = tick + cooldown;
        }
    }

    /// Destroys a planet or resource body, counted once for `player`.
    fn destroy_planet(&mut self, player: PlayerId, body: BodyId, gone: &mut Gone) {
        self.remove_body(player, body, true, gone);
        let cooldown =
            self.evil_constant("ascended.destroy_planet_cooldown", PLANET_COOLDOWN) as u64;
        let tick = self.tick;
        if let Some(path) = self.ascension.paths.get_mut(&player) {
            path.planets_destroyed += 1;
            path.planet_ready = tick + cooldown;
        }
    }

    /// Destroys a star system: every body of it, every ship in its plane and in transit to or
    /// from it; its routes close.
    fn destroy_system(&mut self, player: PlayerId, system: u32, gone: &mut Gone) {
        let info = self
            .systems()
            .iter()
            .find(|s| s.id == system)
            .cloned()
            .expect("checked system");
        let mut bodies: Vec<(bool, BodyId)> = self
            .bodies()
            .iter()
            .filter(|b| b.system == system)
            .map(|b| (b.kind == BodyKind::Star, b.id))
            .collect();
        // The planets first, the star and its plane last.
        bodies.sort_unstable();
        for (_, body) in bodies {
            self.remove_body(player, body, false, gone);
        }
        let ships: Vec<EntityId> = self
            .space
            .transits
            .iter()
            .filter(|(_, t)| t.origin == system || t.destination == system)
            .map(|(id, _)| *id)
            .collect();
        for id in ships {
            let transit = self.space.transits.remove(&id).expect("listed transit");
            let e = &transit.entity;
            self.types
                .remove(e.owner, e.type_id, e.id, e.build_progress.is_some());
            self.stats.orders_cancelled += e.orders.len() as u64;
            *self.stats.losses.entry(e.owner).or_default() += 1;
        }
        self.universe
            .routes
            .retain(|r| r.system_a != system && r.system_b != system);
        self.universe
            .figure
            .retain(|(a, b)| *a != system && *b != system);
        self.universe.systems.retain(|s| s.id != system);
        for charted in self.space.charted.values_mut() {
            charted.retain(|(a, b)| *a != system && *b != system);
        }
        self.space.charted.retain(|_, routes| !routes.is_empty());
        self.creation.stars.remove(&system);
        gone.systems.insert(system);
        let tick = self.tick;
        self.destruction.systems.insert(
            system,
            DestroyedSystem {
                by: player,
                tick,
                name: info.name,
                x: info.x,
                y: info.y,
                z: info.z,
                cluster: info.cluster,
            },
        );
        let cooldown = self.evil_constant("ascended.destroy_star_cooldown", STAR_COOLDOWN) as u64;
        if let Some(path) = self.ascension.paths.get_mut(&player) {
            path.systems_destroyed += 1;
            path.system_ready = tick + cooldown;
        }
    }

    /// Takes a body out of the universe with everything on its surface and in its orbit, its
    /// marker, claim, dormant or living surface and its surface itself.
    fn remove_body(&mut self, player: PlayerId, body: BodyId, target: bool, gone: &mut Gone) {
        let info: BodyInfo = self.body(body).cloned().expect("listed body");
        let marker = self.space.markers.remove(&body);
        let victims: Vec<EntityId> = self
            .entities()
            .filter(|e| {
                e.pos.body == body
                    || Some(e.id) == marker
                    || self.space.orbits.get(&e.id).is_some_and(|o| o.body == body)
            })
            .map(|e| e.id)
            .collect();
        for id in victims {
            self.annihilate(id, false);
        }
        self.space.positions.remove(&body);
        self.space.claims.remove(&body);
        self.life.dormant.remove(&body);
        self.life.living.remove(&body);
        self.creation.bodies.remove(&body);
        self.homes.retain(|_, home| *home != body);
        if self.slot_of(body).is_some() {
            self.remove_map(body);
        }
        self.universe.bodies.retain(|b| b.id != body);
        gone.bodies.insert(body);
        self.destruction.bodies.insert(
            body,
            DestroyedBody {
                by: player,
                tick: self.tick,
                system: info.system,
                kind: info.kind,
                name: info.name,
                orbit_radius: info.orbit_radius,
                orbit_angle_mdeg: info.orbit_angle_mdeg,
                target,
            },
        );
    }

    /// Removes a body's surface, its ground no longer counted for the territory victory; every
    /// entity on it is gone already.
    fn remove_map(&mut self, body: BodyId) {
        let slot = self.slot(body);
        let surface = self.surfaces.remove(slot);
        let ownable = self
            .body(body)
            .is_none_or(|b| b.kind != BodyKind::Celestial);
        if ownable {
            let ground = surface
                .map
                .terrain
                .iter()
                .filter(|t| self.rules.terrains[t].layer == rom_rules::Layer::Ground)
                .count() as u64;
            self.victory.ownable_tiles = self.victory.ownable_tiles.saturating_sub(ground);
        }
        let size = self
            .surfaces
            .iter()
            .map(|s| s.body().0 as usize + 1)
            .max()
            .unwrap_or(0);
        self.slots = vec![u32::MAX; size];
        for (slot, s) in self.surfaces.iter().enumerate() {
            self.slots[s.body().0 as usize] = slot as u32;
        }
        // The surveys are kept by slot: the slots after it move down by one.
        self.intel.surveys = std::mem::take(&mut self.intel.surveys)
            .into_iter()
            .filter(|(_, s)| *s != slot)
            .map(|(p, s)| (p, if s > slot { s - 1 } else { s }))
            .collect();
    }

    /// Forgets what pointed at the bodies and systems gone: orders aimed there (the whole queue
    /// of an entity that had one), orders waiting for the next tick, rally points, hits and
    /// shots, remembered capitals, alerts, the views' blasts and wrecks, and where ships last
    /// arrived from.
    fn forget_gone(&mut self, gone: &Gone) {
        let at = |pos: &Option<Pos>| pos.is_some_and(|p| gone.bodies.contains(&p.body));
        let aimed = |o: &Order| at(&o.target_pos) || at(&o.home);
        let stale: Vec<EntityId> = self
            .entities()
            .filter(|e| {
                e.orders.iter().any(|o| {
                    aimed(o)
                        || o.movement.as_ref().is_some_and(|m| {
                            gone.bodies.contains(&m.goal.body)
                                || m.waypoints.iter().any(|w| gone.bodies.contains(&w.body))
                        })
                })
            })
            .map(|e| e.id)
            .collect();
        for id in stale {
            self.cancel_entity_orders(id);
        }
        let before = self.pending.len();
        self.pending.retain(|(o, _)| !aimed(o));
        self.stats.orders_cancelled += (before - self.pending.len()) as u64;
        for transit in self.space.transits.values_mut() {
            if transit.entity.orders.iter().any(aimed) {
                self.stats.orders_cancelled += transit.entity.orders.len() as u64;
                transit.entity.orders.clear();
            }
        }
        self.rallies.retain(|_, rally| match rally {
            crate::rally::Rally::Point(p) => !gone.bodies.contains(&p.body),
            crate::rally::Rally::Entity(_) => true,
        });
        for flight in self.lifted.values_mut() {
            if flight
                .target()
                .is_some_and(|p| gone.bodies.contains(&p.body))
            {
                flight.goal = None;
                flight.landing = None;
            }
        }
        self.hits.retain(|h| !at(&h.ground));
        self.shots.retain(|s| {
            !gone.bodies.contains(&s.origin.body) && !gone.bodies.contains(&s.target_pos.body)
        });
        self.intel
            .capitals
            .retain(|_, m| !gone.bodies.contains(&m.pos.body));
        self.alert
            .alerts
            .retain(|a| !gone.bodies.contains(&a.pos.body));
        self.alert.last.retain(|(_, area), _| match area {
            crate::alerts::AlertArea::Body(b) => !gone.bodies.contains(b),
            _ => true,
        });
        self.blasts.retain(|b| !gone.bodies.contains(&b.pos.body));
        self.wrecks.retain(|w| !gone.bodies.contains(&w.pos.body));
        self.strikes.retain(|s| !gone.systems.contains(&s.system));
    }

    /// The evil path's state for a snapshot.
    pub(crate) fn destruction_snapshot(&self) -> DestructionSnapshot {
        let d = &self.destruction;
        DestructionSnapshot {
            cities: d.cities.iter().map(|(k, v)| (*k, v.clone())).collect(),
            bodies: d.bodies.iter().map(|(k, v)| (*k, v.clone())).collect(),
            systems: d.systems.iter().map(|(k, v)| (*k, v.clone())).collect(),
        }
    }

    /// Takes back the evil path's state from a snapshot: nothing destroyed is still in the
    /// universe.
    pub(crate) fn restore_destruction(
        &mut self,
        snapshot: DestructionSnapshot,
    ) -> Result<(), SimError> {
        if snapshot.bodies.iter().any(|(b, _)| self.body(*b).is_some())
            || snapshot
                .systems
                .iter()
                .any(|(s, _)| self.systems().iter().any(|i| i.id == *s))
        {
            return Err(SimError::InvalidSnapshot(
                "a destroyed body or system the universe still holds",
            ));
        }
        self.destruction = DestructionState {
            cities: snapshot.cities.into_iter().collect(),
            bodies: snapshot.bodies.into_iter().collect(),
            systems: snapshot.systems.into_iter().collect(),
        };
        Ok(())
    }
}

/// The bodies and systems removed while the powers of one tick were applied.
#[derive(Debug, Default)]
struct Gone {
    bodies: BTreeSet<BodyId>,
    systems: BTreeSet<u32>,
}
