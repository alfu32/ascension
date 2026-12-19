// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Fortification lines and minefields (task 147b). Once enemy soldiers have come inside a
//! town's borders, the town is given one short line across the way they came, beyond its
//! economic radius, with a gate in the middle: a line open at both ends, clear of every own
//! building, resource and gather site, so the player never walls itself in. A town with its
//! line gets a small minefield before the gate once mines can be laid. What is a segment, a
//! gate or a mine comes from the `et_fortification` and `et_minefield` rows; how keen the
//! player is from `mil.defense_share_pct`.

use crate::{
    Weights,
    memory::Memory,
    plan::{Act, Outcome, Plan, RETRY_TICKS, Wish},
    showcase::{DIRECTIONS, capital, garrison_anchor, ring_radius, toward},
    view::{City, View},
};
use rom_rules::{DefId, ProductionMode};
use rom_sim::{EntityId, LineSite, Pos, SimRng, integer_sqrt};
use std::collections::BTreeSet;

/// Score of a town's line: below every building the construction manager wants, above
/// nothing at all; the profile's defence share adds to it.
const LINE_SCORE: i64 = 150;
/// Score of a town's minefield, a little below its line.
const MINES_SCORE: i64 = 140;
/// Tiles of the line either side of its gate's centre: nine tiles across the way.
const LINE_HALF: i64 = 4;
/// How far beyond a town's economic radius its line is tried, tiles, in order.
const LINE_BEYOND: [i64; 4] = [3, 5, 2, 7];
/// Milli-tiles a line or minefield keeps from own buildings, resources and gather sites.
const CLEAR: u32 = 2500;
/// How far from a town its line and mines are looked for, milli-tiles beyond the radius.
const NEAR: i64 = 12_000;
/// Builders that share a line.
const LINE_BUILDERS: usize = 2;

/// The kind of work.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Work {
    Line,
    Mines,
}

/// The segment type, then the mine type, the player's builders can lay now.
fn kinds(view: &View<'_>) -> (Option<DefId>, Option<DefId>) {
    let rules = view.rules;
    let (mut segment, mut mine) = (None, None);
    for e in &view.own {
        if rules.entity_types[&e.type_id].builder.is_none() {
            continue;
        }
        for row in rules.production.get(&e.type_id).into_iter().flatten() {
            let def = row.product_def_id;
            if row.mode != ProductionMode::Construct
                || !view.unlocked(def)
                || view.obsolete(def)
                || !rules.is_available(def, view.faction)
            {
                continue;
            }
            let Some(et) = rules.entity_types.get(&def) else {
                continue;
            };
            if et.fortification.as_ref().is_some_and(|f| !f.gate) {
                segment = Some(segment.map_or(def, |s: DefId| s.min(def)));
            } else if et.minefield.is_some() {
                mine = Some(mine.map_or(def, |m: DefId| m.min(def)));
            }
        }
    }
    (segment, mine)
}

/// Whether the own entity `e`, or a construction ordered of `subject`, is a fortification
/// (`Work::Line`) or a mine (`Work::Mines`).
fn is_work(view: &View<'_>, type_id: DefId, work: Work) -> bool {
    view.rules
        .entity_types
        .get(&type_id)
        .is_some_and(|t| match work {
            Work::Line => t.fortification.is_some(),
            Work::Mines => t.minefield.is_some(),
        })
}

/// Whether the town has its line (or mines), standing or ordered, near it.
fn has(view: &View<'_>, city: &City, work: Work) -> bool {
    let near = |p: Pos| {
        p.body == city.pos.body
            && view
                .world
                .distance(city.pos, p)
                .is_some_and(|d| d as i64 <= city.radius + NEAR)
    };
    view.own.iter().any(|e| {
        (is_work(view, e.type_id, work) && near(e.pos))
            || e.orders().iter().any(|o| {
                o.kind == "construct"
                    && o.subject.is_some_and(|s| is_work(view, s, work))
                    && o.target_pos.is_some_and(near)
            })
    })
}

