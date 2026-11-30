// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Resource accounting, ramp counters, and submission checks.

use crate::{Command, EntityId, Order, PlayerId, SimError, World};
use rom_rules::{DefId, EntityClass, LimitScope, ProductionMode, RampMode};

/// Resource amounts in resource id order.
type Price = Vec<(DefId, i64)>;

impl World {
    /// Grants a nonnegative resource amount for scenario setup.
    pub fn grant(
        &mut self,
        player: PlayerId,
        resource: DefId,
        amount: i64,
    ) -> Result<(), SimError> {
        if !self.rules.resources.contains_key(&resource) {
            return Err(SimError::UnknownResource(resource));
        }
        if amount < 0 {
            return Err(SimError::InvalidRules("negative resource grant"));
        }
        let player = self
            .players
            .get_mut(&player)
            .ok_or(SimError::UnknownPlayer(player))?;
        let balance = player.resources.entry(resource).or_default();
        *balance = balance.saturating_add(amount);
        Ok(())
    }

    /// Empties a player's store of a resource, for scenario setup (task 156: a scene without
    /// energy).
    pub fn drain(&mut self, player: PlayerId, resource: DefId) -> Result<(), SimError> {
        if !self.rules.resources.contains_key(&resource) {
            return Err(SimError::UnknownResource(resource));
        }
        self.players
            .get_mut(&player)
            .ok_or(SimError::UnknownPlayer(player))?
            .resources
            .insert(resource, 0);
        Ok(())
    }

    /// Evaluates the player's current population cap.
    pub fn population_cap(&self, player: PlayerId) -> i64 {
        self.rules.player_stat(
            "pop_cap",
            self.rules
                .constant("player.pop_cap.base")
                .expect("validated population constant"),
            &self.active_sources(player),
        )
    }

    /// Prices a subject with owned and queued ramp counts before applying modifiers.
    pub fn price(&self, player: PlayerId, def: DefId) -> Vec<(DefId, i64)> {
        self.price_less(player, def, 0)
    }

    /// What an own construction site of `def` was priced at: the price with that site left out
    /// of the ramp count (task 142).
    pub(crate) fn site_price(&self, player: PlayerId, def: DefId) -> Vec<(DefId, i64)> {
        self.price_less(player, def, 1)
    }

    /// The price of `def` with `less` of the player's own left out of the ramp count.
    fn price_less(&self, player: PlayerId, def: DefId, less: i64) -> Vec<(DefId, i64)> {
        let sources = self.active_sources(player);
        let n = self.rules.entity_type(def).map_or(0, |et| {
            self.count_subjects(Some(player), |id| match et.ramp_mode {
                RampMode::None => false,
                RampMode::PerType => id == def,
                RampMode::PerGroup => self
                    .rules
                    .entity_type(id)
                    .is_some_and(|other| other.ramp_group == et.ramp_group),
            })
        });
        self.rules
            .cost_of_ramped(def, &sources, u64::try_from(n - less).unwrap_or(0))
    }

    pub(crate) fn all_orders(&self) -> impl Iterator<Item = &Order> {
        self.entities()
            .chain(self.space.transits.values().map(|t| &t.entity))
            .flat_map(|e| e.orders.iter())
            .chain(self.pending.iter().map(|(o, _)| o))
    }

