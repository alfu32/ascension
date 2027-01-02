// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Carried node custody and city-to-city trade deliveries.
use crate::construction::footprint;
use crate::movement::Walk;
use crate::{Command, Entity, EntityId, Order, OrderStatus, PlayerId, Pos, SimError, World};
use rom_rules::{ClaimMode, DefId, EntityClass, Layer};
use std::collections::{BTreeMap, BTreeSet};

/// How near its city a landed freighter delivers, in milli-tiles (its landing search and a
/// little more).
const DOCK_REACH: i64 = 14_000;

/// A trader's accepted route and current owner-adjusted delivery income.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeRoute {
    /// Unit running the route.
    pub trader: EntityId,
    /// Own city selected at acceptance.
    pub home: EntityId,
    /// Own or allied destination city.
    pub target: EntityId,
    /// Accepted centre-to-centre length in milli-tiles.
    pub length: u64,
    /// Income per arrival at the setup's gathering rate; deliveries bypass the commerce cap.
    pub per_trip_income: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RouteState {
    pub info: TradeRoute,
    pub resource: DefId,
    pub to_target: bool,
    pub started: bool,
}

impl World {
    /// Nodes contained in a carrier or keeper, in node id order.
    pub fn kept_nodes(&self, entity: EntityId) -> impl Iterator<Item = &Entity> {
        self.entities()
            .filter(move |e| e.container_id == Some(entity))
    }

    /// Accepted live and pending routes in trader id order, including reserved slots.
    pub fn trade_routes(&self, player: PlayerId) -> impl Iterator<Item = TradeRoute> {
        let mut routes = BTreeMap::new();
        for order in self.all_orders().filter(|o| o.player == player) {
            if let Some(route) = &order.route {
                let mut info = route.info.clone();
                info.per_trip_income = self.pace().gathered(self.delivery_income(
                    player,
                    route.resource,
                    info.per_trip_income,
                ));
                routes.entry(info.trader).or_insert(info);
            }
        }
        routes.into_values()
    }

    pub(crate) fn validate_carry(&self, c: &Command) -> Result<(), SimError> {
        let unit = self.entity(c.executor).expect("checked executor");
        let node = c
            .target_entity
            .and_then(|id| self.entity(id))
            .filter(|n| n.container_id.is_none() || n.container_id == Some(unit.id))
            .ok_or(SimError::InvalidCarryTarget)?;
        let component = self.rules.entity_types[&node.type_id]
            .node
            .as_ref()
            .filter(|n| n.claim_mode == ClaimMode::Carry)
            .ok_or(SimError::InvalidCarryTarget)?;
        let et = &self.rules.entity_types[&unit.type_id];
        if et.class != EntityClass::Unit
            || !component
                .claim_tag_id
                .is_some_and(|tag| self.rules.has_tag(unit.type_id, tag))
        {
            return Err(SimError::CannotCarry);
        }
        if self.kept_nodes(unit.id).any(|n| n.id != node.id) {
            return Err(SimError::CarrierFull);
        }
        Ok(())
    }