/// The unit vector (per mille) from a town towards the nearest enemy soldier it remembers
/// inside its borders: a town lays its line once the enemy has come, across the way it came.
fn approach(view: &View<'_>, memory: &Memory, city: &City) -> Option<(i64, i64)> {
    let (dx, dy) = memory
        .enemies
        .iter()
        .filter(|(_, s)| {
            !s.building
                && s.pos.body == city.pos.body
                && crate::production::is_military(view.rules, s.type_id)
        })
        .filter_map(|(id, s)| {
            let v = view.world.vector(city.pos, s.pos)?;
            let squared = v.0 * v.0 + v.1 * v.1;
            (squared <= city.border * city.border).then_some((squared, *id, v))
        })
        .min()
        .map(|(_, _, v)| v)?;
    let length = integer_sqrt((dx * dx + dy * dy) as u128) as i64;
    (length > 0).then(|| (dx * 1000 / length, dy * 1000 / length))
}

/// The own gate nearest a town, on its planet.
fn own_gate(view: &View<'_>, city: &City) -> Option<Pos> {
    view.own
        .iter()
        .filter(|e| {
            e.pos.body == city.pos.body
                && view
                    .rules
                    .entity_types
                    .get(&e.type_id)
                    .and_then(|t| t.fortification.as_ref())
                    .is_some_and(|f| f.gate)
        })
        .filter_map(|e| Some((view.world.distance(city.pos, e.pos)?, e.id)))
        .min()
        .and_then(|(_, id)| view.world.entity(id))
        .map(|e| e.pos)
}

/// The first complete town (in id order) that wants `work`, and its way to the enemy: for a
/// line the way the enemy came, for mines the way through its line's gate.
fn town<'v>(view: &'v View<'_>, memory: &Memory, work: Work) -> Option<(&'v City, (i64, i64))> {
    view.cities.iter().filter(|c| c.complete).find_map(|city| {
        let way = match work {
            Work::Line if !has(view, city, Work::Line) => approach(view, memory, city)?,
            Work::Mines if !has(view, city, Work::Mines) => {
                let gate = own_gate(view, city)?;
                let (dx, dy) = view.world.vector(city.pos, gate)?;
                let length = integer_sqrt((dx * dx + dy * dy) as u128) as i64;
                if length == 0 || length as i64 > city.radius + NEAR {
                    return None;
                }
                (dx * 1000 / length, dy * 1000 / length)
            }
            _ => return None,
        };
        Some((city, way))
    })
}

/// Wishes for a town's line or minefield.
pub(crate) fn wishes(view: &View<'_>, weights: &Weights, memory: &Memory, wishes: &mut Vec<Wish>) {
    if weights.defense_share <= 0 {
        return;
    }
    let (segment, mine) = kinds(view);
    if let Some(segment) = segment
        && town(view, memory, Work::Line).is_some()
    {
        wishes.push(Wish {
            score: LINE_SCORE + weights.defense_share,
            act: Act::Line(segment),
            reserve: false,
            opening: false,
        });
    }
    if let Some(mine) = mine
        && town(view, memory, Work::Mines).is_some()
    {
        wishes.push(Wish {
            score: MINES_SCORE + weights.defense_share,
            act: Act::Minefield(mine),
            reserve: false,
            opening: false,
        });
    }
}

/// Whether every site can be placed and keeps clear of own buildings (other than the
/// fortifications), resources and gather sites: a line never shuts a way the player uses. A
/// site that cooperative building would make an ally's (task 192) is not the town's (task 195).
fn clear(view: &View<'_>, sites: &[LineSite]) -> bool {
    !sites.is_empty() && sites.iter().all(|s| clear_one(view, s))
}

/// Whether one site can be placed and keeps clear, as [`clear`] asks of every site.
fn clear_one(view: &View<'_>, s: &LineSite) -> bool {
    let rules = view.rules;
    s.check.is_ok()
        && view
            .world
            .construction_owner(view.me, s.subject, s.pos, s.facing)
            == view.me
        && view
            .world
            .entities_in_radius(s.pos, CLEAR)
            .into_iter()
            .filter_map(|id| view.world.entity(id))
            .all(|e| {
                let et = &rules.entity_types[&e.type_id];
                let mine = e.owner == view.me;
                let resource = et.node.is_some() || et.gather_site.is_some();
                !resource
                    && !(mine
                        && et.class == rom_rules::EntityClass::Building
                        && et.fortification.is_none()
                        && et.minefield.is_none())
            })
}

