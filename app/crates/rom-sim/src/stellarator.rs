// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The stellarator (task 235, `docs/ascended-play.md` section 4): a large neutral building, a
//! knotted conduit on a ring-shaped base, that an ascended player of the good places on open land
//! of any planet with a surface. It belongs to no one and nothing harms it; every player may use
//! every stellarator.
//!
//! Every star system has an address, three symbols 0-9A-Z: its star-map position quantised to 36
//! steps per axis over the extent of the match's own systems ([`World::stellarator_addresses`]).
//! A player dials an address from an idle stellarator; `stellarator.dial_ticks` later the link
//! opens to an idle stellarator of that system chosen by the simulation's random generator (its
//! own system's other stellarators included), or nothing answers and the dial fails. The link
//! belongs to the player that dialed and closes by itself `stellarator.link_days` revolutions
//! (`world.day_ticks`) after it opened; only that player closes it sooner. The receiving
//! stellarator is active while the link stands and cannot dial out. While the link is open, units
//! ordered through the dialing stellarator (`go_through`) come out beside the receiving one, in
//! front of it, on the first free tiles, with no travel time. Travel is one way; spacecraft cannot
//! pass.
//!
//! Placing a stellarator writes its address into the placer's book at once, and every
//! stellarator has a readable name ([`World::stellarator_name`], task 254): its planet's display
//! name, with " 2", " 3" and so on from the second one placed on that planet.
//!
//! A link that opens writes its address into the dialing player's address book; the Stellarator
//! Survey (rule `stellarator_survey`) and ascension show every address that has a stellarator.
//!
//! Placing, dialing and closing are orders without an executor queue, applied when given (as a
//! creation); travel is a unit's order. Placements, links and address books are state, saved and
//! hashed.

use crate::construction::footprint;
use crate::{
    BodyId, Command, EntityId, Order, OrderId, OrderStatus, PlayerId, Pos, SimError, World,
};
use rom_rules::{BodyKind, DefId, EntityClass};
use std::collections::{BTreeMap, BTreeSet};

/// The order kind that places a stellarator (task 235): the target is a point of a planet.
pub const PLACE_STELLARATOR: &str = "place_stellarator";
/// The order kind that dials an address (the text) from a stellarator (the executor).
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
/// The rule a technology enables to show every address that has a stellarator.
pub const RULE_STELLARATOR_SURVEY: &str = "stellarator_survey";
/// The address symbols, in order.
const SYMBOLS: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// Steps per axis of an address.
const STEPS: i64 = 36;
/// How many addresses there are: 36^3.
pub const ADDRESS_COUNT: u16 = 46_656;

/// A star system's stellarator address: three symbols 0-9A-Z (x, y, z), held as
/// `x * 1296 + y * 36 + z`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StellaratorAddress(pub u16);

impl StellaratorAddress {
    /// Reads three symbols 0-9A-Z (lower case taken as upper); `None` for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if bytes.len() != 3 {
            return None;
        }
        let mut code = 0u16;
        for b in bytes {
            let digit = SYMBOLS.iter().position(|s| *s == b.to_ascii_uppercase())?;
            code = code * 36 + digit as u16;
        }
        Some(Self(code))
    }

    /// Its three symbols.
    pub fn symbols(self) -> [char; 3] {
        let code = usize::from(self.0 % ADDRESS_COUNT);
        [code / 1296, code / 36 % 36, code % 36].map(|d| char::from(SYMBOLS[d]))
    }
}

impl std::fmt::Display for StellaratorAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [x, y, z] = self.symbols();
        write!(f, "{x}{y}{z}")
    }
}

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
    /// Which one on its planet it was, from 1 in the order placed (task 254); fixed at
    /// placement. It numbers the name from the second on.
    pub ordinal: u32,
}

/// A link from a dialing stellarator to a receiving one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StellaratorLink {
    /// The receiving stellarator, chosen when the link opens; `None` while it dials.
    pub to: Option<EntityId>,
    /// The address dialed.
    pub address: StellaratorAddress,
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
    /// Whether the link is open at `tick`: dialing is over and a stellarator answered.
    pub fn is_open(&self, tick: u64) -> bool {
        tick >= self.opens && self.to.is_some()
    }
}