    pub(crate) fn advance_carry(&mut self, unit: EntityId, order: &mut Order) {
        let period = self
            .rules
            .constant("economy.income_period_ticks")
            .expect("period") as u64;
        if matches!(&order.status, OrderStatus::Blocked(reason) if reason == "no keeper")
            && !self.tick.is_multiple_of(period)
        {
            return;
        }
        order.status = OrderStatus::Active;
        order.progress_ticks = order.progress_ticks.saturating_add(1);
        let Some(node) = order.target_entity.and_then(|id| self.entity(id)) else {
            order.status = OrderStatus::Failed("target_gone".into());
            return;
        };
        let node_id = node.id;
        if node.container_id != Some(unit) {
            if node.container_id.is_some() || self.kept_nodes(unit).next().is_some() {
                order.status = OrderStatus::Failed("node_unavailable".into());
                return;
            }
            let at = node.pos;
            if self.walk(unit, order, at, None, false) != Walk::Arrived {
                return;
            }
            self.contain_node(node_id, unit);
            order.movement = None;
            order.target_pos = None;
        }
        let carrier = self.entity(unit).expect("carrier");
        let (pos, owner) = (carrier.pos, carrier.owner);
        let keeper = self
            .entities()
            .filter(|e| {
                e.owner == owner
                    && e.pos.body == pos.body
                    && e.build_progress.is_none()
                    && !e.neutralised
                    && e.assimilation_until.is_none()
                    && self.rules.entity_types[&e.type_id]
                        .keeper
                        .as_ref()
                        .is_some_and(|k| (self.kept_nodes(e.id).count() as i64) < k.capacity)
            })
            .min_by_key(|e| (self.geo(pos.body).rank_distance(pos, e.pos), e.id))
            .map(|e| {
                (
                    e.id,
                    e.pos,
                    footprint(&self.rules.entity_types[&e.type_id], e.pos, e.facing),
                )
            });
        let Some((keeper, at, bounds)) = keeper else {
            order.movement = None;
            order.target_pos = None;
            order.status = OrderStatus::Blocked("no keeper".into());
            return;
        };
        if order.target_pos != Some(at) {
            order.target_pos = Some(at);
            order.movement = None;
        }
        if self.approach(unit, order, at, bounds) {
            self.contain_node(node_id, keeper);
            order.status = OrderStatus::Done;
        }
    }

    fn contain_node(&mut self, node: EntityId, container: EntityId) {
        let e = self.entity(node).expect("node");
        let (old, pos) = (e.container_id, e.pos);
        if old.is_none() {
            let slot = self.slot(pos.body);
            self.surfaces[slot].spatial.remove(node, pos);
        }
        self.entities[node.0 as usize]
            .as_mut()
            .expect("node")
            .container_id = Some(container);
        self.refresh_viewer(node);
        if let Some(old) = old {
            self.refresh_income(old);
        }
        self.refresh_income(container);
    }

    /// Whether entities of this type can keep or carry nodes, so a despawn must drop them.
    pub(crate) fn may_hold_nodes(&self, type_id: DefId) -> bool {
        self.rules.entity_types[&type_id].keeper.is_some()
            || self.rules.entity_types.values().any(|t| {
                t.node.as_ref().is_some_and(|n| {
                    n.claim_mode == ClaimMode::Carry
                        && n.claim_tag_id
                            .is_some_and(|tag| self.rules.has_tag(type_id, tag))
                })
            })
    }

    pub(crate) fn drop_nodes(&mut self, container: EntityId, at: Pos) {
        let nodes: Vec<_> = self.kept_nodes(container).map(|n| n.id).collect();
        for node in nodes {
            let node_type = self.entity(node).expect("node").type_id;
            let claim_tag = self.rules.entity_types[&node_type]
                .node
                .as_ref()
                .and_then(|n| n.claim_tag_id);
            let classes: BTreeSet<_> = self
                .rules
                .entity_types
                .values()
                .filter(|e| claim_tag.is_some_and(|tag| self.rules.has_tag(e.id, tag)))
                .filter_map(|e| e.movement.as_ref().map(|m| m.movement_class_id))
                .collect();
            let surface = self.surf(at.body);
            let occupied: BTreeSet<_> = self
                .entities()
                .filter(|e| e.id != container && e.container_id.is_none() && e.pos.body == at.body)
                .filter_map(|e| surface.geo.pos_index(e.pos))
                .collect();
            let tile = (0..surface.geo.tiles())
                .filter(|i| {
                    let terrain = &self.rules.terrains[&surface.map.terrain[*i]];
                    terrain.layer == Layer::Ground
                        && classes.iter().any(|class| {
                            surface
                                .pathing
                                .passable(*class, surface.geo.tile_at(*i), None)
                        })
                        && surface.pathing.occupancy[*i] == 0
                        && !occupied.contains(i)
                })
                .min_by_key(|i| {
                    (
                        surface.geo.rank_distance(at, surface.geo.index_centre(*i)),
                        *i,
                    )
                });
            let pos = tile.map_or(at, |i| surface.geo.index_centre(i));
            let e = self.entities[node.0 as usize].as_mut().expect("node");
            e.container_id = None;
            e.pos = pos;
            let slot = self.slot(at.body);
            self.surfaces[slot].spatial.insert(node, pos);
            self.refresh_viewer(node);
        }
        self.refresh_income(container);
    }

