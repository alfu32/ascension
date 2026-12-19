// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The movie's options of the brain (task 248), all off by default and not saved: a host turns
//! them on for a computer player whose match is filmed (`Brain::set_garrison_outside`,
//! `set_city_walls`, `set_air_patrol`, `set_sea_patrol`).
//!
//! - **Garrison outside.** The buildings that train soldiers and the forts stand beyond the
//!   farthest economic radius a city can grow to, in its own territory, grouped round the fort
//!   (`sites::garrison_site`).
//! - **City walls.** The capital is ringed with the age's walls, gates all round, and towers
//!   beside the gates (`fortify::lay_ring`, `sites::tower_site`).
//! - **Air patrol.** A few aircraft are trained once the player can, kept out of the armies and
//!   flown round the capital.
//! - **Sea patrol.** A few warships are trained once the player can, kept out of the navy and
//!   sailed back and forth on the water nearest the capital (`navy::sea_patrol`).
//!
//! What a soldier, a fort, a tower, an aircraft or a warship is comes from component rows and
//! tags; nothing names a definition. Every move is an ordinary order.

use crate::{
    construction::constructible,
    plan::{Act, Plan, Wish},
    production::is_military,
    view::{City, View, operational},
};
use rom_rules::{DefId, EntityClass, PlacementKind, ProductionMode};
use rom_sim::{Entity, EntityId, Pos};
use std::collections::BTreeSet;

/// The movie's options of one brain.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Showcase {
    /// Military production buildings and forts outside the cities, round a fort.
    pub garrison_outside: bool,
    /// A ring of walls with gates and towers round the capital.
    pub city_walls: bool,
    /// Aircraft patrolling over the capital.
    pub air_patrol: bool,
    /// Warships patrolling the water nearest the capital.
    pub sea_patrol: bool,
}

impl Showcase {
    /// Whether any option is on.
    pub fn any(self) -> bool {
        self.garrison_outside || self.city_walls || self.air_patrol || self.sea_patrol
    }
}

/// Aircraft kept patrolling over the capital.
pub(crate) const AIR_PATROL: usize = 4;
/// Warships kept patrolling the water nearest the capital.
pub(crate) const SEA_PATROL: usize = 3;
/// Score of a patrol's aircraft or warship, or of the building that trains them: above most
/// buildings and soldiers, below the age path and the economy's first sites.
pub(crate) const PATROL_SCORE: i64 = 640;
/// Score of a ring of walls round the capital.
const RING_SCORE: i64 = 600;
/// Score of a tower beside a gate of the ring.
const TOWER_SCORE: i64 = 330;
/// Towers beside each gate of the ring.
const TOWERS_PER_GATE: usize = 2;
/// Radius of the aircraft's loop round the capital, milli-tiles.
const AIR_LOOP: i64 = 10_000;
/// Milli-tiles between the farthest economic radius a city can grow to and the garrison ground.
const GARRISON_BEYOND: i64 = 5_000;
/// The ring of walls stands at this share of the city type's border radius, %: far enough out
/// for the town to grow inside it through the ages.
const RING_SHARE: i64 = 80;
/// Milli-tiles between the ring of walls and the garrison ground, when both are on.
const BEYOND_RING: i64 = 2_500;
/// Milli-tiles beyond a city's border within which garrison ground is looked for: a fort's own
/// border widens the territory.
pub(crate) const GARRISON_REACH: i64 = 12_000;
/// Sixteen directions, × 1000, the first east, turning counter-clockwise.
pub(crate) const DIRECTIONS: [(i64, i64); 16] = [
    (1000, 0),
    (924, 383),
    (707, 707),
    (383, 924),
    (0, 1000),
    (-383, 924),
    (-707, 707),
    (-924, 383),
    (-1000, 0),
    (-924, -383),
    (-707, -707),
    (-383, -924),
    (0, -1000),
    (383, -924),
    (707, -707),
    (924, -383),
];

/// Whether a definition carries the tag of this key.
pub(crate) fn tagged(view: &View<'_>, def: DefId, key: &str) -> bool {
    view.rules
        .tags
        .values()
        .find(|t| t.key == key)
        .is_some_and(|tag| view.rules.has_tag(def, tag.id))
}

