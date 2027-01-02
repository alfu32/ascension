// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Per-period income rates and exact fractional tick payments.

use crate::{EntityId, PlayerId, World};
use rom_rules::{DefId, ResourceKind};
use std::collections::{BTreeMap, BTreeSet};

/// Current income per configured income period, before and after modifiers and cap.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Income {
    /// Worker output, complete sites' unattended output, and kept-node income.
    pub raw: i64,
    /// Rate after player modifiers and the resource's commerce cap.
    pub effective: i64,
    /// Whether the commerce cap reduces the modified rate.
    pub capped: bool,
    /// Expected trade deliveries per period (caravans, merchants, fleets); not in `effective`,
    /// which is what is paid as gathering income. Deliveries bypass the cap.
    pub trade: i64,
}

/// One contribution to a player's raw rate of one resource.
type Term = ((PlayerId, DefId), i64);

/// Incrementally maintained income rates, slot occupants, gather sites and idle workers.
#[derive(Debug, Default)]
pub(crate) struct EconomyIndex {
    /// Raw rate per player and resource; zero sums are removed.
    pub rates: BTreeMap<(PlayerId, DefId), i128>,
    /// The terms each entity currently contributes to `rates`.
    pub(crate) terms: BTreeMap<EntityId, Vec<Term>>,
    /// Workers holding a slot, per site.
    pub occupants: BTreeMap<EntityId, BTreeSet<EntityId>>,
    /// Entities whose type has a gather-site component.
    pub sites: BTreeSet<EntityId>,
    /// Harvesters with no orders, no slot and no construction left.
    pub idle: BTreeSet<EntityId>,
    /// Entities whose idle status must be re-evaluated before the next idle pass.
    pub dirty: BTreeSet<EntityId>,
}

impl World {
    /// Returns a base resource's current rate, or zero for unknown players/resources. `effective`
    /// and `trade` are what reaches the stock, at the setup's gathering rate (task 159).
    pub fn income(&self, player: PlayerId, resource: DefId) -> Income {
        let mut income = self.modified_income(player, resource, self.raw_rate(player, resource));
        let pace = self.pace();
        income.effective = pace.gathered(income.effective);
        income.trade = pace.gathered(self.trade_income(player, resource));
        income
    }

    fn raw_rate(&self, player: PlayerId, resource: DefId) -> i64 {
        self.economy
            .rates
            .get(&(player, resource))
            .map_or(0, |rate| {
                (*rate).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
            })
    }

    fn income_terms(&self, id: EntityId) -> Vec<Term> {
        let mut terms = Vec::new();
        let Some(entity) = self.entity(id) else {
            return terms;
        };
        if entity.neutralised || entity.assimilation_until.is_some() {
            return terms;
        }
        let et = &self.rules.entity_types[&entity.type_id];
        if let Some(body) = self
            .space
            .markers
            .iter()
            .find_map(|(body, marker)| (*marker == id).then_some(*body))
            && let Some(player) = self.space.claims.get(&body)
            && let Some(node) = &et.node
        {
            terms.push(((*player, node.resource_id), node.income));
        }
        if entity.build_progress.is_none() && et.keeper.is_some() {
            for node in self.kept_nodes(id) {
                if let Some(node) = &self.rules.entity_types[&node.type_id].node {
                    terms.push(((entity.owner, node.resource_id), node.income));
                }
            }
        }
        if entity.build_progress.is_none()
            && let Some(site) = &et.gather_site
            && site.self_income != 0
        {
            terms.push(((entity.owner, site.resource_id), site.self_income));
            // A site in an automated colony's area adds the colony's share of its income.
            terms.extend(self.colony_share(id));
        }
        if entity.build_progress.is_none()
            && let Some(colony) = &et.colony
            && colony.income != 0
        {
            terms.push(((entity.owner, colony.resource_id), colony.income));
        }
        if let Some(site) = entity.work_site.and_then(|id| self.entity(id))
            && site.owner == entity.owner
            && site.build_progress.is_none()
            && !site.neutralised
            && site.assimilation_until.is_none()
            && let Some(gather) = &self.rules.entity_types[&site.type_id].gather_site
            && let Some(harvester) = et
                .harvester
                .iter()
                .find(|h| h.resource_id == gather.resource_id)
            && harvester.amount != 0
        {
            terms.push(((entity.owner, gather.resource_id), harvester.amount));
        }
        terms
    }