/// The sites of the town's line, if one fits.
fn line_sites(
    view: &View<'_>,
    city: &City,
    (ux, uy): (i64, i64),
    segment: DefId,
) -> Option<Vec<LineSite>> {
    let world = view.world;
    let (px, py) = (-uy, ux);
    LINE_BEYOND.iter().find_map(|beyond| {
        let reach = city.radius + beyond * 1000;
        if reach + 2000 > city.border {
            return None;
        }
        let middle = world.offset(city.pos, ux * reach / 1000, uy * reach / 1000);
        let end = |sign: i64| world.offset(middle, sign * px * LINE_HALF, sign * py * LINE_HALF);
        let (a, b) = (end(1), end(-1));
        if a.face != middle.face || b.face != middle.face {
            return None;
        }
        let sites = world
            .line_sites(view.me, segment, &[a, b], &[middle])
            .ok()?;
        clear(view, &sites).then_some(sites)
    })
}

/// The sites of the town's minefield before the gate of its line nearest the way in.
fn mine_sites(
    view: &View<'_>,
    city: &City,
    (ux, uy): (i64, i64),
    mine: DefId,
) -> Option<Vec<LineSite>> {
    let world = view.world;
    let gate = own_gate(view, city)?;
    let (px, py) = (-uy, ux);
    let corner = |ahead: i64, side: i64| {
        world.offset(
            gate,
            (ux * ahead + px * side) / 1000,
            (uy * ahead + py * side) / 1000,
        )
    };
    let (a, b) = (corner(2500, -2000), corner(3500, 2000));
    if a.face != gate.face || b.face != gate.face {
        return None;
    }
    let sites = world.minefield_sites(view.me, mine, a, b).ok()?;
    (sites.len() <= 15 && clear(view, &sites)).then_some(sites)
}

/// Lays the first wanting town's line (`Work::Line`, of `def` segments) or minefield.
fn lay(
    plan: &mut Plan<'_>,
    memory: &mut Memory,
    def: DefId,
    work: Work,
    rng: &mut SimRng,
) -> Outcome {
    let Some((city, way)) = town(&plan.view, memory, work) else {
        return Outcome::Impossible;
    };
    let city = *city;
    let sites = match work {
        Work::Line => line_sites(&plan.view, &city, way, def),
        Work::Mines => mine_sites(&plan.view, &city, way, def),
    };
    let Some(sites) = sites else {
        memory.blocked.insert(def.0, plan.view.tick + RETRY_TICKS);
        return Outcome::Impossible;
    };
    let mut price: Vec<(DefId, i64)> = Vec::new();
    for site in &sites {
        for (resource, amount) in plan.price(site.subject) {
            match price.iter_mut().find(|(r, _)| *r == resource) {
                Some((_, n)) => *n += amount,
                None => price.push((resource, amount)),
            }
        }
    }
    price.sort();
    if !plan.affordable(&price) {
        plan.lack(&price, false);
        return Outcome::Unaffordable;
    }
    if !plan.decided(def, &price, memory, rng) {
        return Outcome::Deciding;
    }
    let first = sites[0].pos;
    let mut builders: Vec<(bool, u64, EntityId)> = plan
        .builders(def)
        .into_iter()
        .filter(|e| e.pos.body == first.body)
        .map(|e| {
            (
                !plan.view.is_idle(e),
                plan.view.distance(e.pos, first),
                e.id,
            )
        })
        .collect();
    builders.sort();
    builders.truncate(LINE_BUILDERS);
    // One click a builder: its stretch is dragged out at once (task 182).
    let chunk = sites.len().div_ceil(builders.len().max(1));
    if builders.is_empty() || plan.orders_left < sites.len().div_ceil(chunk) as i64 {
        return Outcome::Impossible;
    }
    // The builders take the line in order, one stretch each.
    for (n, chunk) in sites.chunks(chunk).enumerate() {
        let builder = builders[n].2;
        for (k, site) in chunk.iter().enumerate() {
            let (subject, pos) = (Some(site.subject), Some(site.pos));
            if k == 0 {
                if !plan.order(builder, "construct", subject, None, pos) {
                    return Outcome::Impossible;
                }
            } else {
                plan.order_along(builder, "construct", subject, None, pos);
            }
            let command = plan.out.last_mut().expect("order written");
            command.queue = k > 0;
            command.facing = Some(site.facing);
        }
    }
    memory.decisions.remove(&def.0);
    plan.pay(&price);
    plan.view.note_planned(def);
    plan.started += 1;
    Outcome::Ordered
}

/// Serves `Act::Line`.
pub(crate) fn lay_line(
    plan: &mut Plan<'_>,
    memory: &mut Memory,
    segment: DefId,
    rng: &mut SimRng,
) -> Outcome {
    lay(plan, memory, segment, Work::Line, rng)
}