/// A stellarator's part in a link, for views.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RingLink {
    /// The stellarator at the other end; `None` while dialing.
    pub peer: Option<EntityId>,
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
    /// The addresses each player found by a link that opened.
    pub book: BTreeMap<PlayerId, BTreeSet<StellaratorAddress>>,
}

/// The stellarators in a [`crate::Snapshot`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StellaratorSnapshot {
    /// Every stellarator, in id order.
    pub rings: Vec<(EntityId, PlacedStellarator)>,
    /// The links, by the dialing stellarator in id order.
    pub links: Vec<(EntityId, StellaratorLink)>,
    /// The addresses players found, by player then address.
    pub book: Vec<(PlayerId, StellaratorAddress)>,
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
            .find(|(_, l)| l.to == Some(ring))
            .map(|(from, link)| RingLink {
                peer: Some(*from),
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

    /// The wait after placing a stellarator before the next, ticks (0: none, task 254).
    pub(crate) fn stellarator_cooldown(&self) -> u64 {
        self.stellarator_constant("ascended.stellarator_cooldown", COOLDOWN) as u64
    }

    /// Checks that `player` may place a stellarator centred near `at`, facing `facing`, now and
    /// returns its snapped centre: an ascended player of the good whose wait is over, open land
    /// clear of buildings on a planet with a surface (habitable, or brought to life; never
    /// Empyrean). Any planet counts, of any player, explored or not, terraformed or not.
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

    /// Checks that `player` may dial from stellarator `from` now: a player still in the match
    /// and an idle stellarator (neither dialing nor receiving). Any address may be dialed; one
    /// with no idle stellarator gives no answer.
    pub fn dial_check(&self, player: PlayerId, from: EntityId) -> Result<(), SimError> {
        self.stellarator_user(player)?;
        if !self.is_stellarator(from) {
            return Err(SimError::NotAStellarator);
        }
        if self.stellarator_link(from).is_some() {
            return Err(SimError::StellaratorBusy);
        }
        Ok(())
    }

    /// Every star system's address, by system id: the match's systems, created and destroyed
    /// ones included (a destroyed system keeps its address, so no other changes). A system's
    /// star-map position is quantised to 36 steps per axis over the extent of the systems the
    /// match began with (created stars clamped into it); when two systems fall on one code, the
    /// one of the lower id keeps it and the other takes the next free code above it (wrapping
    /// after ZZZ). A world of one surface and no universe has one system, 0, at `000`.
    pub fn stellarator_addresses(&self) -> BTreeMap<u32, StellaratorAddress> {
        let mut systems: Vec<(u32, [i64; 3], bool)> = self
            .systems()
            .iter()
            .map(|s| {
                (
                    s.id,
                    [s.x, s.y, s.z].map(i64::from),
                    self.created_star(s.id).is_some(),
                )
            })
            .chain(self.destroyed_systems().map(|(id, s)| {
                (
                    id,
                    [s.x, s.y, s.z].map(i64::from),
                    self.created_star(id).is_some(),
                )
            }))
            .collect();
        systems.sort_unstable_by_key(|s| s.0);
        if systems.is_empty() {
            return BTreeMap::from([(0, StellaratorAddress(0))]);
        }
        // Only the systems the match began with set the extent, when there are any.
        let any_original = systems.iter().any(|s| !s.2);
        let mut low = [i64::MAX; 3];
        let mut high = [i64::MIN; 3];
        for (_, p, created) in &systems {
            if *created && any_original {
                continue;
            }
            for axis in 0..3 {
                low[axis] = low[axis].min(p[axis]);
                high[axis] = high[axis].max(p[axis]);
            }
        }
        let mut taken = BTreeSet::new();
        let mut out = BTreeMap::new();
        for (id, p, _) in systems {
            let step = |axis: usize| {
                let span = (high[axis] - low[axis] + 1).max(1);
                ((p[axis] - low[axis]).saturating_mul(STEPS) / span).clamp(0, STEPS - 1) as u16
            };
            let mut code = (step(0) * 36 + step(1)) * 36 + step(2);
            while !taken.insert(code) {
                code = (code + 1) % ADDRESS_COUNT;
            }
            out.insert(id, StellaratorAddress(code));
        }
        out
    }

    /// The star system stellarator (or any entity on a body) `ring` stands in: 0 in a world of
    /// one surface.
    fn system_of_entity(&self, ring: EntityId) -> Option<u32> {
        let body = self.entity(ring)?.pos.body;
        if self.universe.bodies.is_empty() {
            return Some(0);
        }
        self.body(body).map(|b| b.system)
    }

    /// The readable name of stellarator `ring` (task 254): its planet's display name, the
    /// system's name and the planet's numeral ("Asellus Australis I"), with " 2", " 3" and so on
    /// from the second one placed on that planet. `None` when `ring` is not a stellarator.
    pub fn stellarator_name(&self, ring: EntityId) -> Option<String> {
        let placed = self.stellarators.rings.get(&ring)?;
        let body = self.entity(ring)?.pos.body;
        let base = self
            .body(body)
            .map_or_else(|| "Planet".to_owned(), |b| b.name.clone());
        Some(if placed.ordinal > 1 {
            format!("{base} {}", placed.ordinal)
        } else {
            base
        })
    }

    /// The stellarators at `address`, in id order, with their readable names (the address book's
    /// names, task 254); empty when none stands at it.
    pub fn stellarator_names_at(&self, address: StellaratorAddress) -> Vec<(EntityId, String)> {
        let addresses = self.stellarator_addresses();
        self.stellarators
            .rings
            .keys()
            .filter(|ring| {
                self.system_of_entity(**ring)
                    .and_then(|s| addresses.get(&s))
                    .is_some_and(|a| *a == address)
            })
            .filter_map(|ring| Some((*ring, self.stellarator_name(*ring)?)))
            .collect()
    }

    /// The address of the star system stellarator `ring` stands in.
    pub fn stellarator_address(&self, ring: EntityId) -> Option<StellaratorAddress> {
        let system = self.system_of_entity(ring)?;
        self.stellarator_addresses().get(&system).copied()
    }

    /// Whether `player` sees every address that has a stellarator: by the Stellarator Survey,
    /// or as an ascended player (who has every technology).
    pub fn stellarator_surveyed(&self, player: PlayerId) -> bool {
        self.is_ascended(player) || self.rule_enabled(player, RULE_STELLARATOR_SURVEY)
    }

    /// `player`'s address book: the addresses it found by a link that opened, and with the
    /// survey every address with a stellarator, each with its star system (still standing), by
    /// address.
    pub fn stellarator_book(&self, player: PlayerId) -> Vec<(StellaratorAddress, u32)> {
        let addresses = self.stellarator_addresses();
        let live: BTreeSet<u32> = if self.universe.systems.is_empty() {
            BTreeSet::from([0])
        } else {
            self.systems().iter().map(|s| s.id).collect()
        };
        let mut book: BTreeMap<StellaratorAddress, u32> = BTreeMap::new();
        let found = self.stellarators.book.get(&player);
        for (system, address) in &addresses {
            let known = found.is_some_and(|f| f.contains(address))
                || (self.stellarator_surveyed(player)
                    && self
                        .stellarators
                        .rings
                        .keys()
                        .any(|r| self.system_of_entity(*r) == Some(*system)));
            if known && live.contains(system) {
                book.insert(*address, *system);
            }
        }
        book.into_iter().collect()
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
        if command.subject.is_some()
            || (command.text.is_some() != (command.kind == DIAL_STELLARATOR))
        {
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
            (DIAL_STELLARATOR, from, None, None) => {
                let address = command
                    .text
                    .as_deref()
                    .and_then(StellaratorAddress::parse)
                    .ok_or(SimError::NoAddress)?;
                self.dial_check(command.player, from)?;
                let dialed = self.tick;
                let opens = dialed.saturating_add(self.stellarator_dial_ticks());
                self.stellarators.links.insert(
                    from,
                    StellaratorLink {
                        to: None,
                        address,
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
        let ordinal = self.next_stellarator_ordinal(pos.body);
        self.stellarators.rings.insert(
            id,
            PlacedStellarator {
                by: player,
                tick,
                ordinal,
            },
        );
        // Its address goes into the placer's book at once (task 254).
        if let Some(address) = self.stellarator_address(id) {
            self.stellarators
                .book
                .entry(player)
                .or_default()
                .insert(address);
        }
        let cooldown = self.stellarator_cooldown();
        if let Some(path) = self.ascension.paths.get_mut(&player) {
            path.stellarator_ready = tick + cooldown;
        }
        Ok(())
    }

    /// The number the next stellarator placed on `body` takes: one above the highest standing.
    fn next_stellarator_ordinal(&self, body: BodyId) -> u32 {
        self.stellarators
            .rings
            .iter()
            .filter(|(id, _)| self.entity(**id).is_some_and(|e| e.pos.body == body))
            .map(|(_, placed)| placed.ordinal)
            .max()
            .map_or(1, |n| n + 1)
    }

    /// At the start of a tick: forgets stellarators that are gone (with a destroyed planet) and
    /// their links, closes the links whose time is up, and ends the dials whose time is up: each
    /// opens to an idle stellarator of the dialed system (not the dialing one) the random
    /// generator chooses, in the dialing stellarators' id order, or ends with no answer.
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
            rings.contains_key(from)
                && l.to.is_none_or(|to| rings.contains_key(&to))
                && tick < l.closes
        });
        let due: Vec<(EntityId, StellaratorLink)> = self
            .stellarators
            .links
            .iter()
            // Chosen in the last tick of dialing, so the link stands open from `opens` on.
            .filter(|(_, l)| l.to.is_none() && tick.saturating_add(1) >= l.opens)
            .map(|(from, l)| (*from, *l))
            .collect();
        if due.is_empty() {
            return;
        }
        let addresses = self.stellarator_addresses();
        for (from, link) in due {
            let busy: BTreeSet<EntityId> = self
                .stellarators
                .links
                .iter()
                .flat_map(|(f, l)| [Some(*f), l.to])
                .flatten()
                .collect();
            let idle: Vec<EntityId> = self
                .stellarators
                .rings
                .keys()
                .copied()
                .filter(|r| *r != from && !busy.contains(r))
                .filter(|r| {
                    self.system_of_entity(*r)
                        .and_then(|s| addresses.get(&s))
                        .is_some_and(|a| *a == link.address)
                })
                .collect();
            let chosen = match idle.len() {
                0 => None,
                1 => Some(idle[0]),
                n => Some(idle[self.rng.range(0, n as u32) as usize]),
            };
            match chosen {
                Some(to) => {
                    if let Some(l) = self.stellarators.links.get_mut(&from) {
                        l.to = Some(to);
                    }
                    self.stellarators
                        .book
                        .entry(link.player)
                        .or_default()
                        .insert(link.address);
                }
                // No answer: the stellarator is idle again.
                None => {
                    self.stellarators.links.remove(&from);
                }
            }
        }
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
            Some(StellaratorLink {
                to: Some(to),
                opens,
                ..
            }) if tick >= opens => {
                if self.pass_through(id, to) {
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
            book: self
                .stellarators
                .book
                .iter()
                .flat_map(|(p, a)| a.iter().map(|a| (*p, *a)))
                .collect(),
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
        let mut rings: BTreeMap<EntityId, PlacedStellarator> = snapshot.rings.into_iter().collect();
        // A save from before the names has no number: they are given in id order per planet.
        let ids: Vec<EntityId> = rings.keys().copied().collect();
        for id in ids {
            if rings[&id].ordinal == 0 {
                let body = self.entity(id).map(|e| e.pos.body);
                let ordinal = rings
                    .iter()
                    .filter(|(other, p)| {
                        **other < id
                            && p.ordinal > 0
                            && self.entity(**other).map(|e| e.pos.body) == body
                    })
                    .map(|(_, p)| p.ordinal)
                    .max()
                    .map_or(1, |n| n + 1);
                rings.get_mut(&id).expect("listed").ordinal = ordinal;
            }
        }
        let mut busy = BTreeSet::new();
        for (from, link) in &snapshot.links {
            if !rings.contains_key(from)
                || link.to.is_some_and(|to| !rings.contains_key(&to))
                || !busy.insert(*from)
                || link.to.is_some_and(|to| !busy.insert(to))
                || link.address.0 >= ADDRESS_COUNT
            {
                return Err(bad(
                    "a stellarator link between unknown or busy stellarators",
                ));
            }
        }
        if snapshot.book.iter().any(|(_, a)| a.0 >= ADDRESS_COUNT) {
            return Err(bad("a stellarator address out of range"));
        }
        let mut book: BTreeMap<PlayerId, BTreeSet<StellaratorAddress>> = BTreeMap::new();
        for (player, address) in snapshot.book {
            book.entry(player).or_default().insert(address);
        }
        self.stellarators = StellaratorState {
            rings,
            links: snapshot.links.into_iter().collect(),
            book,
        };
        Ok(())
    }
}
