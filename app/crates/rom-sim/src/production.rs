// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Shared queue scheduling and population-gated unit completion.

use crate::{EntityId, Order, OrderStatus, Pos, World, movement::Walk};
use std::collections::VecDeque;

/// How far from a producer's footprint, in milli-tiles, a new unit may appear.
const SPAWN_REACH: i64 = 10_000;

impl World {
    pub(crate) fn advance_executor(&mut self, id: EntityId) {
        let e = self.entity(id).expect("executor");
        // A suspended player's queues and sites wait where they stand (task 264).
        if e.orders.is_empty()
            || e.neutralised
            || self.player_status(e.owner) == Some(crate::PlayerStatus::Defeated)
            || self.is_suspended(e.owner)
        {
            return;
        }
        self.run_orders(id);
        // A freighter's next leg runs before its route resumes.
        for leg in std::mem::take(&mut self.legs) {
            self.entities[id.0 as usize]
                .as_mut()
                .expect("executor")
                .orders
                .push_front(leg);
        }
        if self.entities[id.0 as usize]
            .as_ref()
            .expect("executor")
            .orders
            .is_empty()
        {
            self.economy.dirty.insert(id);
        }
    }

    fn run_orders(&mut self, id: EntityId) {
        let mut worked = false;
        while let Some(mut order) = self.entities[id.0 as usize]
            .as_mut()
            .expect("executor")
            .orders
            .pop_front()
        {
            if order.kind != "carry" {
                order.status = OrderStatus::Active;
            }
            match order.kind.as_str() {
                "train" | "research" => {
                    self.entities[id.0 as usize]
                        .as_mut()
                        .expect("executor")
                        .orders
                        .push_front(order);
                    if !worked {
                        self.advance_producer(id);
                    }
                    break;
                }
                "stop" => {
                    self.cancel_orders(id);
                    order.status = OrderStatus::Done;
                }
                "release" => {
                    self.release_workers(id);
                    order.status = OrderStatus::Done;
                }
                // The unit leaves after this tick's movement; nothing behind it runs.
                "disband" => {
                    self.disbanded.push(id);
                    order.status = OrderStatus::Done;
                    self.finish_order(&order);
                    break;
                }
                "move" if order.target_pos.is_none() => {
                    order.status = OrderStatus::Failed("unsupported".into());
                }
                "move" | "construct" | "repair" | "harvest" | "attack" | "attack_move" | "heal"
                | "orbit" | "travel" | "launch" | "carry" | "trade" | "enter" | "land" | "lift"
                | "unload" | "explore" | "patrol" | "guard" | "attack_ground" | "jump" | "drop"
                | "go_through" => {
                    if worked {
                        self.entities[id.0 as usize]
                            .as_mut()
                            .expect("executor")
                            .orders
                            .push_front(order);
                        break;
                    }
                    worked = true;
                    // A landed aircraft or craft takes off before it flies anywhere or fights
                    // (tasks 123, 213).
                    if self.takes_off_before(id, &order.kind) && self.take_off_step(id) {
                        self.entities[id.0 as usize]
                            .as_mut()
                            .expect("executor")
                            .orders
                            .push_front(order);
                        break;
                    }
                    // Within the orbit of a planet a ship moves, attacks and patrols in orbit.
                    if matches!(
                        order.kind.as_str(),
                        "move" | "travel" | "attack_move" | "explore" | "patrol" | "guard"
                    ) && !self.orbit_order(id, &order)
                    {
                        self.leave_orbit(id);
                    }
                    if matches!(order.kind.as_str(), "enter" | "land" | "lift" | "unload") {
                        self.advance_transport(id, &mut order);
                    } else if matches!(order.kind.as_str(), "jump" | "drop") {
                        self.advance_leap_order(id, &mut order);
                    } else if order.kind == "launch" {
                        self.advance_launch(id, &mut order);
                    } else if order.kind == "carry" {
                        self.advance_carry(id, &mut order);
                    } else if order.kind == "trade" {
                        self.advance_trade(id, &mut order);
                    } else if order.kind == crate::GO_THROUGH {
                        self.advance_go_through(id, &mut order);
                    } else if order.kind == "orbit" {
                        self.advance_orbit(id, &mut order);
                    } else if order.kind == "travel" {
                        self.advance_travel(id, &mut order);
                    } else if matches!(order.kind.as_str(), "attack" | "attack_move" | "patrol") {
                        self.advance_combat(id, &mut order);
                    } else if order.kind == "attack_ground" {
                        self.advance_attack_ground(id, &mut order);
                    } else if order.kind == "explore" {
                        self.advance_explore(id, &mut order);
                    } else if order.kind == "guard" {
                        self.advance_guard(id, &mut order);
                    } else if order.kind == "heal" {
                        self.advance_heal(id, &mut order);
                    } else if order.kind == "move" && self.orbit_order(id, &order) {
                        order.progress_ticks += 1;
                        if self.orbit_move(id, order.target_pos.expect("orbit point")) {
                            order.status = OrderStatus::Done;
                        }
                    } else if order.kind == "move" {
                        order.progress_ticks += 1;
                        let goal = order.target_pos.expect("point movement");
                        let spread = !order.automatic;
                        if self.walk(id, &mut order, goal, None, spread) == Walk::Arrived {
                            order.status = OrderStatus::Done;
                        }
                    } else if order.kind == "harvest" {
                        self.advance_harvest(id, &mut order);
                    } else {
                        self.advance_construction(id, &mut order);
                    }
                }
                _ => order.status = OrderStatus::Failed("unsupported".into()),
            }
            if !self.finish_order(&order) {
                self.entities[id.0 as usize]
                    .as_mut()
                    .expect("executor")
                    .orders
                    .push_front(order);
                break;
            }
        }
    }

