// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The ascended planet (task 232, `docs/ascended-play.md` section 1): on ascending a player
//! chooses good or evil and one land unit type as its avatar on Empyrean, the celestial home's
//! planet. The avatar takes damage only from other avatars, the planet heals it, and a player
//! whose avatar is killed is defeated. Descending removes it and ends the path.

use crate::{
    Command, EntityId, Order, OrderId, OrderStatus, PlayerId, Pos, SimError, Topology, World,
};
use rom_geo::SurfacePos;
use rom_rules::{DefId, EntityClass, Layer, Owned, ProductionMode};

/// The order kind of an ascended player choosing the good path and its avatar.
pub const ASCEND_GOOD: &str = "ascend_good";
/// The order kind of an ascended player choosing the evil path and its avatar.
pub const ASCEND_EVIL: &str = "ascend_evil";

/// The orders an avatar takes: it moves and fights, nothing else (it builds, gathers, boards
/// and leaves nothing).
const AVATAR_ORDERS: [&str; 9] = [
    "move",
    "attack",
    "attack_move",
    "attack_ground",
    "stop",
    "patrol",
    "stance",
    "guard",
    "jump",
];

/// Where avatars are set down: the middle and the quarters of every face of Empyrean, in this
/// order; the one farthest from the avatars already there is taken.
const SPAWN_POINTS: [(i32, i32); 5] = [(2, 2), (1, 1), (3, 1), (1, 3), (3, 3)];

/// Tiles searched around a spawn point for ground the avatar can stand on.
const SPAWN_SEARCH: i32 = 12;

/// The side an ascended player chose on ascending (task 232).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    /// The good: terraforms and creates (task 233).
    Good,
    /// The evil: destroys (task 234).
    Evil,
}

impl Side {
    /// The save's and the views' spelling: `good` or `evil`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Good => "good",
            Self::Evil => "evil",
        }
    }

    /// Reads `good` or `evil`.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "good" => Some(Self::Good),
            "evil" => Some(Self::Evil),
            _ => None,
        }
    }

    /// The order kind that chooses this side.
    pub fn order_kind(self) -> &'static str {
        match self {
            Self::Good => ASCEND_GOOD,
            Self::Evil => ASCEND_EVIL,
        }
    }

    /// The side an order kind chooses, if it is one of the two.
    pub fn of_order(kind: &str) -> Option<Self> {
        match kind {
            ASCEND_GOOD => Some(Self::Good),
            ASCEND_EVIL => Some(Self::Evil),
            _ => None,
        }
    }
}

/// The path of an ascended player: the side it chose, its avatar on Empyrean, and the good's
/// progression (task 233): what it terraformed and created, the evil's (task 234): what it
/// destroyed, and when their powers are ready again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AscendedPath {
    /// Good or evil, chosen once per ascension.
    pub side: Side,
    /// The avatar's entity while it lives; `None` in a world without Empyrean's surface.
    pub avatar: Option<EntityId>,
    /// Bodies it brought to life on this path (task 233).
    pub terraformed: u32,
    /// Bodies it created and then brought to life (task 233).
    pub created_living: u32,
    /// Star systems it created (task 233).
    pub stars: u32,
    /// The tick from which it may create a planet body again (task 233).
    pub body_ready: u64,
    /// The tick from which it may create a star again (task 233).
    pub star_ready: u64,
    /// Cities it destroyed (task 234).
    pub cities_destroyed: u32,
    /// Planets and resource bodies it destroyed (task 234).
    pub planets_destroyed: u32,
    /// Star systems it destroyed (task 234).
    pub systems_destroyed: u32,
    /// The tick from which it may destroy a city again (task 234).
    pub city_ready: u64,
    /// The tick from which it may destroy a planet again (task 234).
    pub planet_ready: u64,
    /// The tick from which it may destroy a star system again (task 234).
    pub system_ready: u64,
    /// The tick from which it may place a stellarator again (task 235).
    pub stellarator_ready: u64,
    /// The tick the avatar's arrival grace ends on (task 252): it cannot be harmed before it;
    /// 0 when it has none (ended early by its own attack, or never given).
    pub grace_end: u64,
}

