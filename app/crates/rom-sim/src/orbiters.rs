// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Satellites and probes of a space centre (task 215, `et_orbiter`): bonuses while they are up,
//! the observation satellite's inclined path and its decay, the probe's tour of its star system,
//! and the producer upkeep that powers the space centre while it works.

use crate::{BodyId, Entity, EntityId, Order, PlayerId, Pos, World};
use rom_rules::{BodyKind, DefId, Orbiter, StackedSources};

impl World {
    /// The `et_orbiter` row of a type, if it is a satellite or probe of a space centre.
    pub fn orbiter_of(&self, type_id: DefId) -> Option<&Orbiter> {
        self.rules
            .entity_type(type_id)
            .and_then(|t| t.orbiter.as_ref())
    }

    /// Whether a type flies round its star system from its launch (the probe): it may then
    /// launch and fly in its system's space before the space ages.
    pub(crate) fn explores_system(&self, type_id: DefId) -> bool {
        self.orbiter_of(type_id).is_some_and(|o| o.explores_system)
    }

    /// Whether an orbiter is up for its bonus: in a planet's orbit (`body`'s, when given), or,
    /// for a player stat, also in its system's space.
    fn orbiter_up(&self, e: &Entity, body: Option<BodyId>) -> bool {
        if e.container_id.is_some() || e.build_progress.is_some() {
            return false;
        }
        match self.orbit(e.id) {
            Some(orbit) => body.is_none_or(|b| b == orbit.body),
            None => body.is_none() && self.system_space(e.pos.body).is_some(),
        }
    }

    /// The orbiter types of `player` that are up, each with how many count (at most its
    /// `bonus_cap`): their modifier rows count that many times. With `body`, only those over
    /// that planet (for what stands on it); without, every one up (for the player's stats).
    pub fn orbit_sources(&self, player: PlayerId, body: Option<BodyId>) -> StackedSources {
        let mut out = StackedSources::new();
        for &type_id in &self.rules.orbiters {
            let cap = self.orbiter_of(type_id).map_or(0, |o| o.bonus_cap);
            if cap <= 0 || self.rules.modifiers_from(type_id).is_empty() {
                continue;
            }
            let up = self
                .own_of_type(player, type_id)
                .filter(|e| self.orbiter_up(e, body))
                .count() as i64;
            let counted = up.min(cap);
            if counted > 0 {
                out.insert(type_id, counted as u32);
            }
        }
        out
    }

    /// A player stat of `player` with its orbiters up (task 215) and its timed effects (task 221).
    pub(crate) fn player_stat_up(&self, player: PlayerId, stat: &str, base: i64) -> i64 {
        self.rules.player_stat_stacked(
            stat,
            base,
            &self.active_sources(player),
            &self.in_force_sources(player, None),
        )
    }

    /// Removes the orbiters whose life has run out (their `energy` holds the tick they decay
    /// at), in id order.
    pub(crate) fn decay_orbiters(&mut self) {
        let now = i64::try_from(self.tick).unwrap_or(i64::MAX);
        let mut gone: Vec<EntityId> = self
            .entities_of_types(|t| {
                self.rules
                    .entity_type(t)
                    .and_then(|et| et.orbiter.as_ref())
                    .is_some_and(|o| o.life_ticks > 0)
            })
            .filter(|e| e.energy <= now)
            .map(|e| e.id)
            .collect();
        gone.sort_unstable();
        for id in gone {
            self.despawn(id).expect("decayed orbiter");
        }
    }

    /// The tick an orbiter of `type_id` made now decays at, or `None` if it lasts.
    pub(crate) fn decay_tick(&self, type_id: DefId) -> Option<i64> {
        self.orbiter_of(type_id)
            .filter(|o| o.life_ticks > 0)
            .map(|o| i64::try_from(self.tick).unwrap_or(i64::MAX) + o.life_ticks)
    }

