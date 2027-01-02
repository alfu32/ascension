// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Gather-site capacity, worker assignment, and delayed automatic orders.

use crate::construction::footprint;
use crate::{Command, EntityId, Order, OrderStatus, Pos, SimError, World};
use rom_rules::DefId;
use std::collections::{BTreeMap, BTreeSet};

impl World {
    pub(crate) fn gather_slots(&self, type_id: DefId, pos: Pos) -> i64 {
        let Some(site) = &self.rules.entity_types[&type_id].gather_site else {
            return 0;
        };
        let mut nodes = 0_i128;
        if let Some(terrain) = site.needs_node_terrain_id {
            // Node tiles whose centres lie within the radius, across face edges on a sphere.
            let surface = self.surf(pos.body);
            // A node tile under a building (task 172: one standing in a forest) gives nothing
            // while it is built over.
            nodes = surface
                .geo
                .disc(pos, site.node_radius.max(0))
                .flatten()
                .filter(|index| surface.map.terrain[*index] == terrain)
                .filter(|index| !self.built_over(pos.body, *index))
                .count() as i128;
        }
        (i128::from(site.slots_base) + i128::from(site.slots_per_node) * nodes)
            .min(i128::from(site.slots_max)) as i64
    }

    /// Whether a standing building or site other than a minefield covers tile `index` of
    /// `body`.
    fn built_over(&self, body: crate::BodyId, index: usize) -> bool {
        let centre = Pos {
            body,
            ..self.surf(body).geo.index_centre(index)
        };
        let (x, y) = (i64::from(centre.x), i64::from(centre.y));
        self.buildings_overlapping(centre, [x - 500, y - 500, x + 500, y + 500], false)
            .into_iter()
            .filter_map(|id| self.entity(id))
            .any(|e| !self.mine_types.contains(&e.type_id))
    }

    pub(crate) fn validate_harvest(&self, command: &Command) -> Result<(), SimError> {
        let worker = self.entity(command.executor).expect("checked executor");
        let site = command
            .target_entity
            .and_then(|id| self.entity(id))
            .filter(|e| {
                e.owner == command.player
                    && e.build_progress.is_none()
                    && !e.neutralised
                    && e.assimilation_until.is_none()
            })
            .ok_or(SimError::InvalidHarvestTarget)?;
        let resource = self.rules.entity_types[&site.type_id]
            .gather_site
            .as_ref()
            .ok_or(SimError::InvalidHarvestTarget)?
            .resource_id;
        if !self.rules.entity_types[&worker.type_id]
            .harvester
            .iter()
            .any(|h| h.resource_id == resource)
        {
            return Err(SimError::InvalidHarvestTarget);
        }
        Ok(())
    }

    pub(crate) fn advance_harvest(&mut self, worker: EntityId, order: &mut Order) {
        let Some(site) = order.target_entity.and_then(|id| self.entity(id)) else {
            self.set_work_site(worker, None);
            order.status = OrderStatus::Failed("target_gone".into());
            return;
        };
        let site_id = site.id;
        if self.entity(worker).expect("worker").work_site == Some(site_id) {
            return;
        }
        let (at, bounds) = (
            site.pos,
            footprint(
                &self.rules.entity_types[&site.type_id],
                site.pos,
                site.facing,
            ),
        );
        order.progress_ticks = order.progress_ticks.saturating_add(1);
        if !self.approach(worker, order, at, bounds) {
            return;
        }
        let occupied = self
            .economy
            .occupants
            .get(&site_id)
            .map_or(0, BTreeSet::len) as i64;
        if occupied >= self.entity(site_id).expect("site").gather_slots {
            order.status = OrderStatus::Failed("no_slot".into());
            return;
        }
        self.set_work_site(worker, Some(site_id));
    }

    /// The workers inside a gather building, in id order.
    pub fn occupants(&self, building: EntityId) -> Vec<EntityId> {
        self.economy
            .occupants
            .get(&building)
            .map_or_else(Vec::new, |set| set.iter().copied().collect())
    }

    /// Sends every worker out of a building: each leaves its slot and its work order and stands
    /// beside the building again, idle.
    pub(crate) fn release_workers(&mut self, building: EntityId) {
        for worker in self.occupants(building) {
            self.cancel_orders(worker);
        }
    }

