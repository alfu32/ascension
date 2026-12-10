// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The stellarator (task 235, `docs/ascended-play.md` section 4): a large neutral building, a
//! knotted conduit on a ring-shaped base, that an ascended player of the good places on open land
//! of any planet with a surface. It belongs to no one and nothing harms it; every player may use
//! every stellarator.
//!
//! Dialing opens a link from an idle stellarator to another idle one: the link belongs to the
//! player that dialed, opens `stellarator.dial_ticks` later, and closes by itself
//! `stellarator.link_days` revolutions (`world.day_ticks`) after it opened; only that player
//! closes it sooner. The receiving stellarator is active while the link stands and cannot dial
//! out. While the link is open, units ordered through the dialing stellarator (`go_through`) come
//! out beside the receiving one, in front of it, on the first free tiles, with no travel time.
//! Travel is one way; spacecraft cannot pass.
//!
//! Placing, dialing and closing are orders without an executor queue, applied when given (as a
//! creation); travel is a unit's order. Placements and links are state, saved and hashed.

use crate::construction::footprint;
use crate::{Command, EntityId, Order, OrderId, OrderStatus, PlayerId, Pos, SimError, World};
use rom_rules::{BodyKind, DefId, EntityClass};
use std::collections::{BTreeMap, BTreeSet};

/// The order kind that places a stellarator (task 235): the target is a point of a planet.
pub const PLACE_STELLARATOR: &str = "place_stellarator";
/// The order kind that dials from a stellarator (the executor) to another (the target).
pub const DIAL_STELLARATOR: &str = "dial_stellarator";
/// The order kind that closes the link of a dialing stellarator (the executor).
pub const CLOSE_STELLARATOR: &str = "close_stellarator";
/// The order kind that sends a unit through a dialing stellarator (the target).
pub const GO_THROUGH: &str = "go_through";

/// Defaults of the constants, used when the rules give none.
const COOLDOWN: i64 = 6_000;
const LINK_DAYS: i64 = 2;
const DIAL_TICKS: i64 = 100;
const DAY_TICKS: i64 = 6_000;
/// How far around the receiving stellarator's footprint its travellers come out, milli-tiles;
/// beyond it the nearest free tile further out.
const EXIT_REACH: i64 = 3_000;
const EXIT_FAR: i64 = 12_000;

/// Whether `kind` is placed, dialed or closed at once, without an executor queue.
pub fn is_stellarator_order(kind: &str) -> bool {
    matches!(
        kind,
        PLACE_STELLARATOR | DIAL_STELLARATOR | CLOSE_STELLARATOR
    )
}

/// A stellarator an ascended player of the good placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacedStellarator {
    /// Who placed it; it belongs to no one.
    pub by: PlayerId,
    /// The tick it was placed.
    pub tick: u64,
}

/// A link from a dialing stellarator to a receiving one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StellaratorLink {
    /// The receiving stellarator.
    pub to: EntityId,
    /// The player that dialed: the link is its own.
    pub player: PlayerId,
    /// The tick dialing began.
    pub dialed: u64,
    /// The tick the link opens.
    pub opens: u64,
    /// The tick it closes by itself.
    pub closes: u64,
}

impl StellaratorLink {
    /// Whether the link is open at `tick` (dialing is over).
    pub fn is_open(&self, tick: u64) -> bool {
        tick >= self.opens
    }
}

/// A stellarator's part in a link, for views.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RingLink {
    /// The stellarator at the other end.
    pub peer: EntityId,
    /// Whether this one dials (travellers leave from it); false when it receives.
    pub dialing: bool,
    /// The link itself.
    pub link: StellaratorLink,
}

/// The stellarators and their links (hashed while not empty, saved).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct StellaratorState {
    /// Every stellarator, by its building.
    pub rings: BTreeMap<EntityId, PlacedStellarator>,
    /// The links, by the dialing stellarator.
    pub links: BTreeMap<EntityId, StellaratorLink>,
}