impl AscendedPath {
    /// A path just chosen: nothing done yet, every power ready.
    pub fn new(side: Side, avatar: Option<EntityId>) -> Self {
        Self {
            side,
            avatar,
            terraformed: 0,
            created_living: 0,
            stars: 0,
            body_ready: 0,
            star_ready: 0,
            cities_destroyed: 0,
            planets_destroyed: 0,
            systems_destroyed: 0,
            city_ready: 0,
            planet_ready: 0,
            system_ready: 0,
            stellarator_ready: 0,
            grace_end: 0,
        }
    }
}

impl World {
    /// The path of an ascended `player` once it has chosen one.
    pub fn ascended_path(&self, player: PlayerId) -> Option<AscendedPath> {
        self.ascension.paths.get(&player).copied()
    }

    /// The side of an ascended `player` once chosen.
    pub fn side(&self, player: PlayerId) -> Option<Side> {
        self.ascended_path(player).map(|p| p.side)
    }

    /// The avatar of `player`, while it lives.
    pub fn avatar(&self, player: PlayerId) -> Option<EntityId> {
        self.ascended_path(player).and_then(|p| p.avatar)
    }

    /// Whether `id` is an ascended player's avatar.
    pub fn is_avatar(&self, id: EntityId) -> bool {
        self.ascension.paths.values().any(|p| p.avatar == Some(id))
    }

