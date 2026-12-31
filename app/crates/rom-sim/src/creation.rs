// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The good path (task 233, `docs/ascended-play.md` section 2): an ascended player of the good
//! terraforms (brings bodies to life and paints them, task 77); once it has terraformed
//! `ascended.good_terraform_n` bodies it creates planet bodies on free orbits; once it has
//! brought `ascended.good_create_n` of its own creations to life it creates stars, each a new
//! system joined to the jump network by the map's route rule; `ascended.good_star_n` stars win
//! the match for it (`EndReason::AscendedVictory`).
//!
//! Creating is an edit made by an order during the match (the owner's extension of hard rule
//! 9): applied at once when the order is given, in integers, saved and hashed; it adds only the
//! body, or the system with its plane and routes.

use crate::{
    BodyId, BodyInfo, Command, DormantSurface, MapGrid, OrderId, PlayerId, Pos, RouteInfo,
    SimError, SystemInfo, Topology, World, space::sine,
};
use rom_geo::starmap::{self, MapPoint};
use rom_rules::{BodyKind, EntityClass, Layer};
use std::collections::BTreeMap;

/// The order kind that creates a planet body on a free orbit (task 233).
pub const CREATE_BODY: &str = "create_body";
/// The order kind that creates a star at a point of the star map (task 233).
pub const CREATE_STAR: &str = "create_star";

/// Defaults of the constants, used when the rules give none.
const TERRAFORM_N: i64 = 5;
const CREATE_N: i64 = 5;
const STAR_N: i64 = 5;
const BODY_COOLDOWN: i64 = 6_000;
const STAR_COOLDOWN: i64 = 12_000;
const ORBIT_CLEARANCE: i64 = 3_000;
const STAR_SPACING: i64 = 60;
const STAR_REACH: i64 = 12_000;

/// Tiles of a system's plane from the star to its outermost orbit, at most; the plane has
/// [`PLANE_MARGIN`] more tiles beyond it on every side.
const PLANE_TILES: i64 = 240;
const PLANE_MARGIN: i64 = 16;

/// A planet body an ascended player created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreatedBody {
    /// Its creator.
    pub by: PlayerId,
    /// The tick it was created.
    pub tick: u64,
}

/// A star system an ascended player created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreatedStar {
    /// Its creator.
    pub by: PlayerId,
    /// The tick it was created.
    pub tick: u64,
    /// The star's kind, drawn from the match's generator when it was made; views colour the star
    /// by it.
    pub kind: u32,
    /// The outermost orbit its plane is laid out for, system units (`ascended.star_reach`).
    pub reach: i32,
}

/// What the good path made, and the dormant surface a created body is given.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct CreationState {
    /// The dormant surface of the match's resource bodies (task 77), kept from setup.
    pub template: Option<DormantSurface>,
    /// Created bodies, by body.
    pub bodies: BTreeMap<BodyId, CreatedBody>,
    /// Created star systems, by system.
    pub stars: BTreeMap<u32, CreatedStar>,
}

/// The good path's state in a [`crate::Snapshot`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CreationSnapshot {
    /// The dormant surface a created body is given.
    pub template: Option<DormantSurface>,
    /// Created bodies, in body order.
    pub bodies: Vec<(BodyId, CreatedBody)>,
    /// Created star systems, in system order.
    pub stars: Vec<(u32, CreatedStar)>,
}

/// Where an ascended player of the good stands on its path, for views and computer players.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GoodProgress {
    /// Bodies it brought to life on this path.
    pub terraformed: u32,
    /// Bodies it must bring to life before it creates planet bodies.
    pub terraform_needed: u32,
    /// Bodies it created and brought to life.
    pub created_living: u32,
    /// Created bodies it must bring to life before it creates stars.
    pub create_needed: u32,
    /// Stars it created.
    pub stars: u32,
    /// Stars that win the match.
    pub stars_needed: u32,
    /// The tick from which it may create a planet body again.
    pub body_ready: u64,
    /// The tick from which it may create a star again.
    pub star_ready: u64,
    /// The length of the planet body cooldown, ticks.
    pub body_cooldown: u64,
    /// The length of the star cooldown, ticks.
    pub star_cooldown: u64,
    /// The tick from which it may place a stellarator again (task 235).
    pub stellarator_ready: u64,
    /// The length of the stellarator cooldown, ticks.
    pub stellarator_cooldown: u64,
}