    /// Replaces an entity's recorded income terms with ones computed from its current state.
    pub(crate) fn refresh_income(&mut self, id: EntityId) {
        let new = self.income_terms(id);
        let index = &mut self.economy;
        let old = index.terms.remove(&id).into_iter().flatten();
        let changes = old
            .map(|(key, amount)| (key, -i128::from(amount)))
            .chain(new.iter().map(|(key, amount)| (*key, i128::from(*amount))));
        for (key, change) in changes {
            let rate = index.rates.entry(key).or_default();
            *rate += change;
            if *rate == 0 {
                index.rates.remove(&key);
            }
        }
        if !new.is_empty() {
            index.terms.insert(id, new);
        }
    }

    /// Refreshes a site and every worker holding one of its slots.
    pub(crate) fn refresh_site(&mut self, site: EntityId) {
        self.refresh_income(site);
        let workers: Vec<_> = self
            .economy
            .occupants
            .get(&site)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        for worker in workers {
            self.refresh_income(worker);
        }
        // The sites of a colony earn its share only while it stands.
        self.refresh_colony_sites(site);
    }

    /// Sets a worker's slot, keeping occupants, income and idle status current.
    pub(crate) fn set_work_site(&mut self, worker: EntityId, site: Option<EntityId>) {
        let entity = self.entities[worker.0 as usize].as_mut().expect("worker");
        let old = std::mem::replace(&mut entity.work_site, site);
        if old == site {
            return;
        }
        if let Some(old) = old
            && let Some(set) = self.economy.occupants.get_mut(&old)
        {
            set.remove(&worker);
            if set.is_empty() {
                self.economy.occupants.remove(&old);
            }
        }
        if let Some(site) = site {
            self.economy
                .occupants
                .entry(site)
                .or_default()
                .insert(worker);
        }
        self.refresh_income(worker);
        self.economy.dirty.insert(worker);
    }

    /// `raw` of a base resource after the player's `income.*` modifiers, before any cap.
    pub(crate) fn stat_modified(&self, player: PlayerId, resource: DefId, raw: i64) -> i64 {
        let Some(owner) = self.players.get(&player) else {
            return raw;
        };
        let sources = owner.active_sources();
        // Communication satellites up count (task 215), and timed effects (task 221).
        let up = self.in_force_sources(player, None);
        self.rules
            .key(resource)
            .strip_prefix("res.")
            .map(|suffix| format!("income.{suffix}"))
            .filter(|stat| self.rules.stats.contains_key(stat))
            .map_or(raw, |stat| {
                self.rules.player_stat_stacked(&stat, raw, &sources, &up)
            })
    }

    fn modified_income(&self, player: PlayerId, resource: DefId, raw: i64) -> Income {
        if !self.players.contains_key(&player) {
            return Income::default();
        }
        let Some(resource_row) = self
            .rules
            .resources
            .get(&resource)
            .filter(|r| r.kind == ResourceKind::Base)
        else {
            return Income::default();
        };
        let modified = self.stat_modified(player, resource, raw);
        let effective = if resource_row.rate_capped {
            let base = self
                .rules
                .constant("player.commerce_cap.base")
                .expect("validated commerce cap");
            modified.min(self.player_stat_up(player, "commerce_cap", base))
        } else {
            modified
        };
        Income {
            raw,
            effective,
            capped: effective < modified,
            trade: 0,
        }
    }