    fn advance_producer(&mut self, id: EntityId) {
        let executor = self.entity(id).expect("executor");
        if executor.build_progress.is_some() || executor.assimilation_until.is_some() {
            return;
        }
        let type_id = executor.type_id;
        // A producer with an upkeep works only while it is paid (task 215).
        if !self.power_producer(id) {
            return;
        }
        let parallel = self.rules.entity_types[&type_id]
            .producer
            .as_ref()
            .map_or(0, |p| p.parallel.max(0));
        let mut remaining = VecDeque::new();
        for _ in 0..parallel {
            let Some(mut order) = self.entities[id.0 as usize]
                .as_mut()
                .expect("executor")
                .orders
                .pop_front()
            else {
                break;
            };
            if !matches!(order.kind.as_str(), "train" | "research") {
                self.entities[id.0 as usize]
                    .as_mut()
                    .expect("executor")
                    .orders
                    .push_front(order);
                break;
            }
            order.status = OrderStatus::Active;
            let subject = order.subject.expect("production subject");
            let research = order.kind == "research";
            let total = *order
                .total_ticks
                .get_or_insert_with(|| self.production_duration(id, subject, research));
            order.progress_ticks = order.progress_ticks.saturating_add(1).min(total);
            if order.progress_ticks >= total {
                if research {
                    self.complete_research(order.player, subject);
                    order.status = OrderStatus::Done;
                    if let Some(t) = self.tally_mut(order.player) {
                        t.techs_researched += 1;
                    }
                } else {
                    self.complete_training(id, &mut order);
                    if order.status == OrderStatus::Done
                        && let Some(t) = self.tally_mut(order.player)
                    {
                        t.units_trained += 1;
                    }
                }
            }
            if !self.finish_order(&order) {
                remaining.push_back(order);
            }
        }
        remaining.append(
            &mut self.entities[id.0 as usize]
                .as_mut()
                .expect("executor")
                .orders,
        );
        self.entities[id.0 as usize]
            .as_mut()
            .expect("executor")
            .orders = remaining;
    }

