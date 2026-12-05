// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Shallow rivers (task 205): laid after the other planet features, from highland sources
//! downhill to the sea along a drainage tree of the height field, on flat maps and spheres alike.
//!
//! The river rows of a style are found by their terrain's properties, never by a key: a planet
//! terrain feature on the ground layer that is neither buildable nor blocks sight is a river.
//! Its `clumps_min..=clumps_max` are rivers per 65 536 land tiles, `size_min..=size_max` the
//! length of a river in tiles and `start_min_dist` the radius around every start that stays
//! clear. A second such row whose terrain a boat may enter (a movement class that cannot walk
//! the plain) is the wide water near a long river's mouth: rivers of at least its `size_min`
//! tiles widen to two tiles over their last `size_max` tiles (at most a third of the river).

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use rom_rules::{DefId, Layer, MapStyleFeature, RegionKind, Rules};
use rom_sim::SimRng;

/// Sources lie on the upland: above this share of the land by height, so no river rises on a
/// coastal flat. Any upland tile whose way down to the sea is as long as a river may be is a
/// source, so every landmass with an upland of its own has rivers, not just the highest one.
const SOURCE_LOW_PCT: usize = 40;
/// Draws of a source tried per river wanted before giving up.
const ATTEMPTS_PER_RIVER: usize = 40;
/// Land tiles a planet needs before it has a river at all.
const MIN_LAND_FOR_RIVER: usize = 1_024;
/// Shortest stretch of a tributary of its own, in tiles.
const MIN_TRIBUTARY: usize = 4;
/// How far the drainage may stray from the steepest way down: a tile's height for the flood is
/// raised by up to this many typical steps between neighbours, so rivers meander instead of
/// running straight along a gentle, even slope.
const MEANDER_STEPS: i64 = 4;
/// How far a river bed lies below the ground it runs through, on the 0..=255 height scale.
pub(crate) const BED_DEPTH: u8 = 4;

/// The river rows of a map style.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RiverRows<'a> {
    /// The one-tile river.
    pub narrow: &'a MapStyleFeature,
    /// The wide water near the mouth of long rivers, if the style has it.
    pub wide: Option<&'a MapStyleFeature>,
}

/// True when `row` is laid as rivers: a planet terrain on the ground layer that is neither
/// buildable nor blocks sight.
pub(crate) fn is_river_row(rules: &Rules, row: &MapStyleFeature) -> bool {
    row.region_kind == RegionKind::Planet
        && rules
            .terrains
            .get(&row.feature_def_id)
            .is_some_and(|t| t.layer == Layer::Ground && !t.buildable && !t.blocks_los)
}

/// True when a boat may enter `terrain`: some movement class that does not fly and cannot walk
/// `land` moves on it.
fn navigable(rules: &Rules, terrain: DefId, land: DefId) -> bool {
    rules.movement_class_terrain.iter().any(|(class, rows)| {
        let speed = |t: DefId| {
            rows.iter()
                .find(|r| r.terrain_id == t)
                .map_or(0, |r| r.speed_pct)
        };
        !rules.movement_classes.get(class).is_some_and(|c| c.flies)
            && speed(terrain) > 0
            && speed(land) == 0
    })
}

/// The river rows among `rows` (in id order): the first that no boat may enter, and the first
/// a boat may. `None` when the style has no river.
pub(crate) fn river_rows<'a>(
    rules: &Rules,
    rows: &[&'a MapStyleFeature],
    land: DefId,
) -> Option<RiverRows<'a>> {
    let mut sorted: Vec<&MapStyleFeature> = rows
        .iter()
        .copied()
        .filter(|r| is_river_row(rules, r))
        .collect();
    sorted.sort_by_key(|r| r.id);
    let narrow = sorted
        .iter()
        .copied()
        .find(|r| !navigable(rules, r.feature_def_id, land))?;
    let wide = sorted
        .iter()
        .copied()
        .find(|r| navigable(rules, r.feature_def_id, land));
    Some(RiverRows { narrow, wide })
}