    /// Checks a production order and returns the price to pay and, for a construction raised
    /// for an ally (task 192), that ally.
    pub(crate) fn validate_economy_order(
        &self,
        command: &mut Command,
    ) -> Result<(Price, Option<PlayerId>), SimError> {
        let mode = match command.kind.as_str() {
            "train" => ProductionMode::Train,
            "research" => ProductionMode::Research,
            "construct" => ProductionMode::Construct,
            _ => return Ok((Vec::new(), None)),
        };
        let executor = self.entity(command.executor).expect("checked executor");
        let subject = command.subject.ok_or(SimError::WrongTargetShape)?;
        if !self
            .rules
            .production
            .get(&executor.type_id)
            .into_iter()
            .flatten()
            .any(|p| p.product_def_id == subject && p.mode == mode)
            || match mode {
                ProductionMode::Research => !self.rules.techs.contains_key(&subject),
                ProductionMode::Construct => self
                    .rules
                    .entity_type(subject)
                    .is_none_or(|e| e.class != EntityClass::Building),
                ProductionMode::Train => !self.rules.entity_types.contains_key(&subject),
                ProductionMode::Morph => true,
            }
        {
            return Err(SimError::ProductionUnavailable);
        }
        if executor.assimilation_until.is_some() {
            return Err(SimError::InactiveExecutor);
        }
        if executor.build_progress.is_some() {
            return Err(SimError::IncompleteExecutor);
        }
        // A construction in an ally's territory under cooperative building is the ally's
        // (task 192): every rule is checked as if the ally had placed it; the builder pays.
        let owner = match (mode, command.target_pos) {
            (ProductionMode::Construct, Some(pos)) => {
                self.construction_owner(command.player, subject, pos, command.facing.unwrap_or(0))
            }
            _ => command.player,
        };
        let payer = &self.players[&command.player];
        let player = &self.players[&owner];
        if !self.rules.is_available(subject, player.faction) {
            return Err(SimError::Unavailable);
        }
        if !self.rules.is_unlocked(
            subject,
            &player.active_sources(),
            &self.owned_types(player.id),
        ) {
            return Err(SimError::Locked);
        }
        if mode == ProductionMode::Train
            && self.rules.is_obsolete(
                subject,
                &player.active_sources(),
                &self.owned_types(player.id),
            )
        {
            return Err(SimError::Obsolete);
        }
        if mode == ProductionMode::Construct
            && self
                .rules
                .is_superseded_building(subject, &player.active_sources())
        {
            return Err(SimError::Superseded);
        }
        if let Some(et) = self.rules.entity_type(subject) {
            let counted = match et.limit_scope {
                LimitScope::PerPlayer => Some(Some(owner)),
                LimitScope::PerMatch => Some(None),
                _ => None,
            };
            if counted.is_some_and(|counted| {
                self.count_subjects(counted, |id| id == subject) >= et.limit_count
            }) {
                return Err(SimError::LimitReached);
            }
            if mode == ProductionMode::Construct
                && self.counts_as_city(subject)
                && self.city_count(owner) >= self.city_limit(owner)
            {
                return Err(SimError::CityLimit);
            }
        }
        if mode != ProductionMode::Construct {
            let producer = self.rules.entity_types[&executor.type_id]
                .producer
                .as_ref()
                .ok_or_else(|| SimError::MissingComponent("producer".into()))?;
            // Constructions are queued on builders, not producers, so the executor's own
            // queue and its pending orders are all there is.
            let queued = (executor.orders.len()
                + self
                    .pending
                    .iter()
                    .filter(|(o, _)| o.executor == command.executor)
                    .count()) as i64;
            if queued >= producer.queue_limit {
                return Err(SimError::QueueFull);
            }
        }
        if mode == ProductionMode::Research {
            self.check_research(command.player, subject)?;
        }
        if mode == ProductionMode::Construct {
            let pos = command.target_pos.ok_or(SimError::WrongTargetShape)?;
            // A building's facing turns its footprint (task 147); it is kept snapped.
            let facing = crate::construction::snap_facing(command.facing.unwrap_or(0));
            command.facing = (facing != 0).then_some(facing);
            let pos = self.placement_turned(owner, subject, pos, facing, false)?;
            self.check_city_limit(owner, subject, pos)?;
            command.target_pos = Some(pos);
        }
        // The owner's price, as a site of theirs is refunded at it (task 142).
        let price = self.price(owner, subject);
        if price
            .iter()
            .any(|(resource, amount)| payer.resources.get(resource).copied().unwrap_or(0) < *amount)
        {
            return Err(SimError::InsufficientResources);
        }
        Ok((price, (owner != command.player).then_some(owner)))
    }

    pub(crate) fn cancel_orders(&mut self, executor: EntityId) {
        self.set_work_site(executor, None);
        self.economy.dirty.insert(executor);
        let orders = std::mem::take(
            &mut self.entities[executor.0 as usize]
                .as_mut()
                .expect("live executor")
                .orders,
        );
        self.stats.orders_cancelled += orders.len() as u64;
        let pct = self
            .rules
            .constant("economy.cancel_refund_pct")
            .expect("validated refund constant");
        for order in orders {
            if matches!(order.kind.as_str(), "train" | "research") {
                for (resource, amount) in order.payment {
                    let refund = (i128::from(amount) * i128::from(pct) / 100) as i64;
                    let balance = self
                        .players
                        .get_mut(&order.player)
                        .expect("checked owner")
                        .resources
                        .entry(resource)
                        .or_default();
                    *balance = balance.saturating_add(refund);
                }
            }
        }
    }
}