/// The stellarators in a [`crate::Snapshot`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StellaratorSnapshot {
    /// Every stellarator, in id order.
    pub rings: Vec<(EntityId, PlacedStellarator)>,
    /// The links, by the dialing stellarator in id order.
    pub links: Vec<(EntityId, StellaratorLink)>,
}

/// `(cos, sin)` × 1000 of the multiples of 45 degrees.
const OCTANTS: [(i64, i64); 8] = [
    (1000, 0),
    (707, 707),
    (0, 1000),
    (-707, 707),
    (-1000, 0),
    (-707, -707),
    (0, -1000),
    (707, -707),
];

impl World {
    fn stellarator_constant(&self, key: &str, default: i64) -> i64 {
        self.rules.constant(key).unwrap_or(default).max(0)
    }

    /// Whether `type_id` is a stellarator's type (an `et_stellarator` row).
    pub fn is_stellarator_type(&self, type_id: DefId) -> bool {
        self.rules
            .entity_types
            .get(&type_id)
            .is_some_and(|et| et.stellarator.is_some())
    }

    /// Whether `id` is a stellarator.
    pub fn is_stellarator(&self, id: EntityId) -> bool {
        self.stellarators.rings.contains_key(&id)
    }

    /// The type the good places as a stellarator: the first with an `et_stellarator` row.
    pub fn stellarator_type(&self) -> Option<DefId> {
        self.rules
            .entity_types
            .values()
            .find(|et| et.stellarator.is_some() && et.class == EntityClass::Building)
            .map(|et| et.id)
    }