impl GoodProgress {
    /// Whether the power to create planet bodies is open.
    pub fn bodies_open(&self) -> bool {
        self.terraformed >= self.terraform_needed
    }

    /// Whether the power to create stars is open.
    pub fn stars_open(&self) -> bool {
        self.created_living >= self.create_needed
    }
}

/// The scale (system units a tile) and side (tiles) of a system's plane whose outermost orbit
/// is `outer` system units: at most [`PLANE_TILES`] tiles from the star to that orbit, and
/// [`PLANE_MARGIN`] more beyond it.
pub(crate) fn plane_of(outer: i64) -> (i64, u32) {
    let scale = ((outer + PLANE_TILES - 1) / PLANE_TILES).max(1);
    let radius = ((outer + scale - 1) / scale).max(1);
    (scale, (2 * (radius + PLANE_MARGIN)) as u32)
}

/// A small positive number in Roman numerals.
fn roman(mut n: u32) -> String {
    const DIGITS: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (value, text) in DIGITS {
        while n >= value {
            out.push_str(text);
            n -= value;
        }
    }
    out
}

/// Reads a star-map point written `x,y,z` (map units), as a `create_star` order carries it.
pub fn parse_map_point(text: &str) -> Option<MapPoint> {
    let mut parts = text.split(',').map(|p| p.trim().parse::<i64>().ok());
    let point = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(point)
}

/// Writes a star-map point as a `create_star` order carries it: `x,y,z`.
pub fn map_point_text(point: MapPoint) -> String {
    format!("{},{},{}", point[0], point[1], point[2])
}

impl World {
    fn good_constant(&self, key: &str, default: i64) -> i64 {
        self.rules.constant(key).unwrap_or(default).max(0)
    }