/// The tiles a river generator works on, in one dense index order.
pub(crate) struct RiverField<'a> {
    /// The four neighbours of each tile, turning a quarter each step (east, south, west,
    /// north on a face); `None` off a flat map's edge.
    pub neighbours: &'a [[Option<usize>; 4]],
    /// Elevation; ties are broken by tile index.
    pub value: &'a [i64],
    /// Water a river may end in.
    pub sea: &'a [bool],
    /// Ground water drains over (polar ice and space excluded).
    pub ground: &'a [bool],
    /// Ground a river may take: not near a start, not under a node.
    pub open: &'a [bool],
}

/// What the river generator laid.
#[derive(Debug, Default)]
pub(crate) struct Rivers {
    /// Per tile: 0 none, 1 river, 2 wide river.
    pub mark: Vec<u8>,
    /// Each river's own tiles from its source down to its mouth or the river it joins.
    pub courses: Vec<Vec<usize>>,
}

/// Lays rivers on `field`: `land_tiles` sets how many, `rng` is the generator's own source.
pub(crate) fn lay(
    field: &RiverField,
    rows: RiverRows,
    land_tiles: usize,
    rng: &mut SimRng,
) -> Rivers {
    let n = field.value.len();
    let mut rivers = Rivers {
        mark: vec![0; n],
        courses: Vec::new(),
    };
    let row = rows.narrow;
    if land_tiles < MIN_LAND_FOR_RIVER || row.clumps_max <= 0 || row.chance_pct <= 0 {
        return rivers;
    }
    if row.chance_pct < 100 && i64::from(rng.range(0, 100)) >= row.chance_pct {
        return rivers;
    }
    let lo = row.clumps_min.max(0) as u32;
    let rolled = u64::from(rng.range(lo, row.clumps_max.max(i64::from(lo)) as u32 + 1));
    let wanted =
        ((rolled * land_tiles as u64 + 32_768) / 65_536).max(u64::from(rolled > 0)) as usize;

    // Drainage: a priority flood from the coast up over the ground. Every ground tile it
    // reaches drains to the tile it was reached from; pits fill to their spill height. The
    // flood reads each tile a little higher by a draw of its own (the meander).
    let salt = u64::from(rng.next_u32()) << 32 | u64::from(rng.next_u32());
    let meander = meander(field, salt);
    let mut down = vec![usize::MAX; n];
    let mut steps = vec![0_usize; n];
    let mut reached = vec![false; n];
    let mut heap = BinaryHeap::new();
    for (i, seen) in reached.iter_mut().enumerate() {
        if field.sea[i] {
            *seen = true;
            if field.neighbours[i]
                .iter()
                .flatten()
                .any(|&j| field.ground[j])
            {
                heap.push(Reverse((field.value[i], i)));
            }
        }
    }
    let mut highland: Vec<i64> = Vec::new();
    while let Some(Reverse((level, i))) = heap.pop() {
        for &j in field.neighbours[i].iter().flatten() {
            if field.ground[j] && !reached[j] {
                reached[j] = true;
                down[j] = i;
                steps[j] = steps[i] + 1;
                highland.push(field.value[j]);
                heap.push(Reverse(((field.value[j] + meander[j]).max(level), j)));
            }
        }
    }
    if highland.is_empty() {
        return rivers;
    }
    highland.sort_unstable();
    let threshold = highland[highland.len() * SOURCE_LOW_PCT / 100];
    let (min_len, max_len) = (
        row.size_min.max(2) as usize,
        row.size_max.max(row.size_min.max(2)) as usize,
    );
    let mut sources: Vec<usize> = (0..n)
        .filter(|&i| reached[i] && field.ground[i] && field.open[i])
        .filter(|&i| field.value[i] >= threshold && (min_len..=max_len).contains(&steps[i]))
        .collect();
    let mut attempts = wanted * ATTEMPTS_PER_RIVER;
    while rivers.courses.len() < wanted && attempts > 0 && !sources.is_empty() {
        attempts -= 1;
        let at = rng.range(0, sources.len() as u32) as usize;
        let source = sources.swap_remove(at);
        if rivers.mark[source] != 0 {
            continue;
        }
        let Some((course, joins)) = trace(field, &down, &rivers.mark, source, max_len) else {
            continue;
        };
        let long_enough = if joins {
            course.len() >= MIN_TRIBUTARY.max(min_len / 2)
        } else {
            course.len() >= min_len
        };
        if !long_enough || touches_other(field, &rivers.mark, &course, joins) {
            continue;
        }
        for &t in &course {
            rivers.mark[t] = 1;
        }
        if let Some(wide) = rows.wide
            && !joins
            && course.len() >= wide.size_min.max(2) as usize
        {
            widen(field, &down, &mut rivers.mark, &course, wide);
        }
        rivers.courses.push(course);
    }
    rivers
}