/// Serves `Act::Minefield`.
pub(crate) fn lay_mines(
    plan: &mut Plan<'_>,
    memory: &mut Memory,
    mine: DefId,
    rng: &mut SimRng,
) -> Outcome {
    lay(plan, memory, mine, Work::Mines, rng)
}

/// Milli-tiles either side of the ring's radius within which fortifications count as its own.
const RING_BAND: i64 = 3000;
/// Fortifications, standing or ordered, that make a ring laid.
const RING_LAID: usize = 8;
/// Builders that share the ring.
const RING_BUILDERS: usize = 6;
/// Corners of the ring: one every second direction of [`DIRECTIONS`], an octagon.
const RING_CORNERS: usize = 8;

/// Whether an own fortification, standing or ordered, is a part of the ring round `city`.
fn on_ring(view: &View<'_>, city: &City, radius: i64, p: Pos) -> bool {
    p.body == city.pos.body
        && view
            .world
            .distance(city.pos, p)
            .is_some_and(|d| (d as i64 - radius).abs() <= RING_BAND)
}

/// Whether the city has its ring of walls (task 248), standing or ordered.
pub(crate) fn has_ring(view: &View<'_>, city: &City) -> bool {
    let radius = ring_radius(view, city);
    let fortification = |t: DefId| is_work(view, t, Work::Line);
    let standing = view
        .own
        .iter()
        .filter(|e| fortification(e.type_id) && on_ring(view, city, radius, e.pos))
        .count();
    let ordered: usize = view
        .own
        .iter()
        .map(|e| {
            e.orders()
                .iter()
                .filter(|o| {
                    o.kind == "construct"
                        && o.subject.is_some_and(fortification)
                        && o.target_pos.is_some_and(|p| on_ring(view, city, radius, p))
                })
                .count()
        })
        .sum();
    standing + ordered >= RING_LAID
}

/// The corners of the ring by which its gates stand: the middle of the sides after them. A side
/// faces each quarter, and one more faces the garrison ground when there is one.
pub(crate) fn ring_gates(view: &View<'_>, city: &City) -> Vec<usize> {
    let mut gates: Vec<usize> = vec![0, 2, 4, 6];
    if let Some(anchor) = garrison_anchor(view, city)
        && let Some((ax, ay)) = view.world.vector(city.pos, anchor)
    {
        // The side whose middle points nearest the garrison: the largest dot product.
        let side = (0..RING_CORNERS)
            .max_by_key(|k| {
                let (dx, dy) = DIRECTIONS[(2 * k + 1) % DIRECTIONS.len()];
                (dx * ax + dy * ay, std::cmp::Reverse(*k))
            })
            .unwrap_or(0);
        if !gates.contains(&side) {
            gates.push(side);
            gates.sort_unstable();
        }
    }
    gates
}

/// The middle of side `k` of the ring (between corners `k` and `k + 1`), `inset` milli-tiles in
/// from the ring (negative: out), and the direction along the side there (× 1000).
pub(crate) fn ring_side(view: &View<'_>, city: &City, k: usize, inset: i64) -> (Pos, (i64, i64)) {
    let radius = ring_radius(view, city);
    let (ax, ay) = DIRECTIONS[(2 * k) % DIRECTIONS.len()];
    let (bx, by) = DIRECTIONS[(2 * k + 2) % DIRECTIONS.len()];
    // The middle of the side lies cos(22.5°) = 924/1000 of the radius out, toward direction
    // 2k + 1.
    let (mx, my) = DIRECTIONS[(2 * k + 1) % DIRECTIONS.len()];
    let out = radius * 924 / 1000 - inset;
    let middle = view
        .world
        .offset(city.pos, mx * out / 1000, my * out / 1000);
    let (sx, sy) = (bx - ax, by - ay);
    let length = integer_sqrt((sx * sx + sy * sy) as u128) as i64;
    (
        middle,
        (sx * 1000 / length.max(1), sy * 1000 / length.max(1)),
    )
}