    pub(crate) fn interrupt_harvest(&mut self, executor: EntityId) {
        self.set_work_site(executor, None);
        let entity = self.entities[executor.0 as usize]
            .as_mut()
            .expect("executor");
        if entity.orders.front().is_some_and(|o| o.kind == "harvest") {
            entity.orders.pop_front();
            self.stats.orders_cancelled += 1;
            self.economy.dirty.insert(executor);
        }
    }

    pub(crate) fn release_site_workers(&mut self, site: EntityId) {
        let workers: Vec<_> = self
            .economy
            .occupants
            .get(&site)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        for worker in workers {
            self.set_work_site(worker, None);
        }
        // Also fail walking and queued harvests; terminal history is not retained.
        let mut failed = Vec::new();
        for entity in self.entities.iter_mut().flatten() {
            let before = failed.len();
            entity.orders.retain(|o| {
                let remove = o.kind == "harvest" && o.target_entity == Some(site);
                if remove {
                    failed.push(o.clone());
                }
                !remove
            });
            if failed.len() != before {
                self.economy.dirty.insert(entity.id);
            }
        }
        self.pending.retain(|(o, _)| {
            let remove = o.kind == "harvest" && o.target_entity == Some(site);
            if remove {
                failed.push(o.clone());
            }
            !remove
        });
        failed.sort_unstable_by_key(|o| o.id);
        for mut order in failed {
            order.status = OrderStatus::Failed("target_gone".into());
            self.finish_order(&order);
        }
    }

    fn idle_capable(&self, id: EntityId, pending: &BTreeSet<EntityId>) -> bool {
        self.entity(id).is_some_and(|e| {
            e.orders.is_empty()
                && e.work_site.is_none()
                && e.container_id.is_none()
                && e.build_progress.is_none()
                && !pending.contains(&id)
                && {
                    let et = &self.rules.entity_types[&e.type_id];
                    !et.harvester.is_empty() || (et.builder.is_some() && et.movement.is_some())
                }
        })
    }

    /// The own building an idle builder goes to (task 140): the nearest unfinished site, else
    /// the nearest damaged building, within `citizen.auto_build_radius` of where it stands, on
    /// its body and over ground it can cross; ties go to the lower id.
    fn auto_build_target(&self, id: EntityId) -> Option<EntityId> {
        let worker = self.entity(id)?;
        self.rules.entity_types[&worker.type_id].builder.as_ref()?;
        let radius = self
            .rules
            .constant("citizen.auto_build_radius")
            .expect("validated radius");
        let geo = self.geo(worker.pos.body);
        let owner = worker.owner;
        let nearest = |candidates: &mut dyn Iterator<Item = &crate::Entity>| {
            candidates
                .filter(|b| {
                    b.pos.body == worker.pos.body
                        && b.hp > 0
                        && !b.neutralised
                        && b.assimilation_until.is_none()
                        && !self.airborne(b.id)
                        && geo.within(worker.pos, b.pos, radius)
                        && self.reachable_for(owner, worker.type_id, worker.pos, b.pos)
                            == Some(true)
                })
                .map(|b| (geo.rank_distance(worker.pos, b.pos), b.id))
                .min()
                .map(|(_, b)| b)
        };
        let types = |sites: bool| -> Vec<DefId> {
            if sites {
                self.types
                    .sites
                    .range((owner, DefId(0))..=(owner, DefId(u32::MAX)))
                    .map(|((_, t), _)| *t)
                    .collect()
            } else {
                self.types
                    .of(owner)
                    .map(|(t, _)| t)
                    .filter(|t| {
                        self.rules.entity_types[t].class == rom_rules::EntityClass::Building
                    })
                    .collect()
            }
        };
        let site = nearest(
            &mut types(true)
                .into_iter()
                .flat_map(|t| self.own_of_type(owner, t))
                .filter(|b| b.build_progress.is_some()),
        );
        site.or_else(|| {
            nearest(
                &mut types(false)
                    .into_iter()
                    .flat_map(|t| self.own_of_type(owner, t))
                    .filter(|b| b.build_progress.is_none() && b.hp < b.max_hp),
            )
        })
    }

    /// Claims per gather site: slot holders plus executors of live or pending harvest orders.
    fn harvest_claims(&self) -> BTreeMap<EntityId, BTreeSet<EntityId>> {
        let mut claims: BTreeMap<EntityId, BTreeSet<EntityId>> = BTreeMap::new();
        for (site, workers) in &self.economy.occupants {
            claims.entry(*site).or_default().extend(workers);
        }
        for order in self.all_orders() {
            if order.kind == "harvest"
                && let Some(site) = order.target_entity
            {
                claims.entry(site).or_default().insert(order.executor);
            }
        }
        claims
    }

