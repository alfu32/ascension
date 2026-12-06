// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The capital passes on, and a player may move it (task 221).
//!
//! When a player's capital is lost (taken by another player under the conquest rule, or gone
//! under any rule) and the player still owns a complete city, the largest becomes the capital
//! at once: the city with the most own buildings in it (the city itself and every building
//! placed in its area), then the one founded first (the lower id). A player that has no capital
//! takes one the same way as soon as it owns a complete city. Under capital hold and sudden
//! death a capital taken by an enemy stays the capital: the hold decides defeat as before.
//!
//! Losing a capital puts every definition tagged `capital_loss` in force on its player for the
//! longest `duration_ticks` of its modifier rows: a timed effect, counted wherever the player's
//! stats are read with the sources in force ([`World::in_force_sources`]).
//!
//! The `move_capital` order on an own complete city that is not the capital pays the
//! `capital.move_<resource>` constants × the player stat `capital_move_price` (percent; the age
//! rows give the task 209 factors), and the city becomes the capital `capital.move_ticks` later.
//! The move is cancelled if either city is lost on the way; the next order waits
//! `capital.move_cooldown_ticks` after the move.

use crate::{Command, EntityId, OrderId, PlayerId, PlayerStatus, SimError, World};
use rom_rules::{DefId, StackedSources};
use std::collections::BTreeMap;

/// The order that moves the capital to an own city.
pub const MOVE_CAPITAL: &str = "move_capital";
/// The tag of the definitions whose modifier rows a player suffers after losing its capital.
pub const CAPITAL_LOSS_TAG: &str = "capital_loss";
/// The player stat, in percent, applied to the base price of a move.
pub const CAPITAL_MOVE_PRICE: &str = "capital_move_price";

/// A capital move under way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapitalMove {
    /// The city that becomes the capital.
    pub city: EntityId,
    /// The tick the order was given.
    pub since: u64,
    /// The tick the city becomes the capital.
    pub ends: u64,
}

impl World {
    fn constant_ticks(&self, key: &str) -> u64 {
        self.rules.constant(key).unwrap_or(0).max(0) as u64
    }

    /// How long the old capital stays after a `move_capital` order (`capital.move_ticks`).
    pub fn capital_move_ticks(&self) -> u64 {
        self.constant_ticks("capital.move_ticks")
    }

    /// How long after a move the next may be ordered (`capital.move_cooldown_ticks`).
    pub fn capital_move_cooldown_ticks(&self) -> u64 {
        self.constant_ticks("capital.move_cooldown_ticks")
    }

    /// The capital move `player` has under way.
    pub fn capital_move(&self, player: PlayerId) -> Option<CapitalMove> {
        self.capture.moves.get(&player).copied()
    }

    /// The tick from which `player` may order its next move; 0 when it never moved.
    pub fn capital_move_ready(&self, player: PlayerId) -> u64 {
        self.capture.move_ready.get(&player).copied().unwrap_or(0)
    }

    /// What moving the capital costs `player` now, in resource id order: each
    /// `capital.move_<resource>` constant × the stat `capital_move_price` / 100.
    pub fn capital_move_price(&self, player: PlayerId) -> Vec<(DefId, i64)> {
        let pct = self
            .rules
            .player_stat(CAPITAL_MOVE_PRICE, 100, &self.active_sources(player));
        self.rules
            .resources
            .keys()
            .filter_map(|resource| {
                let suffix = self.rules.key(*resource).strip_prefix("res.")?;
                let base = self.rules.constant(&format!("capital.move_{suffix}"))?;
                let amount = (i128::from(base) * i128::from(pct) / 100)
                    .clamp(0, i128::from(i64::MAX)) as i64;
                (amount > 0).then_some((*resource, amount))
            })
            .collect()
    }

