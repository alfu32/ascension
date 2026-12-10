// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Semantic checks beyond SQLite's structural constraints.

use std::{collections::BTreeMap, fmt};

use crate::{
    ClaimMode, DefId, DefKind, MapStyle, ProductionMode, RegionKind, Rules, StatScope,
    TechEffectKind, TechKind,
};

/// Cube face sizes a habitable planet may have.
pub const PLANET_N_RANGE: std::ops::RangeInclusive<i64> = 64..=512;
/// Largest accepted star map radius, so star map arithmetic stays far from overflow.
pub const MAX_STAR_MAP_RADIUS: i64 = 1_000_000;

/// A semantic rules error with the authoring keys needed to fix it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The violated invariant and the definitions involved.
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Rules {
    /// Reports semantic problems in deterministic table/id order; empty means valid.
    pub fn validate(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        let prerequisites = self
            .prerequisites
            .iter()
            .map(|(&id, rows)| (id, rows.iter().map(|row| row.requires_def_id).collect()))
            .collect();
        self.cycles("prerequisite cycle", &prerequisites, &mut problems);
        let upgrades = self
            .entity_types
            .iter()
            .map(|(&id, row)| (id, row.upgrades_from_id.into_iter().collect()))
            .collect();
        self.cycles("upgrade chain cycle", &upgrades, &mut problems);

        for row in self.production.values().flatten() {
            let expected = match row.mode {
                ProductionMode::Research => DefKind::Tech,
                ProductionMode::Train | ProductionMode::Construct | ProductionMode::Morph => {
                    DefKind::EntityType
                }
            };
            let producer = self.entity_types.get(&row.producer_type_id);
            let component_present = match row.mode {
                ProductionMode::Train | ProductionMode::Research => {
                    producer.is_some_and(|row| row.producer.is_some())
                }
                ProductionMode::Construct => producer.is_some_and(|row| row.builder.is_some()),
                ProductionMode::Morph => producer.is_some(),
            };
            if self.kind(row.product_def_id) != Some(expected) || !component_present {
                problems.push(Problem {
                    message: format!(
                        "production {:?}: {} -> {} has wrong product kind or missing producer component",
                        row.mode,
                        self.label(row.producer_type_id),
                        self.label(row.product_def_id),
                    ),
                });
            }
        }
        for row in self.modifiers.values().flatten() {
            // A player stat may name one technology (task 215: the research time of one research).
            let one_tech = row.target_tag_id.is_none()
                && row
                    .target_def_id
                    .is_some_and(|id| self.kind(id) == Some(DefKind::Tech));
            if self
                .stats
                .get(&row.stat_key)
                .is_some_and(|stat| stat.scope == StatScope::Player)
                && (row.target_def_id.is_some() || row.target_tag_id.is_some())
                && !one_tech
            {
                let target = row
                    .target_def_id
                    .map(|id| self.label(id))
                    .or_else(|| {
                        row.target_tag_id.map(|id| {
                            self.tags
                                .get(&id)
                                .map_or_else(|| format!("tag #{id}"), |tag| tag.key.clone())
                        })
                    })
                    .unwrap_or_default();
                problems.push(Problem {
                    message: format!(
                        "modifier {} from {}: player stat {} carries entity target {}",
                        row.id,
                        self.label(row.source_def_id),
                        row.stat_key,
                        target
                    ),
                });
            }
        }
        for row in self.tech_effects.values().flatten() {
            let target_kind = row.target_def_id.and_then(|id| self.kind(id));
            let valid = match row.effect {
                TechEffectKind::SetAge => target_kind == Some(DefKind::Age),
                TechEffectKind::ChangeFaction => target_kind == Some(DefKind::Faction),
                TechEffectKind::UpgradeType => target_kind == Some(DefKind::EntityType),
                TechEffectKind::Unlock => matches!(
                    target_kind,
                    Some(DefKind::EntityType | DefKind::Tech | DefKind::Ability)
                ),
                _ => true,
            };
            if !valid {
                problems.push(Problem {
                    message: format!(
                        "tech_effect {} on {}: {:?} has missing or wrong target {}",
                        row.id,
                        self.label(row.tech_id),
                        row.effect,
                        row.target_def_id
                            .map_or_else(|| "NULL".into(), |id| self.label(id))
                    ),
                });
            }
        }
        for entity in self.entity_types.values() {
            if entity
                .node
                .as_ref()
                .is_some_and(|n| n.claim_mode == ClaimMode::Carry && n.claim_tag_id.is_none())
            {
                problems.push(Problem {
                    message: format!("carry node {} requires claim_tag_id", self.label(entity.id)),
                });
            }
            if let Some(colony) = &entity.colony {
                // A colony is a city whose governor builds its own sites with ordinary orders.
                if !entity.territory.as_ref().is_some_and(|t| t.is_city) || entity.builder.is_none()
                {
                    problems.push(Problem {
                        message: format!(
                            "colony {} must be a city (et_territory.is_city) with et_builder",
                            self.label(entity.id)
                        ),
                    });
                }
                for site in &colony.sites {
                    let constructs = self.production.get(&entity.id).is_some_and(|rows| {
                        rows.iter().any(|p| {
                            p.mode == ProductionMode::Construct
                                && p.product_def_id == site.site_type_id
                        })
                    });
                    if !constructs {
                        problems.push(Problem {
                            message: format!(
                                "colony {} keeps {} but has no production row constructing it",
                                self.label(entity.id),
                                self.label(site.site_type_id)
                            ),
                        });
                    }
                }
            }
            // A market pays in a resource that is not itself traded (task 107).
            if let Some(market) = &entity.market
                && self
                    .resources
                    .get(&market.currency_id)
                    .is_none_or(|r| r.tradeable)
            {
                problems.push(Problem {
                    message: format!(
                        "market {} pays in {}, which must be a resource that is not tradeable",
                        self.label(entity.id),
                        self.label(market.currency_id)
                    ),
                });
            }
            // Task 141: a worker called up becomes a moving, armed unit that neither builds nor
            // gathers, and it is a unit itself.
            if let Some(call_up) = &entity.call_up
                && (entity.class != crate::EntityClass::Unit
                    || entity.movement.is_none()
                    || self
                        .entity_types
                        .get(&call_up.militia_type_id)
                        .is_none_or(|m| {
                            m.class != crate::EntityClass::Unit
                                || m.movement.is_none()
                                || m.weapons.is_empty()
                                || m.builder.is_some()
                                || !m.harvester.is_empty()
                                || m.call_up.is_some()
                        }))
            {
                problems.push(Problem {
                    message: format!(
                        "call-up of {}: a moving unit becomes {}, which must move, be armed, \
                         and neither build, gather nor be called up",
                        self.label(entity.id),
                        self.label(call_up.militia_type_id)
                    ),
                });
            }
            // Task 147: segments and minefields are one-tile buildings, a gate one tile deep
            // and an odd number of tiles along its line (task 147b: it centres on a line's
            // tile); a segment's gate is a gate, and a gate names none.
            let gate = entity.fortification.as_ref().is_some_and(|f| f.gate);
            let shape_ok = if gate {
                entity.footprint_w >= 1 && entity.footprint_w % 2 == 1 && entity.footprint_h == 1
            } else {
                entity.footprint_w == 1 && entity.footprint_h == 1
            };
            if (entity.fortification.is_some() || entity.minefield.is_some())
                && (entity.class != crate::EntityClass::Building
                    || !shape_ok
                    || (entity.fortification.is_some() && entity.minefield.is_some()))
            {
                problems.push(Problem {
                    message: format!(
                        "{} must be a building of one tile (a gate: an odd number of tiles \
                         along its line, one deep), and a fortification or a minefield, not both",
                        self.label(entity.id)
                    ),
                });
            }
            if let Some(f) = &entity.fortification {
                let gate_ok = match (f.gate, f.gate_type_id) {
                    (_, None) => true,
                    (false, Some(gate)) => self
                        .entity_types
                        .get(&gate)
                        .and_then(|g| g.fortification.as_ref())
                        .is_some_and(|g| g.gate),
                    (true, Some(_)) => false,
                };
                if !gate_ok {
                    problems.push(Problem {
                        message: format!(
                            "fortification {}: a segment's gate_type_id must name a gate, and a \
                             gate names none",
                            self.label(entity.id)
                        ),
                    });
                }
            }
            if let Some(m) = &entity.minefield
                && !self.damage_classes.contains_key(&m.damage_class_id)
            {
                problems.push(Problem {
                    message: format!(
                        "minefield {} names an unknown damage class",
                        self.label(entity.id)
                    ),
                });
            }
            // Task 157: a shield stands on a building; what recharging draws is a resource.
            if let Some(shield) = &entity.shield
                && (entity.class != crate::EntityClass::Building
                    || shield.recharge_period_ticks < 1
                    || shield
                        .recharge_resource_id
                        .is_some_and(|r| !self.resources.contains_key(&r)))
            {
                problems.push(Problem {
                    message: format!(
                        "shield {} must be a building with a recharge period, recharging from a \
                         resource",
                        self.label(entity.id)
                    ),
                });
            }
            // Task 156: a field emitter is a fortification (a segment or a gate), powered from a
            // resource for a period of more than one tick.
            if let Some(field) = &entity.field_emitter
                && (entity.fortification.is_none()
                    || !(0..=16).contains(&field.gap)
                    || field.upkeep_period_ticks < 2
                    || field.upkeep < 0
                    || (field.upkeep > 0 && field.upkeep_resource_id.is_none())
                    || field
                        .upkeep_resource_id
                        .is_some_and(|r| !self.resources.contains_key(&r)))
            {
                problems.push(Problem {
                    message: format!(
                        "field emitter {} must be a fortification with a gap of 0 to 16 tiles and \
                         an upkeep period of two ticks or more, paid in a resource",
                        self.label(entity.id)
                    ),
                });
            }
            if entity.keeper.as_ref().is_some_and(|k| k.capacity < 1) {
                problems.push(Problem {
                    message: format!("keeper {} capacity must be positive", self.label(entity.id)),
                });
            }
            if entity.trader.as_ref().is_some_and(|t| {
                t.runs_routes
                    && (t.route_resource_id.is_none()
                        || t.route_income < 0
                        || entity.movement.is_none())
            }) {
                problems.push(Problem {
                    message: format!(
                        "route trader {} needs movement, resource and nonnegative income",
                        self.label(entity.id)
                    ),
                });
            }
            // A drone operator (task 120) moves, and its grid reaches every target its weapons
            // are said to reach: the operator stops at a weapon's range from the target and the
            // grid strikes from at most the leash beyond it. The slots are bits of a word.
            if let Some(cloud) = &entity.drone_cloud {
                let reach = cloud.leash.saturating_add(cloud.strike_range);
                if !(1..=64).contains(&cloud.capacity)
                    || entity.movement.is_none()
                    || entity.weapons.is_empty()
                    || entity
                        .weapons
                        .iter()
                        .any(|w| w.range_max > reach || w.orbit_only)
                {
                    problems.push(Problem {
                        message: format!(
                            "drone cloud {} needs 1 to 64 drones, movement and weapons within \
                             leash + strike_range ({reach}), none from orbit",
                            self.label(entity.id)
                        ),
                    });
                }
            }
            for weapon in &entity.weapons {
                if weapon.targets.is_empty() {
                    problems.push(Problem {
                        message: format!(
                            "weapon {} on {} has no target layers",
                            weapon.id,
                            self.label(entity.id)
                        ),
                    });
                }
            }
        }
        for row in self.faction_transitions.values().flatten() {
            if self.kind(row.trigger_tech_id) != Some(DefKind::Tech) {
                problems.push(Problem {
                    message: format!(
                        "faction_transition {} -> {}: trigger {} is not a tech",
                        self.label(row.from_faction_id),
                        self.label(row.to_faction_id),
                        self.label(row.trigger_tech_id)
                    ),
                });
            }
        }
        for row in self.faction_aliases.values().flatten() {
            if self.kind(row.def_id) == Some(DefKind::Faction) {
                problems.push(Problem {
                    message: format!(
                        "faction_alias on {}: a faction cannot be aliased",
                        self.label(row.def_id)
                    ),
                });
            }
        }
        for style in self.map_styles.values() {
            self.validate_universe_knobs(style, &mut problems);
        }
        // Task 162: every catalogue star belongs to a cluster of the catalogue.
        for star in self.stars.values() {
            if !self.star_clusters.contains_key(&star.cluster_id) {
                problems.push(Problem {
                    message: format!(
                        "star {} names cluster {}, which does not exist",
                        star.name, star.cluster_id
                    ),
                });
            }
        }
        self.validate_handicaps(&mut problems);
        self.validate_reachability(&mut problems);
        self.validate_brushes(&mut problems);
        problems
    }

    /// Task 77: a brush paints a known terrain, sets a map node (not a resource body, which
    /// is held from orbit), or changes heights; heights lie on the 0..=255 scale.
    fn validate_brushes(&self, problems: &mut Vec<Problem>) {
        for brush in self.brushes.values() {
            let mut report = |message: &str| {
                problems.push(Problem {
                    message: format!("life_brush {}: {message}", self.label(brush.id)),
                });
            };
            if brush.terrain_id.is_some_and(|t| {
                !self
                    .terrains
                    .get(&t)
                    .is_some_and(|t| t.layer != crate::Layer::Space)
            }) {
                report("terrain_id must be a ground or water terrain");
            }
            if brush.node_type_id.is_some_and(|n| {
                !self
                    .entity_types
                    .get(&n)
                    .and_then(|e| e.node.as_ref())
                    .is_some_and(|node| node.claim_mode != ClaimMode::Presence)
            }) {
                report("node_type_id must be a map node, not a resource body");
            }
            if !(0..=255).contains(&brush.height) {
                report("height is outside 0..=255");
            }
        }
    }

    /// Handicap technologies are granted at setup: never produced, without effects (only
    /// research applies effects), required by nothing. A difficulty's handicap must be one,
    /// and its income modifiers must be the difficulty's `income_bonus_pct`.
    fn validate_handicaps(&self, problems: &mut Vec<Problem>) {
        let handicap = |id: DefId| {
            self.techs
                .get(&id)
                .is_some_and(|t| t.kind == TechKind::Handicap)
        };
        let mut report = |message: String| problems.push(Problem { message });
        for tech in self.techs.values().filter(|t| handicap(t.id)) {
            let name = self.label(tech.id);
            if self.production_by_product.contains_key(&tech.id) {
                report(format!("handicap {name} has a production row"));
            }
            if self
                .tech_effects
                .get(&tech.id)
                .is_some_and(|e| !e.is_empty())
            {
                report(format!("handicap {name} has effects"));
            }
            if self
                .prerequisites
                .get(&tech.id)
                .is_some_and(|p| !p.is_empty())
            {
                report(format!("handicap {name} has prerequisites"));
            }
        }
        for (def, rows) in &self.prerequisites {
            for row in rows.iter().filter(|row| handicap(row.requires_def_id)) {
                report(format!(
                    "{} requires handicap {}",
                    self.label(*def),
                    self.label(row.requires_def_id)
                ));
            }
        }
        for difficulty in self.ai_difficulties.values() {
            let key = &difficulty.key;
            let Some(tech) = difficulty.handicap_tech_id else {
                if difficulty.income_bonus_pct != 0 {
                    report(format!(
                        "ai_difficulty {key}: income_bonus_pct {} without handicap_tech_id",
                        difficulty.income_bonus_pct
                    ));
                }
                continue;
            };
            if !handicap(tech) {
                report(format!(
                    "ai_difficulty {key}: {} is not a handicap technology",
                    self.label(tech)
                ));
                continue;
            }
            let income: Vec<_> = self
                .modifiers_from(tech)
                .iter()
                .filter(|m| m.stat_key.starts_with("income."))
                .collect();
            if income.is_empty()
                || income.iter().any(|m| {
                    m.op != crate::ModifierOp::Pct || m.value != difficulty.income_bonus_pct
                })
            {
                report(format!(
                    "ai_difficulty {key}: income modifiers of {} differ from income_bonus_pct {}",
                    self.label(tech),
                    difficulty.income_bonus_pct
                ));
            }
        }
    }

    fn validate_reachability(&self, problems: &mut Vec<Problem>) {
        let mut active = crate::ActiveSources::new();
        let mut owned = crate::Owned::new();
        if let Some(age) = self.ages.values().min_by_key(|a| (a.ordinal, a.id)) {
            active.insert(age.id);
        }
        // Starting types are selected by capabilities, never authoring keys.
        for predicate in [
            (|e: &&crate::EntityType| e.territory.as_ref().is_some_and(|t| t.is_city))
                as fn(&&crate::EntityType) -> bool,
            |e: &&crate::EntityType| e.builder.is_some(),
        ] {
            if let Some(entity) =
                self.entity_types.values().filter(predicate).find(|e| {
                    e.upgrades_from_id.is_none() && self.is_unlocked(e.id, &active, &owned)
                })
            {
                owned.insert(entity.id);
            }
        }
        loop {
            let before = active.len() + owned.len();
            for row in self.production.values().flatten() {
                if !owned.contains(&row.producer_type_id)
                    || !self.is_unlocked(row.product_def_id, &active, &owned)
                {
                    continue;
                }
                if row.mode == ProductionMode::Research {
                    active.insert(row.product_def_id);
                } else {
                    owned.insert(row.product_def_id);
                }
            }
            // A worker called up makes its militia (task 141).
            for entity in self.entity_types.values() {
                if let Some(call_up) = &entity.call_up
                    && owned.contains(&entity.id)
                    && self.is_unlocked(call_up.militia_type_id, &active, &owned)
                {
                    owned.insert(call_up.militia_type_id);
                }
            }
            for effect in self.tech_effects.values().flatten() {
                if !active.contains(&effect.tech_id) {
                    continue;
                }
                if let Some(target) = effect.target_def_id {
                    match effect.effect {
                        TechEffectKind::SetAge => {
                            active.insert(target);
                        }
                        TechEffectKind::UpgradeType | TechEffectKind::Spawn
                            if effect.from_def_id.is_none_or(|id| owned.contains(&id)) =>
                        {
                            owned.insert(target);
                        }
                        _ => {}
                    }
                }
            }
            if before == active.len() + owned.len() {
                break;
            }
        }
        // A stellarator is placed by an ascended player's power, never built (task 235).
        for entity in self.entity_types.values() {
            if matches!(
                entity.class,
                crate::EntityClass::Unit | crate::EntityClass::Building
            ) && !owned.contains(&entity.id)
                && entity.stellarator.is_none()
            {
                problems.push(Problem {
                    message: format!("unreachable item {}", self.label(entity.id)),
                });
            }
        }
        // A handicap is granted at setup, never researched.
        for tech in self.techs.values().filter(|t| t.kind != TechKind::Handicap) {
            if !active.contains(&tech.id) {
                problems.push(Problem {
                    message: format!("unreachable item {}", self.label(tech.id)),
                });
            }
        }
    }

    fn validate_universe_knobs(&self, style: &MapStyle, problems: &mut Vec<Problem>) {
        let name = self.label(style.id);
        let mut report = |message: String| {
            problems.push(Problem {
                message: format!("map_style {name}: {message}"),
            });
        };
        if !(0..=50).contains(&style.polar_cap_pct) {
            report(format!(
                "polar_cap_pct {} is outside 0..=50",
                style.polar_cap_pct
            ));
        }
        if !(0..=90_000).contains(&style.start_latitude_max_mdeg) {
            report(format!(
                "start_latitude_max_mdeg {} is outside 0..=90000",
                style.start_latitude_max_mdeg
            ));
        }
        if let Some(id) = style.polar_terrain_id {
            if !self
                .terrains
                .get(&id)
                .is_some_and(|t| t.layer == crate::Layer::Ground && !t.buildable && !t.blocks_los)
            {
                report("polar_terrain_id must reference unbuildable, non-sight-blocking ground terrain".into());
            }
        } else if style.polar_cap_pct > 0 {
            report("polar_terrain_id is required when polar_cap_pct is nonzero".into());
        }
        for (knob, min, max) in [
            ("systems", style.systems_min, style.systems_max),
            (
                "habitable_per_system",
                style.habitable_per_system_min,
                style.habitable_per_system_max,
            ),
            (
                "resource_bodies_per_system",
                style.resource_bodies_per_system_min,
                style.resource_bodies_per_system_max,
            ),
        ] {
            if min < 0 || min > max {
                report(format!(
                    "{knob}_min {min} and {knob}_max {max} are not 0 <= min <= max"
                ));
            }
        }
        let (lo, mid, hi) = (
            style.planet_n_min,
            style.planet_n_median,
            style.planet_n_max,
        );
        if !(lo <= mid && mid <= hi) {
            report(format!(
                "planet_n_min {lo}, planet_n_median {mid}, planet_n_max {hi} are not in order"
            ));
        }
        for (knob, value) in [
            ("planet_n_min", lo),
            ("planet_n_median", mid),
            ("planet_n_max", hi),
        ] {
            if !PLANET_N_RANGE.contains(&value) {
                report(format!("{knob} {value} is outside 64..=512"));
            }
        }
        if !(16..=512).contains(&style.life_n) {
            report(format!("life_n {} is outside 16..=512", style.life_n));
        }
        if style.life_terrain_id.is_some_and(|id| {
            !self
                .terrains
                .get(&id)
                .is_some_and(|t| t.layer == crate::Layer::Ground)
        }) {
            report("life_terrain_id must reference ground terrain".into());
        }
        if style.route_extra_pct < 0 {
            report(format!(
                "route_extra_pct {} is negative",
                style.route_extra_pct
            ));
        }
        if !(1 <= style.region_max_den && style.region_max_den <= style.region_min_den) {
            report(format!(
                "region_min_den {} and region_max_den {} are not 1 <= max_den <= min_den",
                style.region_min_den, style.region_max_den
            ));
        }
        if !(1..=MAX_STAR_MAP_RADIUS).contains(&style.star_map_radius) {
            report(format!(
                "star_map_radius {} is outside 1..={MAX_STAR_MAP_RADIUS}",
                style.star_map_radius
            ));
        }
        let mut weight = 0;
        for row in self.map_style_features.get(&style.id).into_iter().flatten() {
            if row.coverage_pct != 0
                && (row.region_kind != RegionKind::Planet
                    || !self.terrains.contains_key(&row.feature_def_id))
            {
                report(format!(
                    "feature {} ({}) has coverage_pct set but is not a planet terrain feature",
                    row.id,
                    self.label(row.feature_def_id)
                ));
            }
            if row.region_kind != RegionKind::ResourceBody {
                continue;
            }
            weight += row.chance_pct.max(0);
            let presence = self
                .entity_types
                .get(&row.feature_def_id)
                .and_then(|entity| entity.node.as_ref())
                .is_some_and(|node| node.claim_mode == ClaimMode::Presence);
            if !presence {
                report(format!(
                    "resource_body feature {} ({}) is not a node with claim_mode presence",
                    row.id,
                    self.label(row.feature_def_id)
                ));
            }
        }
        if style.resource_bodies_per_system_max > 0 && weight == 0 {
            report("resource bodies are wanted but no resource_body feature has a chance".into());
        }
    }

    fn kind(&self, id: DefId) -> Option<DefKind> {
        self.definitions
            .get(id.0 as usize)?
            .as_ref()
            .map(|row| row.kind)
    }

    fn label(&self, id: DefId) -> String {
        self.definitions
            .get(id.0 as usize)
            .and_then(Option::as_ref)
            .map_or_else(
                || format!("missing definition #{}", id.0),
                |row| row.key.clone(),
            )
    }

    fn cycles(&self, name: &str, edges: &BTreeMap<DefId, Vec<DefId>>, problems: &mut Vec<Problem>) {
        // Iterative DFS avoids consuming the call stack on long prerequisite chains.
        let mut colors = BTreeMap::new();
        for &root in edges.keys() {
            if colors.contains_key(&root) {
                continue;
            }
            let mut path = vec![root];
            let mut next = vec![0];
            colors.insert(root, 1);
            while let (Some(&id), Some(index)) = (path.last(), next.last_mut()) {
                let children = edges.get(&id).map_or(&[][..], Vec::as_slice);
                if *index == children.len() {
                    colors.insert(id, 2);
                    path.pop();
                    next.pop();
                    continue;
                }
                let child = children[*index];
                *index += 1;
                match colors.get(&child) {
                    Some(1) => {
                        let start = path
                            .iter()
                            .position(|id| *id == child)
                            .expect("active ancestor");
                        let keys: Vec<_> = path[start..]
                            .iter()
                            .chain(std::iter::once(&child))
                            .map(|id| self.label(*id))
                            .collect();
                        problems.push(Problem {
                            message: format!("{name}: {}", keys.join(" -> ")),
                        });
                    }
                    Some(_) => {}
                    None => {
                        colors.insert(child, 1);
                        path.push(child);
                        next.push(0);
                    }
                }
            }
        }
    }
}