    pub(crate) fn pay_income(&mut self) {
        let period = self
            .rules
            .constant("economy.income_period_ticks")
            .expect("validated income period");
        // No income reaches a suspended player (task 264).
        let players: Vec<_> = self
            .players
            .keys()
            .copied()
            .filter(|p| !self.is_suspended(*p))
            .collect();
        let resources: Vec<_> = self
            .rules
            .resources
            .values()
            .filter(|r| r.kind == ResourceKind::Base)
            .map(|r| r.id)
            .collect();
        for player in players {
            for resource in &resources {
                let raw = self.raw_rate(player, *resource);
                let rate = self.modified_income(player, *resource, raw).effective;
                if rate == 0 {
                    continue;
                }
                let remainder = self
                    .income_remainders
                    .entry((player, *resource))
                    .or_default();
                let accumulated = i128::from(rate) + i128::from(*remainder);
                let payment = (accumulated / i128::from(period)) as i64;
                *remainder = (accumulated % i128::from(period)) as i64;
                if payment != 0 {
                    let paid = self.credit_gathered(player, *resource, payment);
                    self.count_gathered(player, *resource, paid);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Command, EntityId, MapGrid, Player, PlayerId, Pos, World};
    use rom_rules::{DefId, Rules, build_rules_db};
    const PINNED_GEOMETRY: &str = "UPDATE et_territory SET border_radius=24000, economic_radius=20000 WHERE is_city=1; UPDATE game_constant SET value=24000 WHERE key='city.spacing'; UPDATE game_constant SET value=0 WHERE key IN ('city.radius_per_building','city.radius_from_buildings_max');";
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::Arc,
    };

    /// The full per-tick recount the incremental index replaces.
    fn recount(w: &World) -> BTreeMap<(PlayerId, DefId), i128> {
        let mut rates: BTreeMap<(PlayerId, DefId), i128> = BTreeMap::new();
        for entity in w.entities() {
            let et = &w.rules.entity_types[&entity.type_id];
            if let Some(keeper) = entity.container_id.and_then(|id| w.entity(id))
                && w.rules.entity_types[&keeper.type_id].keeper.is_some()
                && keeper.build_progress.is_none()
                && let Some(node) = &et.node
            {
                *rates.entry((keeper.owner, node.resource_id)).or_default() +=
                    i128::from(node.income);
            }
            if entity.build_progress.is_none()
                && let Some(site) = &et.gather_site
            {
                *rates.entry((entity.owner, site.resource_id)).or_default() +=
                    i128::from(site.self_income);
            }
            if let Some(site) = entity.work_site.and_then(|id| w.entity(id))
                && site.owner == entity.owner
                && site.build_progress.is_none()
                && let Some(gather) = &w.rules.entity_types[&site.type_id].gather_site
                && let Some(harvester) = et
                    .harvester
                    .iter()
                    .find(|h| h.resource_id == gather.resource_id)
            {
                *rates.entry((entity.owner, gather.resource_id)).or_default() +=
                    i128::from(harvester.amount);
            }
        }
        rates.retain(|_, rate| *rate != 0);
        rates
    }

    fn check(w: &World) {
        assert_eq!(w.economy.rates, recount(w), "tick {}", w.tick);
        let mut occupants: BTreeMap<EntityId, BTreeSet<EntityId>> = BTreeMap::new();
        for entity in w.entities() {
            if let Some(site) = entity.work_site {
                occupants.entry(site).or_default().insert(entity.id);
            }
        }
        assert_eq!(w.economy.occupants, occupants, "tick {}", w.tick);
        let pending: BTreeSet<_> = w.pending.iter().map(|(o, _)| o.executor).collect();
        for entity in w.entities() {
            if w.economy.dirty.contains(&entity.id) {
                continue;
            }
            let capable = entity.orders.is_empty()
                && !pending.contains(&entity.id)
                && entity.work_site.is_none()
                && entity.build_progress.is_none()
                && !w.rules.entity_types[&entity.type_id].harvester.is_empty();
            assert_eq!(
                w.economy.idle.contains(&entity.id),
                capable,
                "tick {} entity {:?}",
                w.tick,
                entity.id
            );
        }
        let sites: BTreeSet<_> = w
            .entities()
            .filter(|e| w.rules.entity_types[&e.type_id].gather_site.is_some())
            .map(|e| e.id)
            .collect();
        assert_eq!(w.economy.sites, sites);
    }

    #[test]
    fn incremental_economy_matches_full_recount() {
        let conn = build_rules_db(
            include_str!("../../../db/schema.sql"),
            include_str!("../../../db/seed.sql"),
        )
        .unwrap();
        // This test asserts the geometry of the original tuning; pin it here.
        conn.execute_batch(PINNED_GEOMETRY).unwrap();
        conn.execute_batch(
            "INSERT INTO et_gather_site(entity_type_id,resource_id,self_income)
               SELECT s.id,r.id,13 FROM def s,def r WHERE s.key='bld.library' AND r.key='res.food';
             INSERT INTO tech_effect(tech_id,effect,from_def_id,target_def_id)
               SELECT t.id,'upgrade_type',f.id,x.id FROM def t,def f,def x
               WHERE t.key='tech.age.classical' AND f.key='unit.citizen' AND x.key='unit.spearman';
             UPDATE tech SET research_ticks=50 WHERE id=(SELECT id FROM def WHERE key='tech.age.classical');",
        )
        .unwrap();
        conn.execute_batch("DELETE FROM prerequisite WHERE def_id=(SELECT id FROM def WHERE key='tech.age.classical');").unwrap();
        let rules = Arc::new(Rules::load(&conn).unwrap());
        let id = |key: &str| rules.id_of(key).unwrap();
        let player = Player {
            id: PlayerId(1),
            team: 1,
            age: id("age.ancient"),
            faction: id("nation.romans"),
            resources: rules.resources.keys().map(|r| (*r, 100_000)).collect(),
            techs: BTreeMap::new(),
        };
        let map = MapGrid::new(64, 64, vec![id("ter.plain"); 64 * 64]).unwrap();
        let mut w = World::new(rules.clone(), map, 7, vec![player]).unwrap();
        let at = |x, y| Pos {
            x,
            y,
            face: 0,
            ..Pos::default()
        };
        let order = |executor, kind: &str, subject: Option<DefId>, pos: Option<Pos>| Command {
            player: PlayerId(1),
            executor,
            kind: kind.into(),
            subject,
            target_entity: None,
            target_pos: pos,
            queue: false,
            text: None,
            facing: None,
        };
        w.place_for_setup(id("bld.city"), PlayerId(1), at(20_500, 34_500))
            .unwrap();
        let workers: Vec<_> = (0..8)
            .map(|n| {
                w.spawn(id("unit.citizen"), PlayerId(1), at(5000 + n * 3000, 30_000))
                    .unwrap()
            })
            .collect();
        for (n, worker) in workers.iter().take(4).enumerate() {
            let pos = at(10_000 + n as i32 * 8_000, 26_000);
            w.submit(order(*worker, "construct", Some(id("bld.farm")), Some(pos)))
                .unwrap();
        }
        let library = w
            .spawn(id("bld.library"), PlayerId(1), at(50_000, 50_000))
            .unwrap();
        let temple = w
            .spawn(id("bld.temple"), PlayerId(1), at(50_000, 42_000))
            .unwrap();
        let relic = w
            .spawn(id("node.relics"), PlayerId(1), at(48_000, 38_000))
            .unwrap();
        let priest = w
            .spawn(id("unit.priest"), PlayerId(1), at(47_000, 38_000))
            .unwrap();
        let mut carry = order(priest, "carry", None, None);
        carry.target_entity = Some(relic);
        w.submit(carry).unwrap();
        let mut kept = false;
        let mut most_workers = 0;
        for tick in 0..1500 {
            w.step();
            check(&w);
            kept |= w.kept_nodes(temple).next().is_some();
            most_workers = most_workers.max(w.economy.occupants.values().map(BTreeSet::len).sum());
            if tick == 400 {
                let farm = w
                    .entities()
                    .find(|e| e.type_id == id("bld.farm"))
                    .map(|e| e.id)
                    .unwrap();
                w.despawn(farm).unwrap();
                w.despawn(workers[7]).unwrap();
                check(&w);
            }
            if tick == 600 {
                w.submit(order(
                    library,
                    "research",
                    Some(id("tech.age.classical")),
                    None,
                ))
                .unwrap();
            }
            if tick == 900 {
                let mut stop = order(workers[0], "move", None, Some(at(1000, 1000)));
                stop.queue = true;
                let _ = w.submit(stop);
            }
        }
        assert!(kept);
        assert!(most_workers >= 3);
        assert!(w.entities().any(|e| e.type_id == id("unit.spearman")));
        assert!(w.economy.rates.values().any(|rate| *rate == 13));
    }
}