    /// Every stellarator, in id order.
    pub fn stellarators(&self) -> impl Iterator<Item = (EntityId, PlacedStellarator)> + '_ {
        self.stellarators.rings.iter().map(|(id, s)| (*id, *s))
    }

    /// Every link, by the dialing stellarator in id order.
    pub fn stellarator_links(&self) -> impl Iterator<Item = (EntityId, StellaratorLink)> + '_ {
        self.stellarators.links.iter().map(|(id, l)| (*id, *l))
    }

    /// The link stellarator `ring` dials or receives, if any.
    pub fn stellarator_link(&self, ring: EntityId) -> Option<RingLink> {
        if let Some(link) = self.stellarators.links.get(&ring) {
            return Some(RingLink {
                peer: link.to,
                dialing: true,
                link: *link,
            });
        }
        self.stellarators
            .links
            .iter()
            .find(|(_, l)| l.to == ring)
            .map(|(from, link)| RingLink {
                peer: *from,
                dialing: false,
                link: *link,
            })
    }

    /// The length of a link, ticks: `stellarator.link_days` revolutions.
    pub fn stellarator_link_ticks(&self) -> u64 {
        let days = self.stellarator_constant("stellarator.link_days", LINK_DAYS);
        let day = self
            .stellarator_constant("world.day_ticks", DAY_TICKS)
            .max(1);
        days.saturating_mul(day) as u64
    }

    /// How long dialing takes before a link opens, ticks.
    pub fn stellarator_dial_ticks(&self) -> u64 {
        self.stellarator_constant("stellarator.dial_ticks", DIAL_TICKS) as u64
    }

    /// The wait after placing a stellarator before the next, ticks.
    pub(crate) fn stellarator_cooldown(&self) -> u64 {
        self.stellarator_constant("ascended.stellarator_cooldown", COOLDOWN) as u64
    }

    /// Checks that `player` may place a stellarator centred near `at`, facing `facing`, now and
    /// returns its snapped centre: an ascended player of the good whose wait is over, open land
    /// clear of buildings on a planet with a surface (habitable, or brought to life; never
    /// Empyrean).
    pub fn stellarator_site(
        &self,
        player: PlayerId,
        at: Pos,
        facing: u16,
    ) -> Result<Pos, SimError> {
        let progress = self.good_check(player)?;
        if self.tick < progress.stellarator_ready {
            return Err(SimError::PowerCooling);
        }
        let type_id = self.stellarator_type().ok_or(SimError::NoStellaratorSite)?;
        let land = match self.body(at.body).map(|b| b.kind) {
            Some(BodyKind::Habitable) => true,
            Some(BodyKind::Resource) => self.life.living.contains_key(&at.body),
            // A world of one surface has no universe: its planet is the match's.
            None => self.universe.bodies.is_empty(),
            _ => false,
        };
        if !land || self.surface(at.body).is_none() || !self.geo(at.body).contains(at) {
            return Err(SimError::NoStellaratorSite);
        }
        self.placement_turned(
            player,
            type_id,
            at,
            crate::construction::snap_facing(facing),
            true,
        )
    }

    /// Checks that `player` may dial from stellarator `from` to stellarator `to` now: a player
    /// still in the match, two different stellarators, both idle (neither dialing nor
    /// receiving).
    pub fn dial_check(
        &self,
        player: PlayerId,
        from: EntityId,
        to: EntityId,
    ) -> Result<(), SimError> {
        self.stellarator_user(player)?;
        if !self.is_stellarator(from) || !self.is_stellarator(to) || from == to {
            return Err(SimError::NotAStellarator);
        }
        if self.stellarator_link(from).is_some() || self.stellarator_link(to).is_some() {
            return Err(SimError::StellaratorBusy);
        }
        Ok(())
    }

    /// Checks that `player` may close the link stellarator `from` dials now: its own.
    pub fn close_check(&self, player: PlayerId, from: EntityId) -> Result<(), SimError> {
        self.stellarator_user(player)?;
        match self.stellarators.links.get(&from) {
            Some(link) if link.player == player => Ok(()),
            Some(_) => Err(SimError::NotYourLink),
            None if self.stellarator_link(from).is_some() => Err(SimError::NotYourLink),
            None if self.is_stellarator(from) => Err(SimError::NoLink),
            None => Err(SimError::NotAStellarator),
        }
    }

    /// Whether `player` may use a stellarator: any player still in the match, ascended
    /// included; not the neutral player.
    fn stellarator_user(&self, player: PlayerId) -> Result<(), SimError> {
        if player == PlayerId(0) || !self.players.contains_key(&player) {
            return Err(SimError::InvalidPlayer);
        }
        match self.player_status(player) {
            Some(crate::PlayerStatus::Defeated) => Err(SimError::OrdersClosed),
            _ => Ok(()),
        }
    }

    /// A `place_stellarator`, `dial_stellarator` or `close_stellarator` command, checked and
    /// applied at once.
    pub(crate) fn submit_stellarator(&mut self, command: Command) -> Result<OrderId, SimError> {
        if !self.rules.order_kinds.contains_key(&command.kind) {
            return Err(SimError::UnknownKind(command.kind));
        }
        if command.subject.is_some() || command.text.is_some() {
            return Err(SimError::WrongTargetShape);
        }
        let next = self
            .next_order_id
            .checked_add(1)
            .ok_or(SimError::IdExhausted)?;
        match (
            command.kind.as_str(),
            command.executor,
            command.target_entity,
            command.target_pos,
        ) {
            (PLACE_STELLARATOR, EntityId(0), None, Some(at)) => {
                let facing = crate::construction::snap_facing(command.facing.unwrap_or(0));
                let pos = self.stellarator_site(command.player, at, facing)?;
                self.place_stellarator(command.player, pos, facing)?;
            }
            (DIAL_STELLARATOR, from, Some(to), None) => {
                self.dial_check(command.player, from, to)?;
                let dialed = self.tick;
                let opens = dialed.saturating_add(self.stellarator_dial_ticks());
                self.stellarators.links.insert(
                    from,
                    StellaratorLink {
                        to,
                        player: command.player,
                        dialed,
                        opens,
                        closes: opens.saturating_add(self.stellarator_link_ticks()),
                    },
                );
            }
            (CLOSE_STELLARATOR, from, None, None) => {
                self.close_check(command.player, from)?;
                self.stellarators.links.remove(&from);
            }
            _ => return Err(SimError::WrongTargetShape),
        }
        let id = OrderId(self.next_order_id);
        self.next_order_id = next;
        self.stats.orders_done += 1;
        Ok(id)
    }

    /// Raises a complete stellarator of the neutral player at `pos`; units standing there step
    /// aside. Its placer's wait starts.
    fn place_stellarator(
        &mut self,
        player: PlayerId,
        pos: Pos,
        facing: u16,
    ) -> Result<(), SimError> {
        let type_id = self.stellarator_type().ok_or(SimError::NoStellaratorSite)?;
        let id = self.spawn_turned(type_id, PlayerId(0), pos, false, facing)?;
        self.clear_footprint(id);
        let tick = self.tick;
        self.stellarators
            .rings
            .insert(id, PlacedStellarator { by: player, tick });
        let cooldown = self.stellarator_cooldown();
        if let Some(path) = self.ascension.paths.get_mut(&player) {
            path.stellarator_ready = tick + cooldown;
        }
        Ok(())
    }

    /// At the start of a tick: forgets stellarators that are gone (with a destroyed planet) and
    /// their links, and closes the links whose time is up.
    pub(crate) fn advance_stellarators(&mut self) {
        let gone: Vec<EntityId> = self
            .stellarators
            .rings
            .keys()
            .copied()
            .filter(|id| self.entity(*id).is_none())
            .collect();
        for id in gone {
            self.stellarators.rings.remove(&id);
        }
        let tick = self.tick;
        let rings = &self.stellarators.rings;
        self.stellarators.links.retain(|from, l| {
            rings.contains_key(from) && rings.contains_key(&l.to) && tick < l.closes
        });
    }

    /// Checks a `go_through` order at submission: the target is a stellarator that does not
    /// receive, and the unit can pass (never a spacecraft, a ship in orbit or a passenger).
    pub(crate) fn validate_go_through(&self, command: &Command) -> Result<(), SimError> {
        if command.kind != GO_THROUGH {
            return Ok(());
        }
        let ring = command
            .target_entity
            .filter(|t| self.is_stellarator(*t))
            .ok_or(SimError::NotAStellarator)?;
        let e = self.entity(command.executor).expect("checked executor");
        if self.is_spacecraft_type(e.type_id)
            || self.is_craft_type(e.type_id)
            || self.orbit(e.id).is_some()
            || e.container_id.is_some()
            || self.rules.entity_types[&e.type_id].class != EntityClass::Unit
        {
            return Err(SimError::CannotGoThrough);
        }
        if self.stellarator_link(ring).is_some_and(|l| !l.dialing) {
            return Err(SimError::StellaratorReceiving);
        }
        Ok(())
    }

    /// One tick of a unit sent through a stellarator: it walks up to it; once there it passes
    /// if the stellarator's link is open, waits while it is still dialing, and gives up when it
    /// has no link (or only receives).
    pub(crate) fn advance_go_through(&mut self, id: EntityId, order: &mut Order) {
        order.progress_ticks = order.progress_ticks.saturating_add(1);
        let Some(ring) = order
            .target_entity
            .filter(|t| self.is_stellarator(*t))
            .and_then(|t| self.entity(t))
        else {
            order.status = OrderStatus::Failed("target_gone".into());
            return;
        };
        let (ring_id, at, bounds) = (
            ring.id,
            ring.pos,
            footprint(
                &self.rules.entity_types[&ring.type_id],
                ring.pos,
                ring.facing,
            ),
        );
        if self.entity(id).expect("traveller").pos.body != at.body {
            order.status = OrderStatus::Failed("other_body".into());
            return;
        }
        if !self.approach(id, order, at, bounds) {
            return;
        }
        let tick = self.tick;
        match self.stellarators.links.get(&ring_id).copied() {
            Some(link) if link.is_open(tick) => {
                if self.pass_through(id, link.to) {
                    order.movement = None;
                    order.status = OrderStatus::Done;
                } else {
                    order.status = OrderStatus::Failed("no_room".into());
                }
            }
            // Still dialing: the unit waits at the stellarator.
            Some(_) => {}
            None => order.status = OrderStatus::Failed("no_link".into()),
        }
    }

    /// Moves unit `id` out of the stellarator `to`: onto the free tile its movement class can
    /// stand on nearest the point in front of it, a tile no other unit stands on when there is
    /// one, facing out. False when there is no room.
    fn pass_through(&mut self, id: EntityId, to: EntityId) -> bool {
        let Some(ring) = self.entity(to) else {
            return false;
        };
        let (at, facing) = (ring.pos, ring.facing);
        let et = &self.rules.entity_types[&ring.type_id];
        let bounds = footprint(et, at, facing);
        let Some(class) = self
            .entity(id)
            .and_then(|e| self.rules.entity_types[&e.type_id].movement.as_ref())
            .map(|m| m.movement_class_id)
        else {
            return false;
        };
        // In front of the stellarator: along its model's front (facing + 90 degrees on the
        // face), a tile beyond its footprint.
        let (cos, sin) = OCTANTS[usize::from((facing / 45 + 2) % 8)];
        let ahead = (et.footprint_w.max(et.footprint_h) * 500 + 1_000).min(i64::from(i32::MAX));
        let anchor = Pos {
            x: (i64::from(at.x) + cos * ahead / 1000) as i32,
            y: (i64::from(at.y) + sin * ahead / 1000) as i32,
            ..at
        };
        let surface = self.surf(at.body);
        let geo = &surface.geo;
        let reach =
            (et.footprint_w.max(et.footprint_h) * 1000 + EXIT_REACH).min(i64::from(u32::MAX));
        let taken: BTreeSet<usize> = self
            .entities_in_radius(at, reach as u32)
            .into_iter()
            .filter_map(|other| self.entity(other))
            .filter(|e| {
                e.id != id
                    && e.container_id.is_none()
                    && self.rules.entity_types[&e.type_id].class == EntityClass::Unit
            })
            .filter_map(|e| geo.index_of(geo.tile_of(e.pos)))
            .collect();
        let free = geo
            .footprint_surroundings(at.face, bounds, EXIT_REACH)
            .filter(|index| !taken.contains(index))
            .filter(|&index| surface.pathing.passable(class, geo.tile_at(index), None))
            .map(|index| (geo.rank_distance(anchor, geo.index_centre(index)), index))
            .min()
            .map(|(_, index)| geo.index_centre(index))
            .or_else(|| self.free_tile_beside(class, at, bounds, anchor, EXIT_FAR));
        let Some(exit) = free else {
            return false;
        };
        self.step_to(id, exit);
        if let Some(unit) = self.entities[id.0 as usize].as_mut() {
            unit.facing = (facing + 90) % 360;
        }
        true
    }

    /// The stellarators' state for a snapshot.
    pub(crate) fn stellarator_snapshot(&self) -> StellaratorSnapshot {
        StellaratorSnapshot {
            rings: self.stellarators().collect(),
            links: self.stellarator_links().collect(),
        }
    }

    /// Takes back the stellarators from a snapshot: each one a building of a stellarator type,
    /// each link between two of them, a stellarator in one link at most.
    pub(crate) fn restore_stellarators(
        &mut self,
        snapshot: StellaratorSnapshot,
    ) -> Result<(), SimError> {
        let bad = SimError::InvalidSnapshot;
        if snapshot.rings.iter().any(|(id, _)| {
            self.entity(*id)
                .is_none_or(|e| !self.is_stellarator_type(e.type_id))
        }) {
            return Err(bad("a stellarator that is not one"));
        }
        let rings: BTreeMap<EntityId, PlacedStellarator> = snapshot.rings.into_iter().collect();
        let mut busy = BTreeSet::new();
        for (from, link) in &snapshot.links {
            if !rings.contains_key(from)
                || !rings.contains_key(&link.to)
                || !busy.insert(*from)
                || !busy.insert(link.to)
            {
                return Err(bad(
                    "a stellarator link between unknown or busy stellarators",
                ));
            }
        }
        self.stellarators = StellaratorState {
            rings,
            links: snapshot.links.into_iter().collect(),
        };
        Ok(())
    }
}