    fn completed_city(&self, e: &Entity) -> bool {
        self.is_city_type(e.type_id)
            && e.build_progress.is_none()
            && !e.neutralised
            && e.assimilation_until.is_none()
            && e.hp > 0
    }

    /// Where a trader stands for its route: on the ground, or for a space freighter the point of
    /// the planet it has landed on or holds in orbit above.
    fn trade_point(&self, unit: &Entity) -> Option<Pos> {
        if !self.is_spacecraft_type(unit.type_id) || self.is_landed(unit.id) {
            return self.surface(unit.pos.body).map(|_| unit.pos);
        }
        self.orbit(unit.id).map(|orbit| orbit.pos)
    }

    /// The route a `trade` order of `player`'s `trader` to `city` would run, or why `submit`
    /// would refuse it: the same check, without an order (for the interface's target hints).
    pub fn trade_offer(
        &self,
        player: PlayerId,
        trader: EntityId,
        city: EntityId,
    ) -> Result<TradeRoute, SimError> {
        let unit = self
            .entity(trader)
            .ok_or(SimError::UnknownExecutor(trader))?;
        if unit.owner != player {
            return Err(SimError::ForeignOwner(trader));
        }
        let route = self.validate_trade(&Command {
            player,
            executor: trader,
            kind: "trade".into(),
            subject: None,
            target_entity: Some(city),
            target_pos: None,
            queue: false,
            text: None,
            facing: None,
        })?;
        let mut info = route.info;
        info.per_trip_income = self.pace().gathered(self.delivery_income(
            player,
            route.resource,
            info.per_trip_income,
        ));
        Ok(info)
    }

    pub(crate) fn validate_trade(&self, c: &Command) -> Result<RouteState, SimError> {
        let unit = self.entity(c.executor).expect("executor");
        let home = self.trade_home(c.player, unit)?;
        let route = self.route_between(c.player, unit, home, c.target_entity)?;
        let mut running = self.routes_running(c.player);
        running.insert(c.executor);
        if running.len() as i64 > self.caravan_limit(c.player) {
            return Err(SimError::CaravanLimit);
        }
        Ok(route)
    }

    /// The home city a route of `player`'s `unit` would start from: its own completed city
    /// nearest where the trader stands (on its planet, or for a freighter the planet it has landed
    /// on or holds in orbit above), ties to the lower id.
    fn trade_home(&self, player: PlayerId, unit: &Entity) -> Result<EntityId, SimError> {
        let trader = self.rules.entity_types[&unit.type_id]
            .trader
            .as_ref()
            .filter(|t| t.runs_routes)
            .ok_or(SimError::NotATradePartner)?;
        trader.route_resource_id.ok_or(SimError::NotATradePartner)?;
        let here = self.trade_point(unit).ok_or(SimError::NoHomeCity)?;
        self.territory
            .cities
            .iter()
            .filter_map(|id| self.entity(*id))
            .filter(|e| e.owner == player && e.pos.body == here.body && self.completed_city(e))
            .min_by_key(|e| (self.geo(here.body).rank_distance(here, e.pos), e.id))
            .map(|e| e.id)
            .ok_or(SimError::NoHomeCity)
    }