    /// The created planet bodies, in body order.
    pub fn created_bodies(&self) -> impl Iterator<Item = (BodyId, CreatedBody)> + '_ {
        self.creation.bodies.iter().map(|(b, c)| (*b, *c))
    }

    /// The created star systems, in system order.
    pub fn created_stars(&self) -> impl Iterator<Item = (u32, CreatedStar)> + '_ {
        self.creation.stars.iter().map(|(s, c)| (*s, *c))
    }

    /// The created star system `system`, if it is one.
    pub fn created_star(&self, system: u32) -> Option<CreatedStar> {
        self.creation.stars.get(&system).copied()
    }

    /// Resource bodies of the map, made before play, that were given a dormant surface: those
    /// still dormant and those brought to life, created bodies left out.
    fn map_bodies(&self) -> u32 {
        self.life
            .dormant
            .keys()
            .chain(self.life.living.keys())
            .filter(|b| !self.creation.bodies.contains_key(b))
            .count() as u32
    }

    /// Where an ascended player of the good stands on its path; `None` for anyone else.
    pub fn good_progress(&self, player: PlayerId) -> Option<GoodProgress> {
        let path = self.ascended_path(player)?;
        if path.side != crate::Side::Good || !self.is_ascended(player) {
            return None;
        }
        let count = |key: &str, default: i64| self.good_constant(key, default).min(1 << 20) as u32;
        Some(GoodProgress {
            terraformed: path.terraformed,
            // On a map with fewer bodies, terraforming every one of them opens the power.
            terraform_needed: count("ascended.good_terraform_n", TERRAFORM_N)
                .min(self.map_bodies()),
            created_living: path.created_living,
            create_needed: count("ascended.good_create_n", CREATE_N),
            stars: path.stars,
            stars_needed: count("ascended.good_star_n", STAR_N).max(1),
            body_ready: path.body_ready,
            star_ready: path.star_ready,
            body_cooldown: self.good_constant("ascended.create_body_cooldown", BODY_COOLDOWN)
                as u64,
            star_cooldown: self.good_constant("ascended.create_star_cooldown", STAR_COOLDOWN)
                as u64,
            stellarator_ready: path.stellarator_ready,
            stellarator_cooldown: self.stellarator_cooldown(),
        })
    }

    /// Whether `player` may terraform (bring to life and paint, task 77): an ascended player of
    /// the good.
    pub(crate) fn good_check(&self, player: PlayerId) -> Result<GoodProgress, SimError> {
        if !self.is_ascended(player) {
            return Err(SimError::OrdersClosed);
        }
        self.good_progress(player).ok_or(SimError::NotGood)
    }

    /// Counts a body `player` brought to life on its path: every one as terraformed, and one it
    /// created also toward the stars.
    pub(crate) fn count_terraformed(&mut self, player: PlayerId, body: BodyId) {
        let created = self
            .creation
            .bodies
            .get(&body)
            .is_some_and(|c| c.by == player);
        if let Some(path) = self.ascension.paths.get_mut(&player) {
            path.terraformed += 1;
            if created {
                path.created_living += 1;
            }
        }
    }

    /// The outermost orbit a system's plane is laid out for, system units: its bodies' farthest
    /// orbit, or a created system's reach when that is farther.
    pub fn system_reach(&self, system: u32) -> i64 {
        let bodies = self
            .bodies()
            .iter()
            .filter(|b| b.system == system)
            .map(|b| i64::from(b.orbit_radius))
            .max()
            .unwrap_or(0);
        let created = self
            .creation
            .stars
            .get(&system)
            .map_or(0, |s| i64::from(s.reach));
        bodies.max(created)
    }

    /// System units per tile of a system's plane.
    pub fn system_scale(&self, system: u32) -> i64 {
        plane_of(self.system_reach(system)).0
    }

    /// The type of the neutral marker that stands for a planet in its system's plane.
    pub(crate) fn planet_marker_type(&self) -> Option<rom_rules::DefId> {
        self.rules
            .entity_types
            .values()
            .find(|e| e.class == EntityClass::Node && e.node.is_none() && e.movement.is_none())
            .map(|e| e.id)
    }

    /// Checks that `player` may create a planet body at `at` now and returns its system, orbit
    /// radius (system units) and angle (millidegrees): an ascended player of the good whose
    /// power is open and ready, a point of a system's plane (any system but the galactic
    /// centre, which has none), on an orbit within the system's reach at least
    /// `ascended.orbit_clearance` (in tiles of the plane) from the star and from every other
    /// body's orbit.
    pub fn create_body_check(
        &self,
        player: PlayerId,
        at: Pos,
    ) -> Result<(u32, i32, i32), SimError> {
        let progress = self.good_check(player)?;
        if !progress.bodies_open() {
            return Err(SimError::PowerLocked);
        }
        if self.tick < progress.body_ready {
            return Err(SimError::PowerCooling);
        }
        if self.creation.template.is_none() || self.planet_marker_type().is_none() {
            return Err(SimError::NoFreeOrbit);
        }
        let system = self.system_space(at.body).ok_or(SimError::NoFreeOrbit)?;
        if self
            .bodies()
            .iter()
            .any(|b| b.system == system && b.kind == BodyKind::BlackHole)
            || !self.geo(at.body).contains(at)
        {
            return Err(SimError::NoFreeOrbit);
        }
        let centre = self.body_position(at.body).ok_or(SimError::NoFreeOrbit)?;
        let (dx, dy) = (
            i64::from(at.x) - i64::from(centre.x),
            i64::from(at.y) - i64::from(centre.y),
        );
        let scale = self.system_scale(system);
        let milli = crate::integer_sqrt((dx * dx + dy * dy) as u128) as i64;
        let radius = milli * scale / 1000;
        let clearance =
            (self.good_constant("ascended.orbit_clearance", ORBIT_CLEARANCE) * scale / 1000).max(1);
        let free = radius >= clearance
            && radius <= self.system_reach(system)
            && self
                .bodies()
                .iter()
                .filter(|b| b.system == system && b.kind != BodyKind::Star)
                .all(|b| (radius - i64::from(b.orbit_radius)).abs() >= clearance);
        if !free {
            return Err(SimError::NoFreeOrbit);
        }
        let angle = rom_geo::longitude_mdeg([dy as i32, 0, dx as i32]).rem_euclid(360_000);
        Ok((system, radius as i32, angle))
    }

    /// Checks that `player` may create a star at `point` now: an ascended player of the good
    /// whose power is open and ready, a point within the star map's bounds at least
    /// `ascended.star_spacing` map units from every system.
    pub fn create_star_check(&self, player: PlayerId, point: MapPoint) -> Result<(), SimError> {
        let progress = self.good_check(player)?;
        if !progress.stars_open() {
            return Err(SimError::PowerLocked);
        }
        if self.tick < progress.star_ready {
            return Err(SimError::PowerCooling);
        }
        let spacing = self.good_constant("ascended.star_spacing", STAR_SPACING);
        let bound = rom_rules::MAX_STAR_MAP_RADIUS;
        if point.iter().any(|c| c.abs() > bound)
            || self
                .systems()
                .iter()
                .any(|s| starmap::dist2(point, system_point(s)) < spacing * spacing)
            || !self.systems().iter().any(|s| self.joinable(s.id))
        {
            return Err(SimError::NoRoomForStar);
        }
        Ok(())
    }

    /// Whether a route may join system `id`: any system but the celestial home.
    fn joinable(&self, id: u32) -> bool {
        !self
            .bodies()
            .iter()
            .any(|b| b.system == id && b.kind == BodyKind::BlackHole)
    }

    /// A `create_body` or `create_star` command (no executor; a point of a system's plane, or a
    /// star-map point in the text, `x,y,z`), checked and applied at once.
    pub(crate) fn submit_creation(&mut self, command: Command) -> Result<OrderId, SimError> {
        if !self.rules.order_kinds.contains_key(&command.kind) {
            return Err(SimError::UnknownKind(command.kind));
        }
        if command.target_entity.is_some() || command.subject.is_some() {
            return Err(SimError::WrongTargetShape);
        }
        let next = self
            .next_order_id
            .checked_add(1)
            .ok_or(SimError::IdExhausted)?;
        if command.kind == CREATE_BODY {
            let (Some(at), None) = (command.target_pos, command.text.as_ref()) else {
                return Err(SimError::WrongTargetShape);
            };
            let (system, radius, angle) = self.create_body_check(command.player, at)?;
            self.create_body(command.player, system, radius, angle);
        } else {
            let (None, Some(point)) = (
                command.target_pos,
                command.text.as_deref().and_then(parse_map_point),
            ) else {
                return Err(SimError::WrongTargetShape);
            };
            self.create_star_check(command.player, point)?;
            self.create_star(command.player, point)?;
        }
        let id = OrderId(self.next_order_id);
        self.next_order_id = next;
        self.stats.orders_done += 1;
        Ok(id)
    }

    /// The next free body id.
    fn next_body_id(&self) -> BodyId {
        // A destroyed body's id is not given again (task 234).
        BodyId(self.last_body_id().map_or(1, |id| id + 1))
    }

    /// Makes a planet body: a resource body yielding nothing on the orbit given, with a dormant
    /// surface (the match's barren template) that may be brought to life, and a planet marker in
    /// its system's plane. Its creator's cooldown starts.
    fn create_body(&mut self, player: PlayerId, system: u32, radius: i32, angle: i32) {
        let template = self.creation.template.expect("checked template");
        let marker = self.planet_marker_type().expect("checked marker");
        let id = self.next_body_id();
        let star = self
            .systems()
            .iter()
            .find(|s| s.id == system)
            .map_or_else(String::new, |s| s.name.clone());
        let taken: Vec<&str> = self
            .bodies()
            .iter()
            .filter(|b| b.system == system)
            .map(|b| b.name.as_str())
            .collect();
        let name = (1..)
            .map(|n| format!("{star} {}", roman(n)))
            .find(|name| !taken.contains(&name.as_str()))
            .expect("a free numeral");
        self.universe.bodies.push(BodyInfo {
            id,
            system,
            kind: BodyKind::Resource,
            name,
            orbit_radius: radius,
            orbit_angle_mdeg: angle,
            n: None,
            home_race: None,
            node_type: None,
        });
        let space = self.space_of(system).expect("checked plane");
        let centre = self.body_position(space).expect("star position");
        let r = i64::from(radius) * 1000 / self.system_scale(system);
        let a = i64::from(angle);
        let pos = Pos::on(
            space,
            0,
            (i64::from(centre.x) + r * sine(a + 90_000) / 1_000_000) as i32,
            (i64::from(centre.y) + r * sine(a) / 1_000_000) as i32,
        );
        self.space.positions.insert(id, pos);
        if let Ok(entity) = self.spawn(marker, PlayerId(0), pos) {
            self.space.markers.insert(id, entity);
        }
        self.life.dormant.insert(id, template);
        let tick = self.tick;
        self.creation
            .bodies
            .insert(id, CreatedBody { by: player, tick });
        let cooldown = self.good_constant("ascended.create_body_cooldown", BODY_COOLDOWN) as u64;
        if let Some(path) = self.ascension.paths.get_mut(&player) {
            path.body_ready = tick + cooldown;
        }
    }

    /// Makes a star system at `point`: a star of a kind drawn from the match's generator, no
    /// planets, a plane laid out for `ascended.star_reach`, in the star cluster of its nearest
    /// system, joined by the map's route rule to its nearest system and to every real neighbour
    /// a route reaches clear of the others. Its creator's cooldown starts.
    fn create_star(&mut self, player: PlayerId, point: MapPoint) -> Result<(), SimError> {
        let open_space = self
            .rules
            .terrains
            .values()
            .find(|t| t.layer == Layer::Space && !t.blocks_los)
            .ok_or(SimError::InvalidRules("open space terrain"))?
            .id;
        let reach = self
            .good_constant("ascended.star_reach", STAR_REACH)
            .clamp(1, i64::from(i32::MAX)) as i32;
        let (_, side) = plane_of(i64::from(reach));
        let system = self.last_system_id().unwrap_or(0) + 1;
        let body = self.next_body_id();
        let mut near: Vec<(i64, u32, MapPoint, Option<u32>)> = self
            .systems()
            .iter()
            .filter(|s| self.joinable(s.id))
            .map(|s| {
                let p = system_point(s);
                (starmap::dist2(point, p), s.id, p, s.cluster)
            })
            .collect();
        near.sort_unstable();
        // The lowest numeral no system holds, destroyed ones included (task 234).
        let name = (1..)
            .map(|n| format!("Nova {}", roman(n)))
            .find(|name| {
                !self.systems().iter().any(|s| &s.name == name)
                    && !self.destroyed_systems().any(|(_, s)| &s.name == name)
            })
            .expect("a free numeral");
        self.universe.systems.push(SystemInfo {
            id: system,
            name: name.clone(),
            x: point[0] as i32,
            y: point[1] as i32,
            z: point[2] as i32,
            constellation: String::new(),
            cluster: near.first().and_then(|n| n.3),
        });
        self.universe.bodies.push(BodyInfo {
            id: body,
            system,
            kind: BodyKind::Star,
            name,
            orbit_radius: 0,
            orbit_angle_mdeg: 0,
            n: None,
            home_race: None,
            node_type: None,
        });
        // The route rule of the map (task 59): the nearest system always, then every real
        // neighbour a route reaches clear of the other systems, nearest first.
        let mut routes = Vec::new();
        for (k, &(d2, id, p, _)) in near.iter().enumerate() {
            let others = near.iter().filter(|n| n.1 != id).map(|n| n.2);
            if k == 0 || starmap::route_clear(point, p, others, starmap::ROUTE_CLEARANCE, true) {
                routes.push(RouteInfo {
                    system_a: id.min(system),
                    system_b: id.max(system),
                    length: (crate::integer_sqrt(d2 as u128) as i64).clamp(1, i64::from(i32::MAX))
                        as i32,
                });
            }
        }
        self.universe.routes.extend(routes);
        self.universe.routes.sort();
        self.insert_map(
            body,
            MapGrid::new(side, side, vec![open_space; (side * side) as usize])?,
            Topology::Flat {
                width: side,
                height: side,
            },
        )?;
        let centre = i64::from(side) * 500;
        self.space
            .positions
            .insert(body, Pos::on(body, 0, centre as i32, centre as i32));
        let tick = self.tick;
        let kind = self.rng.next_u32();
        self.creation.stars.insert(
            system,
            CreatedStar {
                by: player,
                tick,
                kind,
                reach,
            },
        );
        let cooldown = self.good_constant("ascended.create_star_cooldown", STAR_COOLDOWN) as u64;
        if let Some(path) = self.ascension.paths.get_mut(&player) {
            path.stars += 1;
            path.star_ready = tick + cooldown;
        }
        Ok(())
    }

    /// The ascended player, lowest id first, that has created the stars that win the match
    /// (`ascended.good_star_n`) or destroyed the star systems that do (`ascended.evil_star_n`,
    /// task 234).
    pub(crate) fn ascended_victor(&self) -> Option<PlayerId> {
        self.ascended_victors().into_iter().next()
    }

    /// Every ascended player that has won, in player order (task 260: an open world records
    /// each).
    pub(crate) fn ascended_victors(&self) -> Vec<PlayerId> {
        if self.ascension.paths.is_empty() {
            return Vec::new();
        }
        let needed = self.good_constant("ascended.good_star_n", STAR_N).max(1) as u32;
        self.ascension
            .paths
            .iter()
            .filter(|(player, path)| match path.side {
                crate::Side::Good => path.stars >= needed && self.is_ascended(**player),
                crate::Side::Evil => self.evil_won(**player),
            })
            .map(|(player, _)| *player)
            .collect()
    }

    /// The good path's state for a snapshot.
    pub(crate) fn creation_snapshot(&self) -> CreationSnapshot {
        CreationSnapshot {
            template: self.creation.template,
            bodies: self.created_bodies().collect(),
            stars: self.created_stars().collect(),
        }
    }

    /// Takes back the good path's state from a snapshot: every created body and system is one
    /// of the universe.
    pub(crate) fn restore_creation(&mut self, snapshot: CreationSnapshot) -> Result<(), SimError> {
        let bad = SimError::InvalidSnapshot;
        if snapshot.bodies.iter().any(|(b, _)| self.body(*b).is_none())
            || snapshot
                .stars
                .iter()
                .any(|(s, _)| !self.systems().iter().any(|i| i.id == *s))
        {
            return Err(bad("a created body or star the universe does not hold"));
        }
        self.creation = CreationState {
            template: snapshot.template,
            bodies: snapshot.bodies.into_iter().collect(),
            stars: snapshot.stars.into_iter().collect(),
        };
        Ok(())
    }
}

/// A system's place on the star map.
fn system_point(s: &SystemInfo) -> MapPoint {
    [i64::from(s.x), i64::from(s.y), i64::from(s.z)]
}