/// Whether a building type trains soldiers (by its production rows).
fn trains_soldiers(view: &View<'_>, def: DefId) -> bool {
    view.rules
        .production
        .get(&def)
        .into_iter()
        .flatten()
        .any(|row| {
            row.mode == ProductionMode::Train
                && view.rules.is_available(row.product_def_id, view.faction)
                && is_military(view.rules, row.product_def_id)
        })
}

/// Whether a type is a fort: a building tagged `fort`.
fn is_fort(view: &View<'_>, def: DefId) -> bool {
    tagged(view, def, "fort")
}

/// Whether a type goes on the garrison ground: a building, no city, that trains soldiers or is a
/// fort, and that may stand anywhere in the player's territory (a dock bound to the shore, or a
/// building bound to a city's economic radius, is left where it was going).
pub(crate) fn is_garrison(view: &View<'_>, def: DefId) -> bool {
    let Some(et) = view.rules.entity_types.get(&def) else {
        return false;
    };
    et.class == EntityClass::Building
        && et.territory.as_ref().is_none_or(|t| !t.is_city)
        && et.gather_site.is_none()
        && !et.placement_rules.iter().any(|r| {
            matches!(
                r.rule,
                PlacementKind::InCityRadius | PlacementKind::AdjacentTerrain
            )
        })
        && (trains_soldiers(view, def) || is_fort(view, def))
}

/// Whether a type is a tower: a building tagged `tower`.
pub(crate) fn is_tower(view: &View<'_>, def: DefId) -> bool {
    view.is_building(def) && tagged(view, def, "tower")
}

/// The farthest economic radius a city can grow to: its type's own and the most the buildings
/// in it may add (`city.radius_from_buildings_max`), or what it has now if more.
pub(crate) fn grown_radius(view: &View<'_>, city: &City) -> i64 {
    let base = view
        .world
        .entity(city.id)
        .and_then(|e| view.rules.entity_types.get(&e.type_id))
        .and_then(|t| t.territory.as_ref())
        .map_or(0, |t| t.economic_radius);
    let widened = view
        .rules
        .constant("city.radius_from_buildings_max")
        .unwrap_or(0);
    (base + widened).max(city.radius)
}

/// The nearest a garrison building's centre may stand to its city's centre, milli-tiles: beyond
/// the grown radius, and beyond the ring of walls when the capital has one.
pub(crate) fn garrison_inner(view: &View<'_>, city: &City) -> i64 {
    let beyond = grown_radius(view, city) + GARRISON_BEYOND;
    if view.showcase.city_walls {
        beyond.max(ring_radius(view, city) + BEYOND_RING)
    } else {
        beyond
    }
}

/// The radius of the ring of walls round a city, milli-tiles: a fixed share of its type's border
/// radius, so the ring is laid once and the town grows inside it.
pub(crate) fn ring_radius(view: &View<'_>, city: &City) -> i64 {
    let border = view
        .world
        .entity(city.id)
        .and_then(|e| view.rules.entity_types.get(&e.type_id))
        .and_then(|t| t.territory.as_ref())
        .map_or(city.border, |t| t.border_radius);
    border * RING_SHARE / 100
}

/// Where a city's garrison gathers: its own fort out on the garrison ground (standing or being
/// built), nearest the city; else its first garrison building out there; `None` before either.
pub(crate) fn garrison_anchor(view: &View<'_>, city: &City) -> Option<Pos> {
    let inner = garrison_inner(view, city) - 2000;
    let out_there = |e: &Entity| {
        e.pos.body == city.pos.body
            && view.world.distance(city.pos, e.pos).is_some_and(|d| {
                d as i64 >= inner && d as i64 <= city.border.max(inner) + GARRISON_REACH
            })
    };
    let fort = view
        .own
        .iter()
        .filter(|e| is_fort(view, e.type_id) && out_there(e))
        .min_by_key(|e| (view.distance(city.pos, e.pos), e.id))
        .map(|e| e.pos);
    fort.or_else(|| {
        view.own
            .iter()
            .find(|e| is_garrison(view, e.type_id) && out_there(e))
            .map(|e| e.pos)
    })
}

/// The capital, when it is complete: the city the ring and the patrols are about.
pub(crate) fn capital<'v>(view: &'v View<'_>) -> Option<&'v City> {
    view.cities.first().filter(|c| c.complete)
}