    /// After a launch into the orbit above `pos`: an orbiter with an inclination circles the
    /// planet on its great circle, one that explores flies round its star system and comes
    /// back. True when it was given such a path (it then goes to no rally point).
    pub(crate) fn start_orbiter_path(&mut self, id: EntityId, pos: Pos) -> bool {
        let Some(e) = self.entity(id) else {
            return false;
        };
        let (owner, type_id) = (e.owner, e.type_id);
        let Some(orbiter) = self.orbiter_of(type_id).cloned() else {
            return false;
        };
        if let Some(inclination) = orbiter.inclination_mdeg {
            let Some(goal) = self.inclined_goal(pos, inclination) else {
                return false;
            };
            let mut leg = self.leg(owner, id, "patrol", None, Some(goal));
            leg.home = Some(pos);
            self.legs.push(leg);
            return true;
        }
        if !orbiter.explores_system {
            return false;
        }
        let Some(home) = self.body(pos.body).map(|b| (b.id, b.system)) else {
            return false;
        };
        let Some(mut here) = self.body_position(home.0) else {
            return false;
        };
        let mut left: Vec<(BodyId, Pos)> = self
            .bodies()
            .iter()
            .filter(|b| b.system == home.1 && b.id != home.0 && b.kind != BodyKind::Star)
            .filter_map(|b| Some((b.id, self.body_position(b.id)?)))
            .collect();
        // Nearest first from the planet, then from each body reached; ties by body id.
        let mut tour = Vec::new();
        while let Some(next) = left
            .iter()
            .enumerate()
            .min_by_key(|(_, (body, at))| (here.distance(*at), *body))
            .map(|(i, _)| i)
        {
            let (_, at) = left.remove(next);
            tour.push(at);
            here = at;
        }
        // Legs run from the last pushed: home last, so it is pushed first.
        let mut back = self.leg(owner, id, "orbit", None, Some(pos));
        back.automatic = true;
        self.legs.push(back);
        for at in tour.into_iter().rev() {
            let mut leg = self.leg(owner, id, "move", None, Some(at));
            leg.automatic = true;
            self.legs.push(leg);
        }
        true
    }

    fn leg(
        &mut self,
        player: PlayerId,
        unit: EntityId,
        kind: &str,
        target: Option<EntityId>,
        at: Option<Pos>,
    ) -> Order {
        let mut leg = Order::internal(player, unit, kind, target, at);
        leg.id = crate::OrderId(self.next_order_id);
        leg.issued_tick = self.tick;
        self.next_order_id = self.next_order_id.checked_add(1).expect("order ids");
        leg
    }

    /// Whether `player` knows what the body `body` of a star system is and holds (task 215):
    /// its home planet; a body whose place in its system's space the player or an ally has
    /// explored (a probe flew past it, or any ship); every body for an ascended player.
    pub fn body_found(&self, player: PlayerId, body: BodyId) -> bool {
        if self.is_ascended(player) || self.home_body(player) == Some(body) {
            return true;
        }
        let (Some(info), Some(at)) = (self.body(body), self.body_position(body)) else {
            return false;
        };
        let Some(space) = self.space_of(info.system) else {
            return false;
        };
        let Some(team) = self.players.get(&player).map(|p| p.team) else {
            return false;
        };
        self.players.values().filter(|p| p.team == team).any(|p| {
            self.is_explored_on_body(p.id, space, 0, at.x.div_euclid(1000), at.y.div_euclid(1000))
        })
    }

    /// Pays a producer's upkeep while it works (task 215): true when it is paid beyond this
    /// tick (its `energy` holds the tick it is paid until) or has none; else one period is
    /// paid from its owner's store if there is enough, or its work waits.
    pub(crate) fn power_producer(&mut self, id: EntityId) -> bool {
        let Some(e) = self.entity(id) else {
            return false;
        };
        let Some(producer) = self.rules.entity_types[&e.type_id].producer.as_ref() else {
            return true;
        };
        let Some(resource) = producer.upkeep_resource_id.filter(|_| producer.upkeep > 0) else {
            return true;
        };
        let (upkeep, period) = (producer.upkeep, producer.upkeep_period_ticks.max(2));
        let now = i64::try_from(self.tick).unwrap_or(i64::MAX);
        if e.energy > now {
            return true;
        }
        let owner = e.owner;
        let Some(player) = self.players.get_mut(&owner) else {
            return false;
        };
        let store = player.resources.entry(resource).or_default();
        if *store < upkeep {
            return false;
        }
        *store -= upkeep;
        self.entities[id.0 as usize]
            .as_mut()
            .expect("producer")
            .energy = now.saturating_add(period);
        true
    }
}
