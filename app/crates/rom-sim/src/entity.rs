// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Stable identifiers and read-only entity views.

use crate::{Order, Pos};
use rom_rules::DefId;
use std::collections::{BTreeMap, VecDeque};

/// An entity slot that is never assigned to another entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct EntityId(pub u32);

/// Stable player identity; zero may represent neutral ownership.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlayerId(pub u32);

/// Ownership and team information established before simulation starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    /// Stable player identity.
    pub id: PlayerId,
    /// Team number.
    pub team: u32,
    /// Faction definition.
    pub faction: DefId,
    /// Current age definition.
    pub age: DefId,
    /// Available resource balances.
    pub resources: BTreeMap<DefId, i64>,
    /// Number of completed researches per technology.
    pub techs: BTreeMap<DefId, u32>,
}

impl Player {
    /// Returns researched technologies, current age, and faction in id order.
    pub fn active_sources(&self) -> rom_rules::ActiveSources {
        self.techs
            .iter()
            .filter(|(_, times)| **times > 0)
            .map(|(id, _)| *id)
            .chain([self.age, self.faction])
            .collect()
    }

    /// Returns types of completed entities owned in the supplied world.
    pub fn owned_types(&self, world: &crate::World) -> rom_rules::Owned {
        world.owned_types(self.id)
    }
}

/// An entity snapshot; World exposes immutable references only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entity {
    /// Stable entity identity.
    pub id: EntityId,
    /// Entity type definition.
    pub type_id: DefId,
    /// Owning player.
    pub owner: PlayerId,
    /// Current milli-tile position.
    pub pos: Pos,
    /// Facing in degrees, clockwise from positive x of the entity's face; it turns with
    /// the face frame when the entity crosses a face edge.
    pub facing: u16,
    /// Current hit points.
    pub hp: i64,
    /// Effective maximum hit points, retained for ratio-preserving updates.
    pub max_hp: i64,
    /// Effective line of sight in milli-tiles.
    pub los: i64,
    /// Combat stance definition.
    pub stance: DefId,
    /// Earliest tick at which each weapon id can fire again.
    pub cooldowns: BTreeMap<u32, u64>,
    /// Current energy pool; for a field emitter (task 156) the tick its upkeep is paid until.
    pub energy: i64,
    /// Fractional regeneration numerator, over ticks per second.
    pub energy_remainder: i64,
    /// Fractional healing numerator, over ticks per second.
    pub heal_remainder: i64,
    /// Fractional attrition damage numerator, over the income period.
    pub attrition_remainder: i64,
    /// Capturable building disabled at zero hit points.
    pub neutralised: bool,
    /// Tick at which a captured building finishes assimilation.
    pub assimilation_until: Option<u64>,
    pub(crate) killer: Option<PlayerId>,
    /// Completed construction ticks; None means complete.
    pub build_progress: Option<u32>,
    /// Fractional movement numerator, with denominator 100 × ticks per second.
    pub move_remainder: i128,
    /// Worker capacity computed when this gather site becomes complete.
    pub gather_slots: i64,
    /// Gather site whose slot this worker currently occupies.
    pub work_site: Option<EntityId>,
    /// Carrier or keeper containing this node; contained nodes are absent from the map.
    pub container_id: Option<EntityId>,
    /// City whose economy this building belongs to, chosen when it was placed.
    pub city_id: Option<EntityId>,
    /// Consecutive idle ticks since the last work search or accepted command.
    pub idle_ticks: u64,
    /// The enemy an armed entity that cannot move (a defence, a city) keeps firing at, whatever
    /// its order queue holds.
    pub aim: Option<EntityId>,
    pub(crate) orders: VecDeque<Order>,
}

impl Entity {
    /// Whether this worker is inside the gather building it works in: not drawn, not
    /// targetable, counted in the building, out again when it is given another order.
    pub fn is_inside(&self) -> bool {
        self.work_site.is_some()
    }

    /// Returns the executor's orders from active/front to last queued.
    pub fn orders(&self) -> &VecDeque<Order> {
        &self.orders
    }
}