/// The point at `distance` milli-tiles from `centre` in direction `k` of [`DIRECTIONS`].
pub(crate) fn toward(view: &View<'_>, centre: Pos, k: usize, distance: i64) -> Pos {
    let (dx, dy) = DIRECTIONS[k % DIRECTIONS.len()];
    view.world
        .offset(centre, dx * distance / 1000, dy * distance / 1000)
}

/// Own aircraft (types that take off and land) that can take orders, in id order.
fn aircraft<'a>(view: &View<'a>) -> Vec<&'a Entity> {
    view.own
        .iter()
        .copied()
        .filter(|e| {
            view.world.is_aircraft_type(e.type_id)
                && !view.obsolete(e.type_id)
                && operational(e)
                && e.hp > 0
                && e.container_id.is_none()
        })
        .collect()
}

/// The aircraft on patrol: the first [`AIR_PATROL`] own aircraft by id of the strongest type
/// the player trains now (an age's newer type takes over; before any, of types not yet
/// superseded), with the option on.
pub(crate) fn air_patrol_ids(view: &View<'_>) -> BTreeSet<EntityId> {
    if !view.showcase.air_patrol {
        return BTreeSet::new();
    }
    let best = aircraft_type(view);
    aircraft(view)
        .into_iter()
        .filter(|e| best.is_none_or(|t| e.type_id == t))
        .take(AIR_PATROL)
        .map(|e| e.id)
        .collect()
}

/// The strongest aircraft an own producer can train now.
fn aircraft_type(view: &View<'_>) -> Option<DefId> {
    let rules = view.rules;
    view.owned
        .iter()
        .flat_map(|p| rules.production.get(p).into_iter().flatten())
        .filter(|row| row.mode == ProductionMode::Train)
        .map(|row| row.product_def_id)
        .filter(|t| {
            view.world.is_aircraft_type(*t)
                && is_military(rules, *t)
                && view.unlocked(*t)
                && !view.obsolete(*t)
        })
        .max_by_key(|t| (crate::view::strength(rules, *t), std::cmp::Reverse(*t)))
}

/// A building the player can construct now that trains an aircraft it may field.
fn airfield_type(view: &View<'_>) -> Option<DefId> {
    let rules = view.rules;
    constructible(view).into_iter().find(|b| {
        rules.production.get(b).into_iter().flatten().any(|row| {
            row.mode == ProductionMode::Train
                && view.world.is_aircraft_type(row.product_def_id)
                && is_military(rules, row.product_def_id)
                && view.unlocked(row.product_def_id)
        })
    })
}

/// The segment type of the age's walls the player's builders can lay now.
fn wall_type(view: &View<'_>) -> Option<DefId> {
    constructible_lines(view).into_iter().find(|def| {
        view.rules.entity_types[def]
            .fortification
            .as_ref()
            .is_some_and(|f| !f.gate && f.gate_type_id.is_some())
    })
}

/// Fortification types an own builder can construct now, in id order.
fn constructible_lines(view: &View<'_>) -> Vec<DefId> {
    let rules = view.rules;
    let mut out: BTreeSet<DefId> = BTreeSet::new();
    for producer in &view.owned {
        if rules.entity_types[producer].builder.is_none() {
            continue;
        }
        for row in rules.production.get(producer).into_iter().flatten() {
            let def = row.product_def_id;
            if row.mode == ProductionMode::Construct
                && rules
                    .entity_types
                    .get(&def)
                    .is_some_and(|t| t.fortification.is_some())
                && view.unlocked(def)
                && !view.obsolete(def)
            {
                out.insert(def);
            }
        }
    }
    out.into_iter().collect()
}