    /// The route `player`'s `unit` would run from `home` to the city `target`, without the
    /// limit on routes.
    fn route_between(
        &self,
        player: PlayerId,
        unit: &Entity,
        home: EntityId,
        target: Option<EntityId>,
    ) -> Result<RouteState, SimError> {
        let trader = self.rules.entity_types[&unit.type_id]
            .trader
            .as_ref()
            .filter(|t| t.runs_routes)
            .ok_or(SimError::NotATradePartner)?;
        let resource = trader.route_resource_id.ok_or(SimError::NotATradePartner)?;
        // A space freighter trades between cities of two planets of one star system.
        let space = self.is_spacecraft_type(unit.type_id);
        let here = self.trade_point(unit).ok_or(SimError::NoHomeCity)?;
        let home = self.entity(home).ok_or(SimError::NoHomeCity)?;
        let target = target
            .and_then(|id| self.entity(id))
            .filter(|e| {
                let placed = if space {
                    e.pos.body != here.body
                        && self.body(e.pos.body).is_some()
                        && self.body(here.body).is_some()
                } else {
                    e.pos.body == here.body
                };
                placed && self.completed_city(e) && !self.enemies(player, e.owner)
            })
            .ok_or(SimError::NotATradePartner)?;
        let systems = self
            .body(home.pos.body)
            .zip(self.body(target.pos.body))
            .map(|(a, b)| (a.system, b.system));
        // Between planets the length is measured in the plane of their star system; between
        // systems it is the whole path, the routes counted at `trade.route_length_mtiles`.
        let length = match systems {
            Some((a, b)) if space && a != b => {
                if !self.rule_enabled(player, crate::RULE_INTERSTELLAR_TRADE) {
                    return Err(SimError::NeedsInterstellarTrade);
                }
                // A star cluster still closed to the player's ships closes its trade too.
                if self.travel_path(player, a, b).is_none()
                    && self.unreachable_reason(player, a, b) == SimError::ClusterClosed
                {
                    return Err(SimError::ClusterClosed);
                }
                self.interstellar_length(player, home.pos.body, target.pos.body)
            }
            _ if space => self
                .body_position(home.pos.body)
                .zip(self.body_position(target.pos.body))
                .and_then(|(a, b)| self.distance(a, b)),
            _ => self.distance(home.pos, target.pos),
        }
        .ok_or(SimError::NotATradePartner)?;
        if home.id == target.id
            || length < self.rules.constant("trade.min_route").expect("minimum") as u64
        {
            return Err(SimError::RouteTooShort);
        }
        let income = scaled_route_income(
            trader.route_income,
            length,
            self.rules.constant("trade.route_unit").expect("route unit"),
        );
        Ok(RouteState {
            info: TradeRoute {
                trader: unit.id,
                home: home.id,
                target: target.id,
                length,
                per_trip_income: income,
            },
            resource,
            to_target: false,
            started: false,
        })
    }

    /// How many trade routes `player` may run (task 223): `player.caravan_limit.per_city` for
    /// each own completed city (automated colonies do not count), then the `caravan_limit`
    /// modifiers (one more per Commerce level).
    pub fn caravan_limit(&self, player: PlayerId) -> i64 {
        let per_city = self
            .rules
            .constant("player.caravan_limit.per_city")
            .expect("validated routes per city");
        let cities = self
            .territory
            .cities
            .iter()
            .filter_map(|id| self.entity(*id))
            .filter(|e| e.owner == player && self.counts_as_city(e.type_id))
            .filter(|e| self.completed_city(e))
            .count() as i64;
        self.rules.player_stat(
            "caravan_limit",
            per_city.saturating_mul(cities),
            &self.active_sources(player),
        )
    }

    /// The traders of `player` with a route running or submitted, in id order.
    fn routes_running(&self, player: PlayerId) -> BTreeSet<EntityId> {
        self.all_orders()
            .filter(|o| o.player == player && o.route.is_some())
            .map(|o| o.executor)
            .collect()
    }

    /// Whether units of this type run trade routes (the trader component, never a key).
    pub fn runs_routes(&self, type_id: DefId) -> bool {
        self.rules.entity_types[&type_id]
            .trader
            .as_ref()
            .is_some_and(|t| t.runs_routes && t.route_resource_id.is_some())
    }

    /// Whether `trader`'s player stopped it (task 223): it takes no automatic route until it
    /// is given one.
    pub fn trade_held(&self, trader: EntityId) -> bool {
        self.trade_held.contains(&trader)
    }