/// The sites of the ring round `city` of `segment` walls: an octagon at the ring's radius, its
/// stretches on one face of the planet each (a corner beyond a face's edge leaves a gap), gates
/// in the middle of the sides of [`ring_gates`]. Sites that cannot be placed or would shut a
/// way the player uses (as a line's) are left out: the ring has gaps there.
fn ring_sites(view: &View<'_>, city: &City, segment: DefId) -> Vec<LineSite> {
    let world = view.world;
    let radius = ring_radius(view, city);
    let corners: Vec<Pos> = (0..=RING_CORNERS)
        .map(|k| toward(view, city.pos, 2 * k, radius))
        .collect();
    let gates: Vec<(usize, Pos)> = ring_gates(view, city)
        .into_iter()
        .map(|k| (k, ring_side(view, city, k, 0).0))
        .collect();
    let mut sites: Vec<LineSite> = Vec::new();
    let mut seen: BTreeSet<(u8, i32, i32)> = BTreeSet::new();
    let mut stretch: Vec<usize> = Vec::new();
    let mut lay = |stretch: &[usize], sites: &mut Vec<LineSite>| {
        if stretch.len() < 2 {
            return;
        }
        let points: Vec<Pos> = stretch.iter().map(|k| corners[*k]).collect();
        let face = points[0].face;
        let on: Vec<Pos> = gates
            .iter()
            .filter(|(k, p)| p.face == face && stretch.contains(k) && stretch.contains(&(k + 1)))
            .map(|(_, p)| *p)
            .collect();
        if let Ok(laid) = world.line_sites(view.me, segment, &points, &on) {
            for site in laid {
                let tile = (
                    site.pos.face,
                    site.pos.x.div_euclid(1000),
                    site.pos.y.div_euclid(1000),
                );
                if seen.insert(tile) && clear_one(view, &site) {
                    sites.push(site);
                }
            }
        }
    };
    for k in 0..=RING_CORNERS {
        if let Some(&last) = stretch.last()
            && corners[last].face != corners[k].face
        {
            lay(&stretch, &mut sites);
            stretch.clear();
        }
        stretch.push(k);
    }
    lay(&stretch, &mut sites);
    sites
}

/// Rings the capital with `segment` walls (task 248): each of a few builders lays a stretch.
fn ring(plan: &mut Plan<'_>, memory: &mut Memory, segment: DefId, rng: &mut SimRng) -> Outcome {
    let Some(city) = capital(&plan.view).copied() else {
        return Outcome::Impossible;
    };
    let sites = ring_sites(&plan.view, &city, segment);
    if sites.len() < RING_LAID {
        memory
            .blocked
            .insert(segment.0, plan.view.tick + RETRY_TICKS);
        return Outcome::Impossible;
    }
    let mut price: Vec<(DefId, i64)> = Vec::new();
    for site in &sites {
        for (resource, amount) in plan.price(site.subject) {
            match price.iter_mut().find(|(r, _)| *r == resource) {
                Some((_, n)) => *n += amount,
                None => price.push((resource, amount)),
            }
        }
    }
    price.sort();
    if !plan.affordable(&price) {
        plan.lack(&price, false);
        return Outcome::Unaffordable;
    }
    if !plan.decided(segment, &price, memory, rng) {
        return Outcome::Deciding;
    }
    let first = sites[0].pos;
    let mut builders: Vec<(bool, u64, EntityId)> = plan
        .builders(segment)
        .into_iter()
        .filter(|e| e.pos.body == first.body)
        .map(|e| {
            (
                !plan.view.is_idle(e),
                plan.view.distance(e.pos, first),
                e.id,
            )
        })
        .collect();
    builders.sort();
    builders.truncate(RING_BUILDERS.min(plan.orders_left.max(0) as usize));
    if builders.is_empty() {
        return Outcome::Impossible;
    }
    let chunk = sites.len().div_ceil(builders.len());
    for (n, chunk) in sites.chunks(chunk).enumerate() {
        let builder = builders[n].2;
        for (k, site) in chunk.iter().enumerate() {
            let (subject, pos) = (Some(site.subject), Some(site.pos));
            if k == 0 {
                if !plan.order(builder, "construct", subject, None, pos) {
                    return Outcome::Impossible;
                }
            } else {
                plan.order_along(builder, "construct", subject, None, pos);
            }
            let command = plan.out.last_mut().expect("order written");
            command.queue = k > 0;
            command.facing = Some(site.facing);
        }
    }
    memory.decisions.remove(&segment.0);
    plan.pay(&price);
    plan.view.note_planned(segment);
    plan.started += 1;
    Outcome::Ordered
}

/// Serves `Act::Ring`.
pub(crate) fn lay_ring(
    plan: &mut Plan<'_>,
    memory: &mut Memory,
    segment: DefId,
    rng: &mut SimRng,
) -> Outcome {
    ring(plan, memory, segment, rng)
}