/// Per tile, how much higher the drainage flood reads it: up to [`MEANDER_STEPS`] times the
/// typical height step between ground neighbours, drawn from `salt` and the tile index.
fn meander(field: &RiverField, salt: u64) -> Vec<i64> {
    let (mut sum, mut count) = (0_i64, 0_i64);
    for (i, around) in field.neighbours.iter().enumerate() {
        if let Some(j) = around[0].filter(|&j| field.ground[i] && field.ground[j]) {
            sum += (field.value[i] - field.value[j]).abs();
            count += 1;
        }
    }
    let amplitude = (sum / count.max(1)).max(1) * MEANDER_STEPS;
    (0..field.value.len())
        .map(|i| {
            (crate::mix64(salt ^ (i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)) % amplitude as u64)
                as i64
        })
        .collect()
}

/// The course from `source` down the drainage tree: to the sea (`false`) or to the first tile
/// of a river already laid (`true`). `None` when it is longer than `max_len` or leaves open
/// ground.
fn trace(
    field: &RiverField,
    down: &[usize],
    mark: &[u8],
    source: usize,
    max_len: usize,
) -> Option<(Vec<usize>, bool)> {
    let mut course = Vec::new();
    let mut at = source;
    loop {
        if mark[at] != 0 {
            return (!course.is_empty()).then_some((course, true));
        }
        if !field.open[at] || course.len() >= max_len {
            return None;
        }
        course.push(at);
        let next = down[at];
        if next == usize::MAX {
            return None;
        }
        if field.sea[next] {
            return Some((course, false));
        }
        at = next;
    }
}

/// True when the course comes within two steps of a river already laid (rivers keep at least
/// two tiles of land between them), other than over its last tiles where it joins one.
fn touches_other(field: &RiverField, mark: &[u8], course: &[usize], joins: bool) -> bool {
    let free = if joins { 3 } else { 0 };
    course[..course.len() - free.min(course.len())]
        .iter()
        .any(|&t| {
            field.neighbours[t].iter().flatten().any(|&j| {
                mark[j] != 0 || field.neighbours[j].iter().flatten().any(|&k| mark[k] != 0)
            })
        })
}

/// Widens the last tiles of `course` to two tiles of wide river: each takes the neighbour a
/// quarter turn from its way downstream.
fn widen(
    field: &RiverField,
    down: &[usize],
    mark: &mut [u8],
    course: &[usize],
    wide: &MapStyleFeature,
) {
    let stretch = (wide.size_max.max(0) as usize).min(course.len() / 3);
    for k in course.len() - stretch..course.len() {
        let t = course[k];
        mark[t] = 2;
        let next = course.get(k + 1).copied().unwrap_or(down[t]);
        let Some(way) = field.neighbours[t].iter().position(|&j| j == Some(next)) else {
            continue;
        };
        if let Some(side) = field.neighbours[t][(way + 1) % 4]
            && field.open[side]
            && !field.sea[side]
            && mark[side] == 0
        {
            mark[side] = 2;
        }
    }
}

/// Lowers each river's bed below the ground it runs through, never rising downstream; widened
/// tiles beside the course take the bed of the course tile next to them.
pub(crate) fn carve(rivers: &Rivers, neighbours: &[[Option<usize>; 4]], height: &mut [u8]) {
    let mut carved = vec![false; height.len()];
    for course in &rivers.courses {
        let mut level = u8::MAX;
        for &t in course {
            level = level.min(height[t]);
            height[t] = level.saturating_sub(BED_DEPTH);
            carved[t] = true;
        }
    }
    for t in 0..height.len() {
        if rivers.mark[t] != 0 && !carved[t] {
            let lowest = neighbours[t]
                .iter()
                .flatten()
                .filter(|&&j| carved[j])
                .map(|&j| height[j])
                .min();
            if let Some(lowest) = lowest {
                height[t] = lowest;
            }
        }
    }
}