    /// The city an idle `trader`'s automatic route runs to (task 223): of the cities a `trade`
    /// order would accept (completed own or allied cities at least `trade.min_route` from its
    /// home city, the own city nearest the trader; for a freighter on another planet), the
    /// nearest to its home by the route's length that a walker can reach over the ground and
    /// that it has not failed to find a way to within `trade.auto_route_retry_ticks`. Ties go to
    /// the city with the fewest routes running to it, then to the lower id.
    pub fn auto_route_target(&self, trader: EntityId) -> Option<EntityId> {
        let unit = self.entity(trader)?;
        let player = unit.owner;
        let home = self.trade_home(player, unit).ok()?;
        let space = self.is_spacecraft_type(unit.type_id);
        let retry = self
            .rules
            .constant("trade.auto_route_retry_ticks")
            .expect("validated retry") as u64;
        let lately: BTreeSet<EntityId> = self
            .order_failures(player)
            .filter(|f| f.executor == trader && f.kind == "trade" && f.reason == "no_path")
            .filter(|f| f.tick.saturating_add(retry) > self.tick)
            .filter_map(|f| f.target_entity)
            .collect();
        let mut running: BTreeMap<EntityId, usize> = BTreeMap::new();
        for order in self.all_orders() {
            if let Some(route) = &order.route {
                *running.entry(route.info.target).or_default() += 1;
            }
        }
        let reachable =
            |at: Pos| space || self.reachable_for(player, unit.type_id, unit.pos, at) == Some(true);
        let home_pos = self.entity(home)?.pos;
        if !reachable(home_pos) {
            return None;
        }
        self.territory
            .cities
            .iter()
            .filter(|city| **city != home && !lately.contains(city))
            .filter_map(|city| {
                let route = self.route_between(player, unit, home, Some(*city)).ok()?;
                reachable(self.entity(*city)?.pos).then(|| {
                    (
                        route.info.length,
                        running.get(city).copied().unwrap_or(0),
                        *city,
                    )
                })
            })
            .min()
            .map(|(_, _, city)| city)
    }

    /// Whether `trader` would take an automatic route now: a unit that runs routes, idle (no
    /// order, none submitted), standing free (not aboard or inside), not stopped by its player
    /// and not told to hold its ground.
    fn seeks_route(&self, trader: EntityId) -> bool {
        self.entity(trader).is_some_and(|e| {
            self.runs_routes(e.type_id)
                && e.orders.is_empty()
                && e.container_id.is_none()
                && e.build_progress.is_none()
                && e.hp > 0
                && !self.trade_held.contains(&trader)
                && self
                    .rules
                    .stances
                    .get(&e.stance)
                    .is_none_or(|s| s.behavior != "stand_ground")
                && !self.pending.iter().any(|(o, _)| o.executor == trader)
        })
    }

    /// Gives an idle `trader` the nearest available route (task 223), as its player's `trade`
    /// order; whether it took one.
    pub(crate) fn take_auto_route(&mut self, trader: EntityId) -> bool {
        if !self.seeks_route(trader) {
            return false;
        }
        let Some(city) = self.auto_route_target(trader) else {
            return false;
        };
        let owner = self.entity(trader).expect("trader").owner;
        self.submit(Command {
            player: owner,
            executor: trader,
            kind: "trade".into(),
            subject: None,
            target_entity: Some(city),
            target_pos: None,
            queue: false,
            text: None,
            facing: None,
        })
        .is_ok()
    }

    /// Every `trade.auto_route_ticks`, each player's idle traders with room left under the
    /// limit take the nearest available route, in id order (task 223): a trader just trained
    /// whose market or spaceport could not route it at once, one whose route ended (its city
    /// lost, war, the limit lowered) and one that waited for a free slot.
    pub(crate) fn find_trade_routes(&mut self) {
        let period = self
            .rules
            .constant("trade.auto_route_ticks")
            .expect("validated period")
            .max(1) as u64;
        if !self.tick.is_multiple_of(period) {
            return;
        }
        let mut traders: BTreeMap<PlayerId, Vec<EntityId>> = BTreeMap::new();
        for ((player, type_id), ids) in &self.types.by_type {
            // A suspended player's traders take no route (task 264).
            if *player != PlayerId(0) && !self.is_suspended(*player) && self.runs_routes(*type_id) {
                traders
                    .entry(*player)
                    .or_default()
                    .extend(ids.iter().copied());
            }
        }
        for (player, mut ids) in traders {
            ids.sort_unstable();
            let limit = self.caravan_limit(player);
            let mut running = self.routes_running(player).len() as i64;
            for id in ids {
                if running >= limit {
                    break;
                }
                if self.take_auto_route(id) {
                    running += 1;
                }
            }
        }
    }