    fn complete_training(&mut self, producer: EntityId, order: &mut Order) {
        let subject = order.subject.expect("train subject");
        if self.population_used(order.player) + self.rules.entity_types[&subject].pop_cost
            > self.population_cap(order.player)
        {
            order.status = OrderStatus::Blocked("pop_cap".into());
            return;
        }
        let entity = self.entity(producer).expect("producer");
        let et = &self.rules.entity_types[&entity.type_id];
        let (w, h) = crate::construction::turned_footprint(et, entity.facing);
        let (across, down) = (w * 500 + 1, h * 500 + 1);
        let bounds = crate::construction::footprint(et, entity.pos, entity.facing);
        // The gate side first: just outside the footprint's right, left, bottom or top edge;
        // on a sphere the first of these always exists, across a face edge if need be.
        let geo = self.geo(entity.pos.body);
        let front = [(across, 0), (-across, 0), (0, down), (0, -down)]
            .into_iter()
            .map(|(dx, dy)| geo.offset(entity.pos, dx, dy).0)
            .find(|p| geo.contains(*p))
            .unwrap_or_else(|| {
                let (width, height) = geo.face_size();
                let clamp = |v: i64, size: i32| v.clamp(0, i64::from(size) * 1000 - 1) as i32;
                Pos {
                    x: clamp(i64::from(entity.pos.x) + across, width),
                    y: clamp(i64::from(entity.pos.y), height),
                    ..entity.pos
                }
            });
        // A mover appears on the free tile its movement class can use nearest to the gate,
        // around the whole footprint (water for ships), never stuck inside or on land.
        let class = self.rules.entity_types[&subject]
            .movement
            .as_ref()
            .map(|m| m.movement_class_id);
        let beside = class
            .and_then(|class| self.free_tile_beside(class, entity.pos, bounds, front, SPAWN_REACH));
        // A craft that cannot stand beside the building but can stand in space lifts off.
        let launch = beside.is_none()
            && !self.systems().is_empty()
            && !self.can_stand(subject, entity.pos)
            && self
                .body_position(entity.pos.body)
                .is_some_and(|space_pos| self.can_stand(subject, space_pos));
        // A craft that lives in space on a map without systems has nowhere to launch to: it
        // appears at the gate, as in single-surface test worlds.
        let space_craft = class.is_some_and(|class| {
            self.rules
                .movement_class_terrain
                .get(&class)
                .into_iter()
                .flatten()
                .any(|r| {
                    r.speed_pct > 0
                        && self.rules.terrains[&r.terrain_id].layer == rom_rules::Layer::Space
                })
        });
        let legacy_gate = space_craft && beside.is_none() && self.systems().is_empty();
        if class.is_some() && beside.is_none() && !launch && !legacy_gate {
            order.status = OrderStatus::Blocked("no_spawn_tile".into());
            return;
        }
        let pos = beside.unwrap_or(front);
        if launch && !self.may_launch(order.player, subject) {
            order.status = OrderStatus::Blocked("space_age".into());
            return;
        }
        // An aircraft comes out of a building landed beside it (task 123).
        let landed = (!launch)
            .then(|| self.landed_spawn_spot(producer, subject, pos))
            .flatten();
        let pos = landed.unwrap_or(pos);
        order.status = match self.spawn(subject, order.player, pos) {
            Ok(ship) => {
                if landed.is_some() {
                    self.flight.insert(ship, 0);
                }
                if launch
                    && self
                        .submit(crate::Command {
                            player: order.player,
                            executor: ship,
                            kind: "launch".into(),
                            subject: None,
                            target_entity: Some(producer),
                            target_pos: None,
                            queue: false,
                            text: None,
                            facing: None,
                        })
                        .is_err()
                {
                    self.despawn(ship).expect("new ship");
                    OrderStatus::Blocked("launch_site".into())
                } else {
                    if !launch {
                        self.send_to_rally(producer, ship);
                    }
                    OrderStatus::Done
                }
            }
            Err(crate::SimError::CannotEnterSpace) => OrderStatus::Blocked("space_age".into()),
            Err(_) => OrderStatus::Failed("spawn_failed".into()),
        };
    }

    pub(crate) fn finish_order(&mut self, order: &Order) -> bool {
        match &order.status {
            OrderStatus::Done => self.stats.orders_done += 1,
            OrderStatus::Failed(reason) => {
                self.record_failure(order, &reason.clone());
                self.stats.orders_failed += 1;
                match reason.as_str() {
                    "no_path" => self.stats.orders_no_path += 1,
                    "unsupported" => self.stats.orders_unsupported += 1,
                    "no_slot" => self.stats.orders_no_slot += 1,
                    "target_gone" => self.stats.orders_target_gone += 1,
                    _ => {}
                }
            }
            _ => return false,
        }
        true
    }
}
