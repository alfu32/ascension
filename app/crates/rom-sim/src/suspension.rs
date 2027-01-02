// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Suspension (task 264): a lighter penalty than a ban. The server decides by its own clock
//! when a player is suspended and when the suspension ends, and journals both as entries that
//! every follower applies at the same tick ([`World::suspend`], [`World::unsuspend`]).
//!
//! A suspended player stays Playing but is frozen: every order is refused; the orders its units
//! had are dropped when the suspension starts (production queues are kept, paused); nothing it
//! owns works, gathers, trains, researches or builds, no income or trade pay reaches it and no
//! upkeep is charged. Its domain is protected both ways: nothing it owns harms another, and
//! nothing harms it ([`World::may_harm`]). It is never defeated while frozen. Everything goes on
//! where it stood once the suspension ends.

use crate::{PlayerId, SimError, World};

impl World {
    /// Suspends `player` (the server's entry, between two ticks): its units' orders and its
    /// pending orders are dropped (queued training and research stay, paused; what a dropped
    /// pending order had paid is given back) and it is frozen from now on. Returns whether it
    /// was not suspended already.
    pub fn suspend(&mut self, player: PlayerId) -> Result<bool, SimError> {
        if player == PlayerId(0) || !self.players.contains_key(&player) {
            return Err(SimError::InvalidPlayer);
        }
        if !self.suspended.insert(player) {
            return Ok(false);
        }
        let production = |kind: &str| matches!(kind, "train" | "research");
        let mut dropped = Vec::new();
        self.pending.retain(|(order, _)| {
            let keep = order.player != player || production(&order.kind);
            if !keep {
                dropped.push(order.clone());
            }
            keep
        });
        self.stats.orders_cancelled += dropped.len() as u64;
        for order in dropped {
            self.credit(player, &order.payment);
        }
        let owned: Vec<_> = self
            .entities()
            .filter(|e| e.owner == player && e.orders.iter().any(|o| !production(&o.kind)))
            .map(|e| e.id)
            .collect();
        for id in owned {
            self.set_work_site(id, None);
            self.economy.dirty.insert(id);
            let e = self.entities[id.0 as usize].as_mut().expect("owned entity");
            let before = e.orders.len();
            e.orders.retain(|o| production(&o.kind));
            self.stats.orders_cancelled += (before - e.orders.len()) as u64;
        }
        // A capital move under way is an order too (task 221).
        self.capture.moves.remove(&player);
        Ok(true)
    }

    /// Ends `player`'s suspension (the server's entry, between two ticks): everything it owns
    /// goes on where it stood. Returns whether it was suspended.
    pub fn unsuspend(&mut self, player: PlayerId) -> bool {
        self.suspended.remove(&player)
    }

    /// Whether the server suspended `player` (task 264).
    pub fn is_suspended(&self, player: PlayerId) -> bool {
        !self.suspended.is_empty() && self.suspended.contains(&player)
    }

    /// The suspended players, in id order.
    pub fn suspended_players(&self) -> impl Iterator<Item = PlayerId> + '_ {
        self.suspended.iter().copied()
    }

    /// Keeps the upkeep paid for a suspended player's field emitters and producers where it
    /// stood (their `energy` is the tick it is paid until), and the life left to its orbiters
    /// (the tick they decay at): once a tick, that tick moves on with the clock, so nothing is
    /// charged while frozen and nothing paid or launched runs out.
    pub(crate) fn freeze_upkeep(&mut self) {
        if self.suspended.is_empty() {
            return;
        }
        let now = i64::try_from(self.tick).unwrap_or(i64::MAX);
        let paid: Vec<_> = self
            .entities()
            .filter(|e| {
                self.suspended.contains(&e.owner) && e.energy > now && {
                    let et = &self.rules.entity_types[&e.type_id];
                    et.field_emitter.is_some()
                        || et.orbiter.as_ref().is_some_and(|o| o.life_ticks > 0)
                        || et
                            .producer
                            .as_ref()
                            .is_some_and(|p| p.upkeep_resource_id.is_some() && p.upkeep > 0)
                }
            })
            .map(|e| e.id)
            .collect();
        for id in paid {
            let e = self.entities[id.0 as usize].as_mut().expect("paid entity");
            e.energy = e.energy.saturating_add(1);
        }
    }
}