    pub(crate) fn find_idle_work(&mut self) {
        let delay = self
            .rules
            .constant("citizen.auto_work_delay_ticks")
            .expect("validated delay") as u64;
        if !self.economy.dirty.is_empty() {
            let pending: BTreeSet<_> = self.pending.iter().map(|(o, _)| o.executor).collect();
            for id in std::mem::take(&mut self.economy.dirty) {
                if self.idle_capable(id, &pending) {
                    self.economy.idle.insert(id);
                } else {
                    self.economy.idle.remove(&id);
                    if let Some(entity) = self
                        .entities
                        .get_mut(id.0 as usize)
                        .and_then(Option::as_mut)
                    {
                        entity.idle_ticks = 0;
                    }
                }
            }
        }
        let build_delay = self
            .rules
            .constant("citizen.auto_build_delay_ticks")
            .expect("validated delay")
            .max(1) as u64;
        let mut claims: Option<BTreeMap<EntityId, BTreeSet<EntityId>>> = None;
        let idle: Vec<_> = self.economy.idle.iter().copied().collect();
        for id in idle {
            // A suspended player's workers stand (task 264).
            if self.is_suspended(
                self.entities[id.0 as usize]
                    .as_ref()
                    .expect("idle worker")
                    .owner,
            ) {
                continue;
            }
            let worker = self.entities[id.0 as usize].as_mut().expect("idle worker");
            worker.idle_ticks += 1;
            let (owner, ticks) = (worker.owner, worker.idle_ticks);
            // A builder never stands idle while own building work is left nearby (task 140).
            if ticks % build_delay == 0
                && let Some(site) = self.auto_build_target(id)
                && self
                    .submit(Command {
                        player: owner,
                        executor: id,
                        kind: "repair".into(),
                        subject: None,
                        target_entity: Some(site),
                        target_pos: None,
                        queue: false,
                        text: None,
                        facing: None,
                    })
                    .is_ok()
            {
                continue;
            }
            if ticks < delay {
                continue;
            }
            self.entities[id.0 as usize]
                .as_mut()
                .expect("idle worker")
                .idle_ticks = 0;
            let worker = self.entity(id).expect("worker");
            let harvester = &self.rules.entity_types[&worker.type_id].harvester;
            if harvester.is_empty() {
                continue;
            }
            let candidates: Vec<_> = self
                .economy
                .sites
                .iter()
                .filter_map(|site| self.entity(*site))
                .filter(|site| {
                    site.owner == worker.owner
                        && site.pos.body == worker.pos.body
                        && site.build_progress.is_none()
                        && !site.neutralised
                        && site.assimilation_until.is_none()
                        // Nobody goes to work in a city that has been struck down.
                        && site
                            .city_id
                            .and_then(|c| self.entity(c))
                            .is_none_or(|c| !c.neutralised)
                        && site.gather_slots > 0
                        && self.rules.entity_types[&site.type_id]
                            .gather_site
                            .as_ref()
                            .is_some_and(|s| {
                                harvester.iter().any(|h| h.resource_id == s.resource_id)
                            })
                })
                .map(|site| {
                    (
                        self.geo(worker.pos.body)
                            .rank_distance(worker.pos, site.pos),
                        site.id,
                        site.gather_slots,
                    )
                })
                .collect();
            if candidates.is_empty() {
                continue;
            }
            let claims = claims.get_or_insert_with(|| self.harvest_claims());
            let target = candidates
                .into_iter()
                .filter(|(_, site, slots)| {
                    *slots > claims.get(site).map_or(0, |ids| ids.len() as i64)
                })
                .min_by_key(|(distance, site, _)| (*distance, *site))
                .map(|(_, site, _)| site);
            if let Some(site) = target {
                let command = Command {
                    player: worker.owner,
                    executor: id,
                    kind: "harvest".into(),
                    subject: None,
                    target_entity: Some(site),
                    target_pos: None,
                    queue: false,
                    text: None,
                    facing: None,
                };
                if self.submit(command).is_ok() {
                    claims.entry(site).or_default().insert(id);
                }
            }
        }
    }
}