    /// Whether a route arriving at a city stops there because its player runs more routes than
    /// the limit allows (task 223: a city lost): the newest routes stop first, so a route stops
    /// when at least the limit's count of routes are older.
    fn route_over_limit(&self, order: &Order) -> bool {
        let older: BTreeSet<_> = self
            .all_orders()
            .filter(|o| o.player == order.player && o.route.is_some() && o.id < order.id)
            .map(|o| o.executor)
            .filter(|executor| *executor != order.executor)
            .collect();
        older.len() as i64 >= self.caravan_limit(order.player)
    }

    /// Notes a player's own order to a trader (task 223): `stop` switches its automatic route
    /// off, a `trade` order on again.
    pub(crate) fn note_trader_order(&mut self, order: &Order) {
        let runs = self
            .entity(order.executor)
            .is_some_and(|e| self.runs_routes(e.type_id));
        if !runs {
            return;
        }
        match order.kind.as_str() {
            "stop" => {
                self.trade_held.insert(order.executor);
            }
            "trade" => {
                self.trade_held.remove(&order.executor);
            }
            _ => {}
        }
    }

    /// The length an interstellar trade route counts between the planets `from` and `to`: the
    /// distances flown in each system's plane (planet to route edge, edge to edge, edge to
    /// planet) plus each route's length times `trade.route_length_mtiles`, along the path the
    /// player's ships take.
    pub(crate) fn interstellar_length(
        &self,
        player: PlayerId,
        from: crate::BodyId,
        to: crate::BodyId,
    ) -> Option<u64> {
        let (a, b) = (self.body(from)?.system, self.body(to)?.system);
        let path = self.travel_path(player, a, b)?;
        let per_unit = self
            .rules
            .constant("trade.route_length_mtiles")
            .unwrap_or(0)
            .max(0) as u64;
        let mut length: u64 = 0;
        let mut at = self.body_position(from)?;
        for leg in path.windows(2) {
            let edge = self.system_edge(leg[0], leg[1])?;
            length = length.saturating_add(self.distance(at, edge)?);
            let route = self.routes().iter().find(|r| {
                (r.system_a, r.system_b) == (leg[0], leg[1])
                    || (r.system_a, r.system_b) == (leg[1], leg[0])
            })?;
            length = length.saturating_add((route.length.max(0) as u64).saturating_mul(per_unit));
            at = self.system_edge(leg[1], leg[0])?;
        }
        length.checked_add(self.distance(at, self.body_position(to)?)?)
    }

    pub(crate) fn refresh_trade_income(&mut self, id: EntityId) {
        let Some(trader) = self
            .entity(id)
            .and_then(|e| self.rules.entity_types[&e.type_id].trader.as_ref())
        else {
            return;
        };
        let Some(resource) = trader.route_resource_id else {
            return;
        };
        let amount = trader.route_income;
        let unit = self.rules.constant("trade.route_unit").expect("route unit");
        let orders = self.entities[id.0 as usize]
            .as_mut()
            .expect("trader")
            .orders
            .iter_mut()
            .chain(
                self.pending
                    .iter_mut()
                    .filter(|(o, _)| o.executor == id)
                    .map(|(o, _)| o),
            );
        for order in orders {
            if let Some(route) = &mut order.route {
                route.resource = resource;
                route.info.per_trip_income = scaled_route_income(amount, route.info.length, unit);
            }
        }
    }