/// Wishes of the movie's options: the ring of walls and its towers, the aircraft on patrol and
/// their airfield. The warships are wished by `navy::sea_patrol_wishes`.
pub(crate) fn wishes(view: &View<'_>, wishes: &mut Vec<Wish>) {
    let show = view.showcase;
    if show.city_walls
        && let Some(city) = capital(view)
    {
        if !crate::fortify::has_ring(view, city) {
            if let Some(segment) = wall_type(view) {
                wishes.push(Wish {
                    score: RING_SCORE,
                    act: Act::Ring(segment),
                    reserve: false,
                    opening: false,
                });
            }
        } else if let Some(tower) = constructible(view)
            .into_iter()
            .filter(|b| is_tower(view, *b))
            .max()
        {
            let towers: i64 = view
                .have
                .iter()
                .filter(|(t, _)| is_tower(view, **t))
                .map(|(_, n)| *n)
                .sum();
            let want = (crate::fortify::ring_gates(view, city).len() * TOWERS_PER_GATE) as i64;
            if towers < want {
                wishes.push(Wish {
                    score: TOWER_SCORE,
                    act: Act::Construct(tower),
                    reserve: false,
                    opening: false,
                });
            }
        }
    }
    if show.air_patrol || show.sea_patrol {
        upgrade_wishes(view, wishes);
    }
    if show.air_patrol && capital(view).is_some() {
        let best = aircraft_type(view);
        let flying: i64 = view
            .have
            .iter()
            .filter(|(t, _)| {
                view.world.is_aircraft_type(**t)
                    && !view.obsolete(**t)
                    && best.is_none_or(|b| **t == b)
            })
            .map(|(_, n)| *n)
            .sum();
        if flying < AIR_PATROL as i64 {
            if let Some(plane) = best {
                wishes.push(Wish {
                    score: PATROL_SCORE,
                    act: Act::Train(plane),
                    reserve: false,
                    opening: false,
                });
            } else if let Some(field) = airfield_type(view)
                && view.line_count(field) == 0
                && !view.own.iter().any(|e| e.type_id == field)
            {
                wishes.push(Wish {
                    score: PATROL_SCORE,
                    act: Act::Construct(field),
                    reserve: false,
                    opening: false,
                });
            }
        }
    }
}

/// Wishes to research the upgrades of the patrols' types (task 248): an age's aircraft or
/// warship replaces the old one in place, so the patrol over the town looks its age.
fn upgrade_wishes(view: &View<'_>, wishes: &mut Vec<Wish>) {
    let rules = view.rules;
    let patrolling: BTreeSet<DefId> = air_patrol_ids(view)
        .into_iter()
        .chain(crate::navy::sea_patrol_ids(view))
        .filter_map(|id| view.world.entity(id).map(|e| e.type_id))
        .collect();
    if patrolling.is_empty() {
        return;
    }
    let mut seen = BTreeSet::new();
    for producer in view.own.iter().filter(|e| operational(e)) {
        for row in rules
            .production
            .get(&producer.type_id)
            .into_iter()
            .flatten()
        {
            let tech = row.product_def_id;
            if row.mode != ProductionMode::Research
                || !seen.insert(tech)
                || view.researched(tech)
                || view.researching.contains(&tech)
                || !view.unlocked(tech)
            {
                continue;
            }
            let upgrades_patrol = view
                .cat
                .upgrades
                .get(&tech)
                .into_iter()
                .flatten()
                .any(|(from, _)| patrolling.contains(from));
            if upgrades_patrol {
                wishes.push(Wish {
                    score: PATROL_SCORE,
                    act: Act::Research(tech),
                    reserve: false,
                    opening: false,
                });
            }
        }
    }
}

/// Points of a loop round `centre`, `radius` milli-tiles out, on its planet.
fn loop_round(view: &View<'_>, centre: Pos, radius: i64) -> Vec<Pos> {
    [0, 4, 8, 12]
        .into_iter()
        .map(|k| toward(view, centre, k, radius))
        .collect()
}

/// Gives each unit of `units` that is not on a patrol yet the loop `points`: one click a unit,
/// the further points queued behind the first.
pub(crate) fn patrol(plan: &mut Plan<'_>, units: &[EntityId], points: &[Pos]) {
    let Some((&first, rest)) = points.split_first() else {
        return;
    };
    for &id in units {
        let view = &plan.view;
        let Some(e) = view.world.entity(id) else {
            continue;
        };
        if view.busy.contains(&id) || e.orders().iter().any(|o| o.kind == "patrol") {
            continue;
        }
        if !plan.order(id, "patrol", None, None, Some(first)) {
            return;
        }
        for point in rest {
            plan.order_along(id, "patrol", None, None, Some(*point));
            plan.out.last_mut().expect("order written").queue = true;
        }
    }
}

/// Orders of the movie's options: the aircraft on patrol fly their loop round the capital.
pub(crate) fn command(plan: &mut Plan<'_>) {
    if !plan.view.showcase.air_patrol {
        return;
    }
    let Some(city) = capital(&plan.view).copied() else {
        return;
    };
    let planes: Vec<EntityId> = air_patrol_ids(&plan.view).into_iter().collect();
    let points = loop_round(&plan.view, city.pos, AIR_LOOP);
    patrol(plan, &planes, &points);
}
