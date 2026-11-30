// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Commands and the bounded-lifetime order book.

use crate::{EntityId, PlayerId, Pos};
use rom_rules::{DefId, EntityType, OrderTarget};

/// A rules-table order vocabulary key, independent of content definitions.
pub type OrderKindKey = String;

/// Monotonically allocated order identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct OrderId(pub u64);

/// Player input validated at submission and applied at the next tick boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// Issuing player.
    pub player: PlayerId,
    /// Entity receiving the order.
    pub executor: EntityId,
    /// Key in the rules order vocabulary.
    pub kind: OrderKindKey,
    /// Optional subject, including a construction or ability definition.
    pub subject: Option<DefId>,
    /// Optional entity target.
    pub target_entity: Option<EntityId>,
    /// Optional point or placement; travel uses only `body`, the destination star id.
    pub target_pos: Option<Pos>,
    /// Append when true; replace existing orders when false.
    pub queue: bool,
    /// Free text: the new name of a `rename_city` order (task 144); None for every other kind.
    pub text: Option<String>,
    /// A construction's facing in degrees, as [`crate::Entity::facing`], snapped to a multiple
    /// of 45; None faces 0 (task 147). Every other kind ignores it.
    pub facing: Option<u16>,
}

/// Order lifecycle; terminal states are counted and immediately discarded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrderStatus {
    /// Waiting behind the front order.
    Queued,
    /// At the front of the executor's queue.
    Active,
    /// Waiting for a condition supplied by a later simulation system.
    Blocked(String),
    /// Completed successfully.
    Done,
    /// Replaced, stopped, or removed with its executor.
    Cancelled,
    /// Could not complete, with a machine-readable reason.
    Failed(String),
}

/// One live order, retaining all input needed to advance or hash it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    /// Stable order identity.
    pub id: OrderId,
    /// Issuing player.
    pub player: PlayerId,
    /// Executor identity.
    pub executor: EntityId,
    /// Rules vocabulary key.
    pub kind: OrderKindKey,
    /// Optional subject definition.
    pub subject: Option<DefId>,
    /// Optional entity target.
    pub target_entity: Option<EntityId>,
    /// Optional point; travel uses only `body`, the destination star id.
    pub target_pos: Option<Pos>,
    /// A construction's facing, snapped to a multiple of 45 degrees (task 147); 0 otherwise.
    pub facing: u16,
    /// The ally a construction in its territory is raised for (task 192); `None` when the
    /// site is the issuing player's own.
    pub host: Option<PlayerId>,
    /// Current lifecycle state.
    pub status: OrderStatus,
    /// Number of ticks this order has advanced.
    pub progress_ticks: u64,
    /// World tick at submission.
    pub issued_tick: u64,
    /// Captured production duration, or the current construction duration.
    pub total_ticks: Option<u64>,
    /// Resource amounts actually paid at submission, in resource id order.
    pub payment: Vec<(DefId, i64)>,
    /// Fractional construction work, with denominator 100.
    pub build_remainder: i64,
    /// Whether this order was created by automatic combat acquisition.
    pub automatic: bool,
    /// Original position for a defensive pursuit or return; a patrol's other end.
    pub home: Option<Pos>,
    /// Walking speed cap in milli-tiles per second: the slowest member of a formation
    /// that keeps to its slowest member's pace.
    pub pace: Option<i64>,
    /// The enemy a guard is fighting off, while it does.
    pub engaged: Option<EntityId>,
    pub(crate) route: Option<Box<crate::wealth::RouteState>>,
    pub(crate) movement: Option<MoveState>,
}

impl Order {
    /// The player a construction's site belongs to: the ally it is raised for (task 192), or
    /// the issuing player.
    pub fn site_owner(&self) -> PlayerId {
        self.host.unwrap_or(self.player)
    }

    /// An order the simulation makes for itself, outside every queue (it has no identity).
    pub(crate) fn internal(
        player: PlayerId,
        executor: EntityId,
        kind: &str,
        target_entity: Option<EntityId>,
        target_pos: Option<Pos>,
    ) -> Self {
        Self {
            id: OrderId(0),
            player,
            executor,
            kind: kind.into(),
            subject: None,
            target_entity,
            target_pos,
            facing: 0,
            host: None,
            status: OrderStatus::Active,
            progress_ticks: 0,
            issued_tick: 0,
            total_ticks: None,
            payment: Vec::new(),
            build_remainder: 0,
            automatic: true,
            home: None,
            pace: None,
            engaged: None,
            route: None,
            movement: None,
        }
    }
}

/// An accepted order that failed while it ran, as its player is told of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderFailure {
    /// Tick of the failure.
    pub tick: u64,
    /// The order's identity.
    pub order: OrderId,
    /// Its executor.
    pub executor: EntityId,
    /// Its kind.
    pub kind: OrderKindKey,
    /// Its subject definition.
    pub subject: Option<DefId>,
    /// Its entity target.
    pub target_entity: Option<EntityId>,
    /// Its point target.
    pub target_pos: Option<Pos>,
    /// The machine-readable reason (`no_path`, `no_slot`, `target_gone`, …).
    pub reason: String,
}

/// Walking progress: the current straight segment and the remaining waypoints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MoveState {
    /// Where the current segment started.
    pub origin: Pos,
    /// Rounded-up length of the current segment.
    pub distance: u64,
    /// Distance covered along the current segment.
    pub traveled: u64,
    /// This walker's final point, including any group offset.
    pub goal: Pos,
    /// Intermediate points of a smoothed path, walked before `goal`.
    pub waypoints: Vec<Pos>,
    /// Segments completed; the walk has arrived once this exceeds `waypoints.len()`.
    pub index: usize,
    /// Search this walker is waiting for.
    pub request: Option<u64>,
    /// Repaths since the last waypoint was reached.
    pub repaths: u32,
}

impl MoveState {
    /// End of the current segment, or None once arrived.
    pub fn target(&self) -> Option<Pos> {
        match self.index.cmp(&self.waypoints.len()) {
            std::cmp::Ordering::Less => Some(self.waypoints[self.index]),
            std::cmp::Ordering::Equal => Some(self.goal),
            std::cmp::Ordering::Greater => None,
        }
    }
}

pub(crate) fn has_component(entity: &EntityType, needs: &str) -> bool {
    match needs {
        "" => true,
        "movement" => entity.movement.is_some(),
        "weapon" => !entity.weapons.is_empty(),
        "builder" => entity.builder.is_some(),
        "harvester" => !entity.harvester.is_empty(),
        "healer" => entity.healer.is_some(),
        "trader" => entity.trader.is_some(),
        "container" => entity.container.is_some(),
        "gather_site" => entity.gather_site.is_some(),
        "producer" => entity.producer.is_some(),
        "energy" => entity.energy.is_some(),
        "colony" => entity.colony.is_some(),
        "market" => entity.market.is_some(),
        _ => false,
    }
}

pub(crate) fn target_matches(command: &Command, target: OrderTarget) -> bool {
    let entity = command.target_entity.is_some();
    let point = command.target_pos.is_some();
    match target {
        OrderTarget::None => !entity && !point && command.subject.is_none(),
        OrderTarget::Point => point && !entity,
        OrderTarget::Entity => entity && !point,
        // Construction has a subject and may also carry its placement point.
        OrderTarget::Def => command.subject.is_some() && !entity,
        OrderTarget::EntityOrPoint => entity != point,
    }
}