    /// Every avatar standing on Empyrean, by player.
    pub fn avatars(&self) -> impl Iterator<Item = (PlayerId, EntityId)> + '_ {
        self.ascension
            .paths
            .iter()
            .filter_map(|(player, path)| Some((*player, path.avatar?)))
    }

    /// Whether `player` is ascended and has still to choose its side and avatar (the ascension
    /// dialog is open for it): no path and no choice waiting for the next tick.
    pub fn choosing_path(&self, player: PlayerId) -> bool {
        self.is_ascended(player)
            && !self.ascension.paths.contains_key(&player)
            && !self
                .pending
                .iter()
                .any(|(o, _)| o.player == player && Side::of_order(&o.kind).is_some())
    }

    /// The unit types `player` may take as its avatar, in id order: the land units its faction
    /// could train with the technologies, age and faction it holds (unchanged while ascended):
    /// available to the faction, unlocked, not obsolete, trained by a producer the faction has,
    /// moving on the ground (its movement class flies not, climbs to no orbit, takes not off,
    /// crosses open land and no space) and not spent by its own attack. No aircraft, ships or
    /// spacecraft; nothing is chosen by key.
    pub fn avatar_choices(&self, player: PlayerId) -> Vec<DefId> {
        let Some(p) = self.players.get(&player) else {
            return Vec::new();
        };
        let rules = &self.rules;
        let faction = p.faction;
        let sources = p.active_sources();
        // A building another type needs counts as had when the faction has it: the player held
        // or could raise every building before it ascended.
        let had: Owned = rules
            .entity_types
            .keys()
            .copied()
            .filter(|id| rules.is_available(*id, faction))
            .collect();
        let trainable = |id: DefId| {
            rules
                .production_by_product
                .get(&id)
                .into_iter()
                .flatten()
                .any(|row| {
                    row.mode == ProductionMode::Train
                        && rules.is_available(row.producer_type_id, faction)
                        && rules.is_unlocked(row.producer_type_id, &sources, &had)
                })
        };
        rules
            .entity_types
            .values()
            .filter(|et| et.class == EntityClass::Unit)
            .filter(|et| self.is_land_type(et.id))
            .filter(|et| !et.weapons.iter().any(|w| w.consumed))
            .filter(|et| rules.is_available(et.id, faction))
            .filter(|et| rules.is_unlocked(et.id, &sources, &had))
            .filter(|et| !rules.is_obsolete(et.id, &sources, &had))
            .filter(|et| trainable(et.id))
            .map(|et| et.id)
            .collect()
    }

    /// Whether units of `type_id` move on the ground only: a movement class that does not fly,
    /// no climb to orbit and no take-off, and that crosses open land and no space.
    fn is_land_type(&self, type_id: DefId) -> bool {
        let Some(movement) = self
            .rules
            .entity_types
            .get(&type_id)
            .and_then(|et| et.movement.as_ref())
        else {
            return false;
        };
        if movement.climb_ticks > 0
            || movement.takeoff_ticks > 0
            || self
                .rules
                .movement_classes
                .get(&movement.movement_class_id)
                .is_none_or(|c| c.flies)
        {
            return false;
        }
        let crossed = || {
            self.rules
                .movement_class_terrain
                .get(&movement.movement_class_id)
                .into_iter()
                .flatten()
                .filter(|row| row.speed_pct > 0)
                .filter_map(|row| self.rules.terrains.get(&row.terrain_id))
        };
        // Open land (ground a building may stand on): a ship sails rivers, never the plain.
        crossed().any(|t| t.layer == Layer::Ground && t.buildable)
            && !crossed().any(|t| t.layer == Layer::Space)
    }

    /// Checks that `player` may choose a path with `avatar` now: ascended, not chosen yet this
    /// ascension, and an avatar among [`World::avatar_choices`] (none in a world without
    /// Empyrean's surface).
    fn path_check(&self, player: PlayerId, avatar: Option<DefId>) -> Result<(), SimError> {
        if !self.is_ascended(player) {
            return Err(SimError::OrdersClosed);
        }
        if self.ascension.paths.contains_key(&player) {
            return Err(SimError::PathChosen);
        }
        match (self.empyrean(), avatar) {
            (None, None) => Ok(()),
            (Some(_), Some(type_id)) if self.avatar_choices(player).contains(&type_id) => Ok(()),
            _ => Err(SimError::NotAnAvatar),
        }
    }

    /// Checks an `ascend_good` or `ascend_evil` command (no executor; the subject is the
    /// avatar's type) and queues it; it is applied at the next tick.
    pub(crate) fn submit_path(&mut self, command: Command) -> Result<OrderId, SimError> {
        if !self.rules.order_kinds.contains_key(&command.kind) {
            return Err(SimError::UnknownKind(command.kind));
        }
        if Side::of_order(&command.kind).is_none()
            || command.target_pos.is_some()
            || command.target_entity.is_some()
        {
            return Err(SimError::WrongTargetShape);
        }
        if self
            .pending
            .iter()
            .any(|(o, _)| o.player == command.player && Side::of_order(&o.kind).is_some())
        {
            return Err(SimError::PathChosen);
        }
        self.path_check(command.player, command.subject)?;
        let next = self
            .next_order_id
            .checked_add(1)
            .ok_or(SimError::IdExhausted)?;
        let id = OrderId(self.next_order_id);
        let mut order = Order::internal(command.player, EntityId(0), &command.kind, None, None);
        order.id = id;
        order.subject = command.subject;
        order.status = OrderStatus::Queued;
        order.issued_tick = self.tick;
        order.automatic = false;
        self.pending.push((order, false));
        self.next_order_id = next;
        Ok(id)
    }

    /// Applies a queued choice: the side is taken and the avatar stands on Empyrean at the
    /// spawn point farthest from the other avatars. Fails (and is counted) if the choice is no
    /// longer open or no ground is found for it.
    pub(crate) fn apply_path(&mut self, order: &Order) {
        let player = order.player;
        let Some(side) = Side::of_order(&order.kind) else {
            self.stats.orders_failed += 1;
            return;
        };
        if self.path_check(player, order.subject).is_err() {
            self.stats.orders_failed += 1;
            return;
        }
        let avatar = match order.subject {
            None => None,
            Some(type_id) => {
                let Some(at) = self.avatar_spawn(type_id) else {
                    self.stats.orders_failed += 1;
                    return;
                };
                match self.spawn(type_id, player, at) {
                    Ok(id) => Some(id),
                    Err(_) => {
                        self.stats.orders_failed += 1;
                        return;
                    }
                }
            }
        };
        let mut path = AscendedPath::new(side, avatar);
        if avatar.is_some() {
            let grace = self
                .rules
                .constant("ascended.avatar_grace_ticks")
                .unwrap_or(0)
                .max(0) as u64;
            path.grace_end = self.tick.saturating_add(grace);
        }
        self.ascension.paths.insert(player, path);
        // Now an avatar: its hit points are raised to the avatar's maximum, full.
        if let Some(id) = avatar {
            self.refresh_entity_stats(id);
        }
        self.stats.orders_done += 1;
    }

    /// Where a new avatar of `type_id` stands: of the middle and quarters of Empyrean's faces,
    /// each moved to the nearest tile it can stand on, the one farthest (by the chord through
    /// the planet) from every avatar there; the first such point when there is none.
    pub(crate) fn avatar_spawn(&self, type_id: DefId) -> Option<Pos> {
        let body = self.empyrean()?;
        let Topology::Cube(cube) = self.geo(body).topology else {
            return None;
        };
        let point = |p: Pos| {
            cube.sphere_point(SurfacePos {
                face: p.face,
                x: i64::from(p.x),
                y: i64::from(p.y),
            })
            .map(i64::from)
        };
        let others: Vec<[i64; 3]> = self
            .avatars()
            .filter_map(|(_, id)| self.entity(id))
            .filter(|e| e.pos.body == body)
            .map(|e| point(e.pos))
            .collect();
        let n = cube.n as i32;
        let mut best: Option<(i64, Pos)> = None;
        for face in 0..6u8 {
            for (qx, qy) in SPAWN_POINTS {
                let (cx, cy) = (n * qx / 4, n * qy / 4);
                let Some(at) = self.standing_near(type_id, body, face, (cx, cy), n) else {
                    continue;
                };
                let p = point(at);
                let room = others
                    .iter()
                    .map(|o| (0..3).map(|k| (p[k] - o[k]).pow(2)).sum::<i64>())
                    .min()
                    .unwrap_or(i64::MAX);
                if best.is_none_or(|(r, _)| room > r) {
                    best = Some((room, at));
                }
            }
        }
        best.map(|(_, at)| at)
    }

    /// The centre of the nearest tile to tile `centre` of `face` on which a unit of `type_id`
    /// stands, searched ring by ring up to [`SPAWN_SEARCH`] tiles, in row order within a ring:
    /// open ground first (buildable terrain that does not block sight, so an avatar appears in
    /// the open, not deep in a forest), any ground it stands on if there is none.
    fn standing_near(
        &self,
        type_id: DefId,
        body: crate::BodyId,
        face: u8,
        centre: (i32, i32),
        n: i32,
    ) -> Option<Pos> {
        let open = |at: Pos| {
            self.terrain_at(at)
                .and_then(|t| self.rules.terrains.get(&t))
                .is_some_and(|t| t.buildable && !t.blocks_los)
        };
        self.standing_where(type_id, body, face, centre, n, &open)
            .or_else(|| self.standing_where(type_id, body, face, centre, n, &|_| true))
    }

    /// [`Self::standing_near`] among the tiles that pass `also`.
    fn standing_where(
        &self,
        type_id: DefId,
        body: crate::BodyId,
        face: u8,
        (cx, cy): (i32, i32),
        n: i32,
        also: &dyn Fn(Pos) -> bool,
    ) -> Option<Pos> {
        for ring in 0..=SPAWN_SEARCH {
            for dy in -ring..=ring {
                for dx in -ring..=ring {
                    if dx.abs().max(dy.abs()) != ring {
                        continue;
                    }
                    let (x, y) = (cx + dx, cy + dy);
                    if !(0..n).contains(&x) || !(0..n).contains(&y) {
                        continue;
                    }
                    let at = Pos::on(body, face, x * 1000 + 500, y * 1000 + 500);
                    if also(at) && self.can_stand(type_id, at) {
                        return Some(at);
                    }
                }
            }
        }
        None
    }

    /// Whether an ascended `player` may give `kind` to `executor`: its avatar takes orders that
    /// move and fight.
    pub(crate) fn avatar_order(&self, player: PlayerId, executor: EntityId, kind: &str) -> bool {
        self.is_ascended(player)
            && self.avatar(player) == Some(executor)
            && AVATAR_ORDERS.contains(&kind)
    }

    /// Whether a hit owned by `attacker` may harm `target`: an avatar is harmed only by what an
    /// ascended player owns, its own avatar (ascended beings are killed only by ascended
    /// beings).
    pub(crate) fn may_wound(&self, attacker: PlayerId, target: EntityId) -> bool {
        // Nothing harms a stellarator (task 235).
        !self.is_stellarator(target)
            && (!self.is_avatar(target) || self.is_ascended(attacker))
            && self.grace_ticks_left(target) == 0
    }

    /// The ticks of arrival grace `id` has left (task 252): 0 when it is no avatar, has none or
    /// its grace is over. Nothing harms an avatar in its grace.
    pub fn grace_ticks_left(&self, id: EntityId) -> u64 {
        self.ascension
            .paths
            .values()
            .find(|p| p.avatar == Some(id))
            .map_or(0, |p| p.grace_end.saturating_sub(self.tick))
    }

    /// An avatar that fires on another avatar, or on the ground, loses its grace for good.
    pub(crate) fn end_grace_on_attack(&mut self, attacker: EntityId, target: Option<EntityId>) {
        if target.is_some_and(|t| !self.is_avatar(t)) {
            return;
        }
        if let Some(path) = self
            .ascension
            .paths
            .values_mut()
            .find(|p| p.avatar == Some(attacker))
        {
            path.grace_end = 0;
        }
    }

    /// The share of its type's hit points an entity has at most, in percent: an avatar's
    /// `ascended.avatar_hp_pct` (task 252), 100 for anything else.
    pub(crate) fn max_hp_pct(&self, id: EntityId) -> i64 {
        if self.is_avatar(id) {
            self.rules
                .constant("ascended.avatar_hp_pct")
                .unwrap_or(100)
                .max(1)
        } else {
            100
        }
    }

    /// Notes an avatar that lost its last hit points, with whoever killed it; the player is
    /// defeated after the tick's deaths ([`World::defeat_fallen_avatars`]).
    pub(crate) fn note_fallen_avatar(&mut self, id: EntityId, killer: Option<PlayerId>) {
        let player = self
            .avatars()
            .find(|(_, avatar)| *avatar == id)
            .map(|(player, _)| player);
        if let Some(player) = player {
            self.ascension.fallen.push((player, killer));
        }
    }

    /// Defeats every player whose avatar fell this tick: the status `Defeated`, with the tick
    /// and the killer in its tally. The path ends.
    pub(crate) fn defeat_fallen_avatars(&mut self) {
        let mut fallen = std::mem::take(&mut self.ascension.fallen);
        fallen.sort_unstable();
        fallen.dedup_by_key(|(player, _)| *player);
        for (player, killer) in fallen {
            self.ascension.paths.remove(&player);
            self.ascension.ascended.remove(&player);
            self.victory
                .statuses
                .insert(player, crate::PlayerStatus::Defeated);
            let tick = self.tick;
            if let Some(t) = self.tally_mut(player) {
                t.defeated = Some((tick, killer));
            }
        }
    }

    /// Empyrean heals every avatar by `ascended.avatar_heal_pct` of its hit points once a game
    /// second, in combat too (at least one hit point).
    pub(crate) fn heal_avatars(&mut self) {
        if self.ascension.paths.is_empty() {
            return;
        }
        let rate = self
            .rules
            .constant("sim.ticks_per_second")
            .unwrap_or(1)
            .max(1) as u64;
        if !self.tick.is_multiple_of(rate) {
            return;
        }
        let pct = self
            .rules
            .constant("ascended.avatar_heal_pct")
            .unwrap_or(0)
            .max(0);
        if pct == 0 {
            return;
        }
        let ids: Vec<EntityId> = self.avatars().map(|(_, id)| id).collect();
        for id in ids {
            let Some(e) = self.entities[id.0 as usize].as_mut() else {
                continue;
            };
            if e.hp <= 0 || e.hp >= e.max_hp {
                continue;
            }
            let amount = (i128::from(e.max_hp) * i128::from(pct) / 100).max(1) as i64;
            e.hp = e.hp.saturating_add(amount).min(e.max_hp);
        }
    }

    /// Ends the path of a descending `player`: its avatar leaves Empyrean (no stain, no loss)
    /// and its side ends; a later ascension chooses again.
    pub(crate) fn end_path(&mut self, player: PlayerId) {
        if let Some(path) = self.ascension.paths.remove(&player)
            && let Some(id) = path.avatar
            && self.entity(id).is_some()
        {
            self.despawn(id).expect("live avatar");
        }
    }
}