    /// Expected trade income of `player` in `resource` per income period: each own trader's
    /// delivery times the deliveries its speed allows per period (`speed * period / tick_rate`
    /// divided by the route length, flight only for freighters), plus the partner share (one
    /// delivery per round trip) of other players' traders running to the player's cities.
    pub fn trade_income(&self, player: PlayerId, resource: DefId) -> i64 {
        let period = self
            .rules
            .constant("economy.income_period_ticks")
            .expect("validated income period");
        let mut total: i128 = 0;
        for e in self
            .entities()
            .chain(self.space.transits.values().map(|t| &t.entity))
        {
            let Some(order) = e.orders.front().filter(|o| o.status == OrderStatus::Active) else {
                continue;
            };
            let Some(route) = &order.route else { continue };
            if route.resource != resource || route.info.length == 0 {
                continue;
            }
            let base = self.rules.entity_types[&e.type_id]
                .movement
                .as_ref()
                .map_or(0, |m| m.speed);
            let speed = i128::from(self.effective_stat(e.id, "speed", base).max(0));
            let pay = i128::from(self.delivery_income(
                order.player,
                resource,
                route.info.per_trip_income,
            ));
            // A walker turns round within reach of the city's edge, so a leg is the route's
            // length less each city's half-extent and reach; a freighter flies the full length.
            let leg = if self.is_spacecraft_type(e.type_id) {
                i128::from(route.info.length)
            } else {
                let reach = self.rules.constant("build.reach").expect("validated reach");
                let half = |id: EntityId| {
                    self.entity(id).map_or(0, |c| {
                        let et = &self.rules.entity_types[&c.type_id];
                        (et.footprint_w + et.footprint_h) * 250
                    })
                };
                let walked = route.info.length as i64
                    - half(route.info.home)
                    - half(route.info.target)
                    - 2 * reach;
                i128::from(walked.max(1000))
            };
            // payment * deliveries per period, deliveries = speed * period / tick_rate / leg
            let per_period = pay * speed * i128::from(period) / (i128::from(self.tick_rate) * leg);
            if order.player == player {
                total += per_period;
            } else if self
                .entity(route.info.target)
                .is_some_and(|t| t.owner == player)
            {
                total += per_period / 2;
            }
        }
        total.clamp(0, i128::from(i64::MAX)) as i64
    }

    fn delivery_income(&self, player: PlayerId, resource: DefId, income: i64) -> i64 {
        let stat = self
            .rules
            .key(resource)
            .strip_prefix("res.")
            .map(|s| format!("income.{s}"));
        stat.filter(|s| self.rules.stats.contains_key(s))
            .map_or(income, |s| self.player_stat_up(player, &s, income))
    }

    /// Pays one delivery of a route to its runner's player and, if another, the partner.
    fn pay_delivery(&mut self, order: &Order, route: &RouteState, partner: PlayerId) {
        let payment =
            self.delivery_income(order.player, route.resource, route.info.per_trip_income);
        // No trade pay reaches a suspended partner (task 264).
        let paid_to: Vec<PlayerId> = [
            Some(order.player),
            (partner != order.player).then_some(partner),
        ]
        .into_iter()
        .flatten()
        .filter(|p| !self.is_suspended(*p))
        .collect();
        for player in paid_to {
            let paid = self.credit_gathered(player, route.resource, payment);
            self.count_gathered(player, route.resource, paid);
        }
        self.stats.trade_trips = self.stats.trade_trips.saturating_add(1);
    }

    /// Queues `kind` in front of a freighter's route: lifting off, flying into orbit above a
    /// point or landing at one. It runs as an ordinary order; the route resumes after it.
    fn trade_leg(&mut self, unit: EntityId, order: &Order, kind: &str, at: Option<Pos>) {
        let mut leg = Order::internal(order.player, unit, kind, None, at);
        leg.id = crate::OrderId(self.next_order_id);
        leg.issued_tick = self.tick;
        self.next_order_id = self.next_order_id.checked_add(1).expect("order ids");
        self.legs.push(leg);
    }