    /// The timed effects in force on `player`, each with the tick it ends, in definition order.
    pub fn timed_effects(&self, player: PlayerId) -> impl Iterator<Item = (DefId, u64)> + '_ {
        self.capture
            .effects
            .range((player, DefId(0))..=(player, DefId(u32::MAX)))
            .map(|((_, def), end)| (*def, *end))
    }

    /// The sources in force on `player` now: its orbiters up (task 215; over `body` when given)
    /// and its timed effects (each once).
    pub(crate) fn in_force_sources(
        &self,
        player: PlayerId,
        body: Option<crate::BodyId>,
    ) -> StackedSources {
        let mut sources = self.orbit_sources(player, body);
        for (def, _) in self.timed_effects(player) {
            sources.entry(def).or_insert(1);
        }
        sources
    }

    /// The size of each complete own city of `player` that may be a capital (automated
    /// colonies cannot): the city and its own buildings, in city id order.
    pub fn city_sizes(&self, player: PlayerId) -> BTreeMap<EntityId, u32> {
        let mut sizes: BTreeMap<EntityId, u32> = self
            .territory
            .cities
            .iter()
            .filter(|id| {
                self.entity(**id).is_some_and(|e| {
                    e.owner == player
                        && e.build_progress.is_none()
                        && !e.neutralised
                        && self.counts_as_city(e.type_id)
                })
            })
            .map(|id| (*id, 1))
            .collect();
        if sizes.is_empty() {
            return sizes;
        }
        for e in self.entities() {
            if e.owner == player
                && e.build_progress.is_none()
                && let Some(size) = e.city_id.and_then(|city| sizes.get_mut(&city))
            {
                *size += 1;
            }
        }
        sizes
    }

    /// The city that takes `player`'s capital: its largest complete city, then the oldest.
    pub fn successor(&self, player: PlayerId) -> Option<EntityId> {
        self.city_sizes(player)
            .into_iter()
            .max_by_key(|(id, size)| (*size, std::cmp::Reverse(*id)))
            .map(|(id, _)| id)
    }

    /// Why `player` cannot move its capital to `city` now, if it cannot.
    pub fn check_capital_move(&self, player: PlayerId, city: EntityId) -> Result<(), SimError> {
        self.check_orders_open(player)?;
        let e = self.entity(city).ok_or(SimError::UnknownExecutor(city))?;
        if e.owner != player {
            return Err(SimError::ForeignOwner(city));
        }
        if !self.territory.cities.contains(&city) || !self.counts_as_city(e.type_id) {
            return Err(SimError::NotACity);
        }
        if e.build_progress.is_some() {
            return Err(SimError::IncompleteExecutor);
        }
        if e.neutralised {
            return Err(SimError::InactiveExecutor);
        }
        if self.capital(player) == Some(city) {
            return Err(SimError::AlreadyCapital);
        }
        if self.capital_move(player).is_some() {
            return Err(SimError::CapitalMoving);
        }
        if self.tick < self.capital_move_ready(player) {
            return Err(SimError::CapitalMoveCooling);
        }
        let purse = &self.players[&player].resources;
        if self
            .capital_move_price(player)
            .iter()
            .any(|(resource, amount)| purse.get(resource).copied().unwrap_or(0) < *amount)
        {
            return Err(SimError::InsufficientResources);
        }
        Ok(())
    }

    /// Checks a `move_capital` order, pays its price and starts the move at once.
    pub(crate) fn submit_capital_move(&mut self, command: Command) -> Result<OrderId, SimError> {
        if !self.rules.order_kinds.contains_key(&command.kind) {
            return Err(SimError::UnknownKind(command.kind));
        }
        if command.subject.is_some()
            || command.target_entity.is_some()
            || command.target_pos.is_some()
        {
            return Err(SimError::WrongTargetShape);
        }
        self.check_capital_move(command.player, command.executor)?;
        let next = self
            .next_order_id
            .checked_add(1)
            .ok_or(SimError::IdExhausted)?;
        let id = OrderId(self.next_order_id);
        self.next_order_id = next;
        let price = self.capital_move_price(command.player);
        let player = self.players.get_mut(&command.player).expect("checked");
        for (resource, amount) in &price {
            *player.resources.entry(*resource).or_default() -= amount;
        }
        let paid = price
            .iter()
            .fold(0i64, |sum, (_, amount)| sum.saturating_add(*amount));
        if let Some(t) = self.tally_mut(command.player) {
            t.spent = t.spent.saturating_add(paid);
        }
        let ends = self.tick.saturating_add(self.capital_move_ticks());
        self.capture.moves.insert(
            command.player,
            CapitalMove {
                city: command.executor,
                since: self.tick,
                ends,
            },
        );
        Ok(id)
    }

    /// Puts the definitions tagged `capital_loss` in force on `player`.
    fn suffer_capital_loss(&mut self, player: PlayerId) {
        let Some(tag) = self
            .rules
            .tags
            .values()
            .find(|t| t.key == CAPITAL_LOSS_TAG)
            .map(|t| t.id)
        else {
            return;
        };
        let now = self.tick.saturating_add(1);
        let effects: Vec<(DefId, u64)> = self
            .rules
            .tags_by_def
            .iter()
            .filter(|(_, tags)| tags.contains(&tag))
            .filter_map(|(def, _)| {
                let def = *def;
                let duration = self
                    .rules
                    .modifiers_from(def)
                    .iter()
                    .filter_map(|m| m.duration_ticks)
                    .max()?;
                Some((def, now.saturating_add(duration.max(0) as u64)))
            })
            .collect();
        for (def, end) in effects {
            let entry = self.capture.effects.entry((player, def)).or_insert(end);
            *entry = (*entry).max(end);
        }
    }

    /// End of a tick, after the captures: timed effects run out, lost capitals pass on, players
    /// without a capital take one, and moves finish or are cancelled.
    pub(crate) fn pass_capitals(&mut self) {
        let now = self.tick.saturating_add(1);
        self.capture.effects.retain(|_, end| *end > now);
        let conquest = self.victory.options.elimination == crate::Elimination::Conquest;
        let players: Vec<PlayerId> = self
            .players
            .keys()
            .copied()
            .filter(|p| {
                *p != PlayerId(0)
                    && matches!(
                        self.player_status(*p),
                        Some(PlayerStatus::Playing | PlayerStatus::Won)
                    )
            })
            .collect();
        for player in players {
            let capital = self.capital(player);
            let lost = capital.filter(|id| match self.entity(*id) {
                None => true,
                // Under capital hold and sudden death a taken capital stays: the hold decides.
                Some(e) => e.owner != player && conquest,
            });
            if lost.is_some() {
                self.capture.capitals.remove(&player);
                self.capture.holds.remove(&player);
                self.capture.moves.remove(&player);
                self.suffer_capital_loss(player);
                if let Some(to) = self.successor(player) {
                    self.capture.capitals.insert(player, to);
                }
            } else if capital.is_none()
                && let Some(to) = self.successor(player)
            {
                self.capture.capitals.insert(player, to);
            }
            let Some(going) = self.capital_move(player) else {
                continue;
            };
            let owned = |id: EntityId| self.entity(id).is_some_and(|e| e.owner == player);
            let old = self.capital(player);
            if !owned(going.city) || old.is_some_and(|id| !owned(id)) {
                self.capture.moves.remove(&player);
                continue;
            }
            if going.ends <= now {
                self.capture.moves.remove(&player);
                self.capture.capitals.insert(player, going.city);
                self.capture.holds.remove(&player);
                self.capture.move_ready.insert(
                    player,
                    now.saturating_add(self.capital_move_cooldown_ticks()),
                );
            }
        }
    }
}