    /// One tick of a space freighter's route: lift off, fly to the planet of the next city (along
    /// the routes to its star system first, if it lies in another), land beside it and deliver,
    /// in turn.
    fn advance_space_trade(&mut self, unit: EntityId, order: &mut Order) {
        let route = order.route.as_ref().expect("accepted trade route").clone();
        let cities = [route.info.home, route.info.target].map(|id| {
            self.entity(id)
                .filter(|e| self.completed_city(e) && !self.enemies(order.player, e.owner))
                .map(|e| (e.owner, e.pos))
        });
        let [Some(home), Some(target)] = cities else {
            order.status = OrderStatus::Failed("city_lost".into());
            return;
        };
        let (partner, at) = if route.to_target { target } else { home };
        order.progress_ticks = order.progress_ticks.saturating_add(1);
        if self.is_landed(unit) {
            let here = self.entity(unit).expect("freighter").pos;
            // A big ship lands with its hull's edge near the city, its centre farther out.
            let reach = DOCK_REACH + self.landing_radius(unit);
            if here.body == at.body && self.geo(at.body).within(here, at, reach) {
                if route.started {
                    self.pay_delivery(order, &route, partner);
                }
                if self.route_over_limit(order) {
                    order.status = OrderStatus::Done;
                    return;
                }
                let route = order.route.as_mut().expect("route");
                route.started = true;
                route.to_target = !route.to_target;
                return;
            }
            self.trade_leg(unit, order, "lift", None);
            return;
        }
        if self.orbit(unit).is_some_and(|o| o.body == at.body) {
            match self.landing_site(unit, at) {
                Some(site) => self.trade_leg(unit, order, "land", Some(site)),
                None => order.status = OrderStatus::Failed("no_landing".into()),
            }
            return;
        }
        let here = self.entity(unit).expect("freighter").pos.body;
        let (Some(origin), Some(there)) = (
            self.system_space(here),
            self.body(at.body).map(|b| b.system),
        ) else {
            order.status = OrderStatus::Failed("no_path".into());
            return;
        };
        if origin != there {
            let owner = self.entity(unit).expect("freighter").owner;
            if self.travel_path(owner, origin, there).is_none() {
                order.status = OrderStatus::Failed("no_path".into());
                return;
            }
            // An enemy inhibitor's field holds freighters like any ship: the travel leg flies
            // out of it first and in again after (task 257). It jumps to the planet if its player has explored that system, to the edge if
            // not (task 111).
            let planet = self.body_position(at.body);
            self.trade_leg(unit, order, "travel", planet);
            return;
        }
        self.trade_leg(unit, order, "orbit", Some(at));
    }

    pub(crate) fn advance_trade(&mut self, unit: EntityId, order: &mut Order) {
        if self.is_spacecraft_type(self.entity(unit).expect("trader").type_id) {
            self.advance_space_trade(unit, order);
            return;
        }
        let route = order.route.as_ref().expect("accepted trade route").clone();
        let (home, target) = (self.entity(route.info.home), self.entity(route.info.target));
        let body = self.entity(unit).expect("trader").pos.body;
        if !home.zip(target).is_some_and(|(a, b)| {
            [a, b].iter().all(|e| {
                self.completed_city(e) && e.pos.body == body && !self.enemies(order.player, e.owner)
            })
        }) {
            order.status = OrderStatus::Failed("city_lost".into());
            return;
        }
        let (home, target) = (home.expect("home"), target.expect("target"));
        let partner = target.owner;
        let destination = if route.to_target { target } else { home };
        let (at, bounds) = (
            destination.pos,
            footprint(
                &self.rules.entity_types[&destination.type_id],
                destination.pos,
                destination.facing,
            ),
        );
        order.progress_ticks = order.progress_ticks.saturating_add(1);
        if !self.approach(unit, order, at, bounds) {
            return;
        }
        if route.started {
            self.pay_delivery(order, &route, partner);
        }
        order.movement = None;
        // Over the limit (a city lost), the newest routes end at the city they reach.
        if self.route_over_limit(order) {
            order.status = OrderStatus::Done;
            return;
        }
        let route = order.route.as_mut().expect("route");
        route.started = true;
        route.to_target = !route.to_target;
    }
}

fn scaled_route_income(amount: i64, length: u64, unit: i64) -> i64 {
    (i128::from(amount) * i128::from(length) / i128::from(unit)).clamp(0, i128::from(i64::MAX))
        as i64
}

#[cfg(test)]
mod tests;
