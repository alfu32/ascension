// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! A universe: star systems on a star map, the bodies on their orbits and the
//! routes between systems. The systems are a region of the real star catalogue
//! (`rom_rules::Star`), in 3D, chosen by the map style's `star_region`: the stars nearest
//! a seeded one, one star, a wedge of galactic longitude sized as a share of the catalogue or
//! the whole catalogue (tasks 89, 109). Integer arithmetic only; the same request always yields
//! the same universe.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use rom_geo::SurfacePos;
use rom_rules::{
    BodyKind, DefId, FeaturePattern, MAX_STAR_MAP_RADIUS, MapStyle, MapStyleFeature,
    PLANET_N_RANGE, RegionKind, Rules, Star, StarRegion,
};
use rom_sim::SimRng;

use crate::{
    MapGenError, SpherePlanet, SphereRequest, expand_planet, generate_sphere, mix64, pick_base,
};
pub use rom_sim::DormantSurface;

/// Golden angle in millidegrees: successive orbits never line up.
const GOLDEN_MDEG: i64 = 137_508;
/// Full turn in millidegrees.
const TURN_MDEG: i64 = 360_000;
/// Star map layouts tried before the most balanced one is kept.
const ATTEMPTS: u64 = 64;
/// Layouts tried for a wedge or the whole catalogue: the homes' surroundings vary more among
/// hundreds of mostly empty systems, so fewer layouts pass the fairness checks.
const WIDE_ATTEMPTS: u64 = 256;
/// Routes counted from a home system when its resource-body value is measured.
pub const FAIR_HOPS: u32 = 2;
/// The poorest home system must reach this share of the richest one's value.
pub const FAIR_VALUE_PCT: i64 = 80;
/// Most systems a nearest-stars region asks for: more than the catalogue holds (745), so the
/// whole catalogue may be taken this way too.
const MAX_SYSTEMS: i64 = 1024;
/// Most planets of a Solar system (every home planet and the others): its outermost orbit stays
/// within an `i32` radius.
const MAX_SOLAR_PLANETS: i64 = 16;
/// Most bodies orbiting one star.
const MAX_ORBITS: i64 = 64;
/// Neighbours whose distances measure a star's local density: three in a nearest-stars region;
/// more in a wedge or the whole catalogue, where a star on the rim of the region has close
/// neighbours on one side only and few systems within two routes.
const REACH_NEIGHBOURS: usize = 3;
const WIDE_REACH_NEIGHBOURS: usize = 8;
/// Home-system candidates are stars whose local density is within this band of the region's median,
/// in percent, so no player starts in an outlier.
const HOME_BAND_PCT: (i64, i64) = (70, 135);
/// Placements of the home systems tried; the fairest, then the widest apart, is kept.
const HOME_TRIALS: usize = 24;
/// The two shortest routes of the poorest home system must reach this share of the richest one's.
pub const FAIR_NEAR_PCT: i64 = 70;
/// A route passes at least this far (map units) from every other system.
const ROUTE_CLEARANCE: i64 = 40;
/// Fewest systems of the star cluster a home system stands in (task 163): until the galactic
/// tier a player's ships jump only between the systems of its own cluster, so a home needs room
/// around it. Counted along the routes inside the cluster.
pub const HOME_CLUSTER_MIN_SYSTEMS: usize = 3;
/// A player's share of its home cluster beyond its home system, in systems' worth of the style's
/// contents at the middle of its per-system ranges: the other systems of the smallest home
/// cluster. Never more than the region holds per player.
pub const SHARE_SYSTEMS: i64 = HOME_CLUSTER_MIN_SYSTEMS as i64 - 1;

/// What to generate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UniverseRequest {
    /// The `map_style` definition to follow.
    pub style: DefId,
    /// Seed; the same request always yields the same universe.
    pub seed: u64,
    /// The faction of each player, in player order.
    pub player_factions: Vec<DefId>,
}

/// One star system on the star map (`star_system` row).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StarSystem {
    /// Id, 1-based; equals the index in [`Universe::systems`] plus one.
    pub id: u32,
    /// The star's name from the catalogue.
    pub name: String,
    /// Star map position, abstract units: equatorial frame with the Sun at 0,0,0.
    pub x: i32,
    /// Star map position, abstract units.
    pub y: i32,
    /// Star map position, abstract units; toward the north celestial pole.
    pub z: i32,
    /// The catalogue star (`star.id`) this system is; `None` for the celestial home.
    pub star: Option<u32>,
    /// The star's constellation, for labels.
    pub constellation: String,
    /// The star's cluster (`star_cluster.id`, task 162); `None` for the celestial home.
    pub cluster: Option<u32>,
}

/// A star, habitable planet or resource body (`body` row).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Body {
    /// Id, 1-based; equals the index in [`Universe::bodies`] plus one.
    pub id: u32,
    /// The system the body belongs to.
    pub system_id: u32,
    /// Star, habitable or resource.
    pub kind: BodyKind,
    /// Name: the star's, "<star> II" for a planet, "<star> belt" or "<planet> moon" for a
    /// resource body.
    pub name: String,
    /// Distance from the star in system units; 0 for the star.
    pub orbit_radius: i32,
    /// Position on the orbit, 0..360000 millidegrees.
    pub orbit_angle_mdeg: i32,
    /// Cube face size; habitable planets only.
    pub n: Option<u32>,
    /// The race whose players start here; home planets only.
    pub home_race: Option<DefId>,
    /// The node a resource body yields; resource bodies only.
    pub node_entity_type: Option<DefId>,
}

/// A route between two systems (`route` row), `system_a < system_b`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Route {
    /// Lower system id.
    pub system_a: u32,
    /// Higher system id.
    pub system_b: u32,
    /// Integer star map distance.
    pub length: i32,
}

/// A generated universe.
///
/// Home planets are generated eagerly (they hold the starts); every other
/// habitable planet is kept as a recipe and generated on demand by
/// [`Universe::expand`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Universe {
    /// The map style the universe follows.
    pub style: DefId,
    /// Star systems in id order.
    pub systems: Vec<StarSystem>,
    /// Bodies in id order, grouped by system: the star, then bodies by orbit.
    pub bodies: Vec<Body>,
    /// Routes ordered by `(system_a, system_b)`.
    pub routes: Vec<Route>,
    /// Constellation stick-figure lines between systems of this match, `a < b`, in order.
    pub figure: Vec<(u32, u32)>,
    /// The sphere request of every habitable body, keyed by body id.
    pub recipes: BTreeMap<u32, SphereRequest>,
    /// Generated planets keyed by body id: the home planets.
    pub planets: BTreeMap<u32, SpherePlanet>,
    /// One start per player, in player order: home planet body id and tile centre.
    pub starts: Vec<(u32, SurfacePos)>,
    /// The dormant surface of every resource body, keyed by body id (task 77): made before
    /// play, shown and simulated only once an ascended player brings the body to life.
    pub dormant: BTreeMap<u32, DormantSurface>,
    /// Bodies added to the systems of home clusters short of their share (task 163), by system.
    /// A record of the generation; not hashed (the bodies are).
    pub top_ups: Vec<TopUp>,
    /// Layout attempts the generator made before this one passed (task 163's report); not hashed.
    pub attempts: u32,
}

/// One home system's share in the fairness measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HomeShare {
    /// The race at home in this system.
    pub race: DefId,
    /// The home system.
    pub system: u32,
    /// Habitable planets in the home system.
    pub habitable: u32,
    /// Summed `et_node.income` of resource bodies within [`FAIR_HOPS`] routes,
    /// not counting other races' home systems.
    pub value: i64,
    /// Summed length of the home system's two shortest routes, map units.
    pub near: i64,
    /// The systems of its home cluster (task 163): the systems of its star cluster it reaches
    /// along routes inside that cluster, itself included.
    pub cluster_systems: u32,
    /// Home systems in that home cluster, this one included.
    pub cluster_homes: u32,
    /// Habitable planets of the home cluster besides the home planets.
    pub cluster_habitable: u32,
    /// Resource bodies of the home cluster.
    pub cluster_bodies: u32,
    /// Summed `et_node.income` of the home cluster's resource bodies.
    pub cluster_value: i64,
}

/// Bodies added to one system of a home cluster short of its share (task 163).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopUp {
    /// The system.
    pub system: u32,
    /// Habitable planets added.
    pub planets: u32,
    /// Resource bodies added.
    pub bodies: u32,
}

/// Component labels of the systems joined by routes within one star cluster, indexed by system
/// id − 1: the lowest system id of each component. A system without a cluster stands alone.
pub fn cluster_components(clusters: &[Option<u32>], routes: &[(u32, u32)]) -> Vec<u32> {
    let mut label: Vec<u32> = (1..=clusters.len() as u32).collect();
    fn root(label: &mut [u32], mut v: u32) -> u32 {
        while label[v as usize - 1] != v {
            let up = label[label[v as usize - 1] as usize - 1];
            label[v as usize - 1] = up;
            v = up;
        }
        v
    }
    for &(a, b) in routes {
        let (ca, cb) = (clusters[a as usize - 1], clusters[b as usize - 1]);
        if ca.is_none() || ca != cb {
            continue;
        }
        let (ra, rb) = (root(&mut label, a), root(&mut label, b));
        let (low, high) = (ra.min(rb), ra.max(rb));
        label[high as usize - 1] = low;
    }
    (1..=clusters.len() as u32)
        .map(|v| root(&mut label, v))
        .collect()
}

/// The share of a home cluster (task 163) holding `homes` of the `total` home systems of a
/// match whose region holds `others` systems besides the homes: habitable planets besides the
/// homes and resource bodies, rounded up. Each home's share is [`SHARE_SYSTEMS`] systems' worth
/// of the style's contents, never more than the region holds per home.
pub fn cluster_share(style: &MapStyle, homes: i64, total: i64, others: i64) -> (i64, i64) {
    let total = total.max(1);
    let systems = (SHARE_SYSTEMS * total).min(others.max(0));
    let share = |lo: i64, hi: i64| {
        let num = homes * systems * (lo + hi).max(0);
        let den = 2 * total;
        (num + den - 1) / den
    };
    (
        share(
            style.habitable_per_system_min,
            style.habitable_per_system_max,
        ),
        share(
            style.resource_bodies_per_system_min,
            style.resource_bodies_per_system_max,
        ),
    )
}

/// `low` held by `per_low` homes against `high` held by `per_high`, per home, within `pct`
/// percent.
fn within_pct(low: i64, per_low: i64, high: i64, per_high: i64, pct: i64) -> bool {
    low * per_high.max(1) * 100 >= high * per_low.max(1) * pct
}

/// Least amount `homes` must hold to stay within `pct` percent of `high` held by `per_high`.
fn fair_floor(high: i64, per_high: i64, homes: i64, pct: i64) -> i64 {
    let den = 100 * per_high.max(1);
    (high * homes * pct + den - 1) / den
}

type Point = (i64, i64, i64);
/// How good a home placement is, smaller is better: spread of local reach in tens of percent,
/// then the gap between homes, widest first.
type HomeKey = (i64, std::cmp::Reverse<i64>);

fn pick(rng: &mut SimRng, lo: i64, hi: i64) -> i64 {
    lo + i64::from(rng.range(0, (hi - lo + 1) as u32))
}

fn dist2(a: Point, b: Point) -> i64 {
    (a.0 - b.0).pow(2) + (a.1 - b.1).pow(2) + (a.2 - b.2).pow(2)
}

fn isqrt(v: i64) -> i64 {
    (v.max(0) as u64).isqrt() as i64
}

/// Squared distance from `c` to the segment `ab`.
fn segment_dist2(a: Point, b: Point, c: Point) -> i64 {
    let len2 = dist2(a, b);
    let (ab, ac) = (
        [b.0 - a.0, b.1 - a.1, b.2 - a.2],
        [c.0 - a.0, c.1 - a.1, c.2 - a.2],
    );
    let t = ab[0] * ac[0] + ab[1] * ac[1] + ab[2] * ac[2];
    if len2 == 0 || t <= 0 {
        dist2(a, c)
    } else if t >= len2 {
        dist2(b, c)
    } else {
        let x = [
            i128::from(ab[1]) * i128::from(ac[2]) - i128::from(ab[2]) * i128::from(ac[1]),
            i128::from(ab[2]) * i128::from(ac[0]) - i128::from(ab[0]) * i128::from(ac[2]),
            i128::from(ab[0]) * i128::from(ac[1]) - i128::from(ab[1]) * i128::from(ac[0]),
        ];
        ((x[0] * x[0] + x[1] * x[1] + x[2] * x[2]) / i128::from(len2)) as i64
    }
}

fn knobs_ok(style: &MapStyle) -> bool {
    let pairs = [
        (style.systems_min, style.systems_max),
        (
            style.habitable_per_system_min,
            style.habitable_per_system_max,
        ),
        (
            style.resource_bodies_per_system_min,
            style.resource_bodies_per_system_max,
        ),
    ];
    pairs.iter().all(|&(lo, hi)| 0 <= lo && lo <= hi)
        && style.habitable_per_system_max + style.resource_bodies_per_system_max <= MAX_ORBITS
        && style.systems_max <= MAX_SYSTEMS
        && 1 <= style.region_max_den
        && style.region_max_den <= style.region_min_den
        && style.planet_n_min <= style.planet_n_median
        && style.planet_n_median <= style.planet_n_max
        && PLANET_N_RANGE.contains(&style.planet_n_min)
        && PLANET_N_RANGE.contains(&style.planet_n_max)
        && style.route_extra_pct >= 0
        && (1..=MAX_STAR_MAP_RADIUS).contains(&style.star_map_radius)
}

fn star_point(s: &Star) -> Point {
    (s.x, s.y, s.z)
}

/// A connected region of the catalogue: `count` stars nearest a seeded centre star (ties by
/// id), none farther from the centre than `radius`. `None` when the catalogue cannot supply it.
fn choose_region<'a>(
    rng: &mut SimRng,
    rules: &'a Rules,
    count: usize,
    radius: i64,
) -> Option<Vec<&'a Star>> {
    let all: Vec<&Star> = rules.stars.values().collect();
    if all.len() < count || count == 0 {
        return None;
    }
    let centre = star_point(all[rng.range(0, all.len() as u32) as usize]);
    let mut ranked: Vec<(i64, u32, &Star)> = all
        .iter()
        .map(|&s| (dist2(star_point(s), centre), s.id, s))
        .collect();
    ranked.sort_unstable_by_key(|&(d, id, _)| (d, id));
    ranked.truncate(count);
    (ranked[count - 1].0 <= radius * radius).then(|| ranked.into_iter().map(|r| r.2).collect())
}

/// Sum of the distances from each point to its `k` nearest neighbours: how crowded its
/// surroundings are.
fn local_reach(pts: &[Point], k: usize) -> Vec<i64> {
    pts.iter()
        .enumerate()
        .map(|(i, &p)| {
            let mut d: Vec<i64> = pts
                .iter()
                .enumerate()
                .filter(|&(j, _)| j != i)
                .map(|(_, &q)| isqrt(dist2(p, q)))
                .collect();
            d.sort_unstable();
            d.iter().take(k).sum()
        })
        .collect()
}

/// Home systems among the region's stars so every player starts with a comparable
/// neighbourhood: candidates are stars whose local reach is near the region's median, and of
/// several farthest-point placements the one with the smallest spread of reach, then the widest
/// gap between homes, wins. Only `eligible` stars are candidates (task 163: those of a star
/// cluster with room for a home). Returns region indices in increasing order; fewer than
/// `homes` when too few stars are eligible.
fn place_homes(
    rng: &mut SimRng,
    pts: &[Point],
    homes: usize,
    neighbours: usize,
    eligible: &[bool],
) -> Vec<usize> {
    let reach = local_reach(pts, neighbours);
    let mut sorted = reach.clone();
    sorted.sort_unstable();
    let median = sorted[sorted.len() / 2];
    let mut pool: Vec<usize> = (0..pts.len())
        .filter(|&i| {
            eligible[i]
                && reach[i] * 100 >= median * HOME_BAND_PCT.0
                && reach[i] * 100 <= median * HOME_BAND_PCT.1
        })
        .collect();
    if pool.len() < homes {
        pool = (0..pts.len()).filter(|&i| eligible[i]).collect();
    }
    if pool.len() < homes || homes == 0 {
        return Vec::new();
    }
    let mut best: Option<(HomeKey, Vec<usize>)> = None;
    for _ in 0..HOME_TRIALS {
        let mut chosen = vec![pool[rng.range(0, pool.len() as u32) as usize]];
        while chosen.len() < homes {
            let next = pool
                .iter()
                .copied()
                .filter(|i| !chosen.contains(i))
                .max_by_key(|&i| {
                    let near = chosen
                        .iter()
                        .map(|&c| dist2(pts[c], pts[i]))
                        .min()
                        .unwrap_or(0);
                    (near, std::cmp::Reverse(i))
                })
                .expect("the pool holds at least as many stars as homes");
            chosen.push(next);
        }
        chosen.sort_unstable();
        let low = chosen.iter().map(|&i| reach[i]).min().unwrap_or(0);
        let high = chosen.iter().map(|&i| reach[i]).max().unwrap_or(0);
        let spread = (high - low) * 100 / high.max(1);
        let gap = chosen
            .iter()
            .enumerate()
            .flat_map(|(a, &i)| chosen[a + 1..].iter().map(move |&j| (i, j)))
            .map(|(i, j)| dist2(pts[i], pts[j]))
            .min()
            .unwrap_or(0);
        let key = (spread / 10, std::cmp::Reverse(gap));
        if best.as_ref().is_none_or(|(k, _)| key < *k) {
            best = Some((key, chosen));
        }
    }
    best.map(|(_, c)| c).unwrap_or_default()
}

fn weighted_kind(rng: &mut SimRng, rows: &[&MapStyleFeature]) -> DefId {
    let total: i64 = rows.iter().map(|r| r.chance_pct.max(0)).sum();
    let mut roll = i64::from(rng.range(0, total as u32));
    for row in rows {
        let weight = row.chance_pct.max(0);
        if roll < weight {
            return row.feature_def_id;
        }
        roll -= weight;
    }
    rows[rows.len() - 1].feature_def_id
}

/// Node types of one system's resource bodies; a home system first receives
/// `clumps_min` of every `per_player` kind (never more than the style's maximum).
fn resource_kinds(
    rng: &mut SimRng,
    style: &MapStyle,
    rows: &[&MapStyleFeature],
    home: bool,
) -> Vec<DefId> {
    let mut count = pick(
        rng,
        style.resource_bodies_per_system_min,
        style.resource_bodies_per_system_max,
    ) as usize;
    let mut kinds = Vec::new();
    if home {
        for row in rows
            .iter()
            .filter(|r| r.pattern == FeaturePattern::PerPlayer)
        {
            for _ in 0..row.clumps_min.max(0) {
                kinds.push(row.feature_def_id);
            }
        }
        kinds.truncate(style.resource_bodies_per_system_max as usize);
        count = count.max(kinds.len());
    }
    kinds.truncate(count);
    while kinds.len() < count {
        kinds.push(weighted_kind(rng, rows));
    }
    kinds
}

/// Share of resource bodies that circle a habitable planet as moons, in percent.
const MOON_PCT: u32 = 40;
/// Most moons of one planet.
const MOONS_PER_PLANET: u8 = 2;
/// Tiles of the system plane from a planet to its first moon (the simulation lays a system out
/// within [`PLANE_TILES`] tiles), plus up to [`MOON_SPREAD_TILES`] more.
const MOON_TILES: i64 = 10;
const MOON_SPREAD_TILES: u32 = 3;
/// Tiles from the star to the outermost orbit in the simulation's layout.
const PLANE_TILES: i64 = 240;
/// Innermost orbit radius in system units, and its seeded spread.
const INNER_ORBIT: i64 = 1500;
const INNER_SPREAD: u32 = 500;
/// Each orbit is this many percent of the previous one, plus a seeded spread (140..=190).
const RATIO_PCT: i64 = 140;
const RATIO_SPREAD: u32 = 51;
/// Angle between a moon and its planet in millidegrees; less than the clearance of any two
/// other bodies, so a moon is told from its neighbours by position alone.
pub const MOON_ANGLE_MDEG: i64 = 600;
/// Largest angular clearance bodies other than moons keep from one another.
const CLEARANCE_MDEG: i64 = 5000;

/// What orbits one star and how it is arranged, before any radius is chosen: planets by size
/// outward (small and rocky near the star), a belt of resource bodies in one orbit slot, and
/// resource bodies that circle a planet as moons.
#[derive(Clone)]
struct Arrangement {
    /// Habitable planets from the star outward: face size and, for a home planet, its place
    /// among the races whose homes the system holds.
    planets: Vec<(u32, Option<usize>)>,
    /// Orbit slot (counted from the star) the belt takes, when any body belongs to it.
    belt_slot: Option<usize>,
    /// Resource bodies and the planet each circles; `None` for belt bodies.
    resources: Vec<(DefId, Option<usize>)>,
}

impl Arrangement {
    /// Arranges `planets` and resource bodies of `kinds`; every home planet first takes
    /// `home_moons` as its own moons (at most [`MOONS_PER_PLANET`]).
    fn new(
        rng: &mut SimRng,
        mut planets: Vec<(u32, Option<usize>)>,
        kinds: Vec<DefId>,
        home_moons: &[DefId],
    ) -> Self {
        planets.sort_by_key(|&(n, home)| (n, home.is_none(), home));
        let mut moons = vec![0u8; planets.len()];
        let mut resources = Vec::new();
        let homes: Vec<usize> = (0..planets.len())
            .filter(|&p| planets[p].1.is_some())
            .collect();
        for p in homes {
            for &kind in home_moons.iter().take(usize::from(MOONS_PER_PLANET)) {
                moons[p] += 1;
                resources.push((kind, Some(p)));
            }
        }
        for kind in kinds {
            let open: Vec<usize> = (0..planets.len())
                .filter(|&p| moons[p] < MOONS_PER_PLANET)
                .collect();
            let parent = (rng.range(0, 100) < MOON_PCT && !open.is_empty())
                .then(|| open[rng.range(0, open.len() as u32) as usize]);
            if let Some(p) = parent {
                moons[p] += 1;
            }
            resources.push((kind, parent));
        }
        let belt_slot = resources
            .iter()
            .any(|r| r.1.is_none())
            .then(|| rng.range(0, planets.len() as u32 + 1) as usize);
        Self {
            planets,
            belt_slot,
            resources,
        }
    }

    /// The arrangement of a system topped up for its home cluster (task 163): planets by size
    /// outward, and every resource body in a belt beyond the outermost planet, where the orbit
    /// is widest, so the added bodies keep clear of one another and no moon has to squeeze
    /// beside an inner planet.
    fn topped_up(mut planets: Vec<(u32, Option<usize>)>, kinds: Vec<DefId>) -> Self {
        planets.sort_by_key(|&(n, home)| (n, home.is_none(), home));
        let belt_slot = (!kinds.is_empty()).then_some(planets.len());
        Self {
            planets,
            belt_slot,
            resources: kinds.into_iter().map(|k| (k, None)).collect(),
        }
    }

    /// The bodies of the system with radii growing geometrically from the star, ids and names
    /// left for the caller, each with its place among the system's homes; a home planet's race
    /// is `races[its place]`.
    fn orbits(&self, rng: &mut SimRng, races: &[DefId]) -> Vec<(Body, Option<usize>)> {
        let slots = self.planets.len() + usize::from(self.belt_slot.is_some());
        let mut radii = Vec::with_capacity(slots);
        let mut radius = INNER_ORBIT + i64::from(rng.range(0, INNER_SPREAD));
        for _ in 0..slots {
            radii.push(radius);
            radius = radius * (RATIO_PCT + i64::from(rng.range(0, RATIO_SPREAD))) / 100;
        }
        let mut planet_radii = Vec::new();
        let mut belt_radius = 0;
        let mut next = radii.iter();
        for slot in 0..slots {
            let r = *next.next().expect("one radius per slot");
            if Some(slot) == self.belt_slot {
                belt_radius = r;
            } else {
                planet_radii.push(r);
            }
        }
        let count = (self.planets.len() + self.resources.len()) as i64;
        let clearance = CLEARANCE_MDEG.min(TURN_MDEG / (4 * count.max(1)));
        let clear = |angles: &[i64], angle: i64| {
            angles.iter().all(|&a| {
                let d = (angle - a).rem_euclid(TURN_MDEG);
                d.min(TURN_MDEG - d) >= clearance
            })
        };
        let mut angles: Vec<i64> = Vec::new();
        let spot = |angles: &mut Vec<i64>, want: i64| {
            let mut angle = want.rem_euclid(TURN_MDEG);
            while !clear(angles, angle) {
                angle = (angle + clearance) % TURN_MDEG;
            }
            angles.push(angle);
            angle
        };
        let start = i64::from(rng.range(0, TURN_MDEG as u32));
        let mut out = Vec::new();
        let mut planet_angle = Vec::new();
        for (i, &(n, home)) in self.planets.iter().enumerate() {
            let jitter = i64::from(rng.range(0, 6001)) - 3000;
            let angle = spot(&mut angles, start + i as i64 * GOLDEN_MDEG + jitter);
            planet_angle.push(angle);
            out.push((
                Body {
                    id: 0,
                    system_id: 0,
                    kind: BodyKind::Habitable,
                    name: String::new(),
                    orbit_radius: planet_radii[i] as i32,
                    orbit_angle_mdeg: angle as i32,
                    n: Some(n),
                    home_race: home.and_then(|h| races.get(h).copied()),
                    node_entity_type: None,
                },
                home,
            ));
        }
        let belt_start = i64::from(rng.range(0, TURN_MDEG as u32));
        let width = belt_radius / 6;
        let mut seen: BTreeSet<i64> = planet_radii.iter().copied().collect();
        let mut belt_n = 0;
        let mut moon_n = vec![0usize; self.planets.len()];
        let plane = |radii: &[i64]| radii.iter().copied().max().unwrap_or(0);
        // The outermost orbit decides the simulation's tile scale; moons never extend it.
        let mut belt_radii = Vec::new();
        for &(_, parent) in &self.resources {
            if parent.is_none() {
                let mut r = belt_radius - width / 2 + i64::from(rng.range(0, width.max(1) as u32));
                while !seen.insert(r) {
                    r += 1;
                }
                belt_radii.push(r);
            }
        }
        let outer = plane(&planet_radii).max(plane(&belt_radii)).max(1);
        let scale = ((outer + PLANE_TILES - 1) / PLANE_TILES).max(1);
        let outermost_planet = planet_radii
            .iter()
            .position(|&r| r == plane(&planet_radii))
            .filter(|_| plane(&planet_radii) >= plane(&belt_radii));
        for &(kind, parent) in &self.resources {
            let (radius, angle) = match parent {
                None => {
                    let r = belt_radii[belt_n];
                    let angle = spot(&mut angles, belt_start + belt_n as i64 * GOLDEN_MDEG);
                    belt_n += 1;
                    (r, angle)
                }
                Some(p) => {
                    let m = moon_n[p];
                    moon_n[p] += 1;
                    let reach = (MOON_TILES + i64::from(rng.range(0, MOON_SPREAD_TILES))) * scale;
                    // The outermost planet's moons lie inside its orbit, the others' outside
                    // and then inside, so a moon never extends the system.
                    let offset = match (outermost_planet == Some(p), m) {
                        (true, m) => -reach * (m as i64 + 1),
                        (false, 0) => reach,
                        (false, _) => -reach,
                    };
                    let sign = if m == 0 { 1 } else { -1 };
                    let mut r = planet_radii[p] + offset;
                    while !seen.insert(r) {
                        r += 1;
                    }
                    (
                        r,
                        (planet_angle[p] + sign * MOON_ANGLE_MDEG).rem_euclid(TURN_MDEG),
                    )
                }
            };
            out.push((
                Body {
                    id: 0,
                    system_id: 0,
                    kind: BodyKind::Resource,
                    name: String::new(),
                    orbit_radius: radius as i32,
                    orbit_angle_mdeg: angle as i32,
                    n: None,
                    home_race: None,
                    node_entity_type: Some(kind),
                },
                None,
            ));
        }
        out.sort_by_key(|(b, _)| (b.orbit_radius, b.orbit_angle_mdeg));
        out
    }
}

struct Layout {
    systems: Vec<StarSystem>,
    bodies: Vec<Body>,
    routes: Vec<Route>,
    figure: Vec<(u32, u32)>,
    /// The home group (index into the request's homes) of every home planet, by body id.
    homes: BTreeMap<u32, usize>,
    /// Bodies added to home clusters short of their share (task 163).
    top_ups: Vec<TopUp>,
}

/// Appends the bodies of one system (`orbits` already named) with their ids, recording which
/// home group each home planet belongs to: `groups[its place]`.
fn push_orbits(
    bodies: &mut Vec<Body>,
    homes: &mut BTreeMap<u32, usize>,
    system: u32,
    orbits: Vec<(Body, Option<usize>)>,
    groups: &[usize],
) {
    for (mut body, home) in orbits {
        body.id = bodies.len() as u32 + 1;
        body.system_id = system;
        if let Some(group) = home.and_then(|h| groups.get(h)) {
            homes.insert(body.id, *group);
        }
        bodies.push(body);
    }
}

/// Names the bodies of one system in orbit order (see [`name_bodies`]), keeping their home places.
fn named(star: &str, orbits: Vec<(Body, Option<usize>)>) -> Vec<(Body, Option<usize>)> {
    let (mut list, places): (Vec<Body>, Vec<Option<usize>>) = orbits.into_iter().unzip();
    name_bodies(star, &mut list);
    list.into_iter().zip(places).collect()
}

/// May the route `a`-`b` join the map? It passes clear of every other system and, unless
/// `lune` is false, no system lies nearer to both ends than they are to each other (the relative
/// neighbourhood rule: only real neighbours are joined).
fn can_add(
    edges: &BTreeSet<(u32, u32)>,
    pos: &[Point],
    a: u32,
    b: u32,
    clearance: i64,
    lune: bool,
) -> bool {
    let (pa, pb) = (pos[a as usize - 1], pos[b as usize - 1]);
    let ab = dist2(pa, pb);
    !edges.contains(&(a.min(b), a.max(b)))
        && pos.iter().enumerate().all(|(i, &p)| {
            let id = i as u32 + 1;
            // The cheap neighbourhood test first: on a large map it refuses most candidates.
            id == a
                || id == b
                || (!(lune && dist2(pa, p).max(dist2(pb, p)) < ab)
                    && segment_dist2(pa, pb, p) >= clearance * clearance)
        })
}

/// A spanning tree of the nearest pairs, then routes so every home system has two (with more
/// than two systems), then the shortest extra routes between real neighbours.
fn connect(pos: &[Point], homes: usize, extra_pct: i64, clearance: i64) -> Option<Vec<Route>> {
    let k = pos.len() as u32;
    let mut candidates: Vec<(i64, u32, u32)> = Vec::new();
    for a in 1..=k {
        for b in a + 1..=k {
            candidates.push((dist2(pos[a as usize - 1], pos[b as usize - 1]), a, b));
        }
    }
    candidates.sort_unstable();
    let mut parent: Vec<u32> = (0..=k).collect();
    fn root(parent: &mut [u32], mut v: u32) -> u32 {
        while parent[v as usize] != v {
            parent[v as usize] = parent[parent[v as usize] as usize];
            v = parent[v as usize];
        }
        v
    }
    let mut edges = BTreeSet::new();
    for &(_, a, b) in &candidates {
        let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
        if ra != rb {
            parent[ra as usize] = rb;
            edges.insert((a, b));
        }
    }
    let tree = edges.len();
    let degree = |edges: &BTreeSet<(u32, u32)>, s: u32| {
        edges.iter().filter(|&&(a, b)| a == s || b == s).count()
    };
    if k > 2 {
        for home in 1..=homes as u32 {
            while degree(&edges, home) < 2 {
                let next = candidates
                    .iter()
                    .filter(|&&(_, a, b)| a == home || b == home)
                    .find(|&&(_, a, b)| can_add(&edges, pos, a, b, clearance, false))?;
                edges.insert((next.1, next.2));
            }
        }
    }
    let target = (tree as i64 * extra_pct + 50) / 100;
    for &(_, a, b) in &candidates {
        if (edges.len() - tree) as i64 >= target {
            break;
        }
        if can_add(&edges, pos, a, b, clearance, true) {
            edges.insert((a, b));
        }
    }
    Some(
        edges
            .into_iter()
            .map(|(a, b)| Route {
                system_a: a,
                system_b: b,
                length: isqrt(dist2(pos[a as usize - 1], pos[b as usize - 1])).max(1) as i32,
            })
            .collect(),
    )
}

/// Roman numeral of a small positive number: the planets of a system in orbit order.
fn roman(mut n: u32) -> String {
    const DIGITS: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (value, text) in DIGITS {
        while n >= value {
            out.push_str(text);
            n -= value;
        }
    }
    out
}

/// Names the bodies of one system, in orbit order: planets "<star> II", resource bodies
/// "<star> belt" or, beside a planet, "<planet> moon"; a second of a kind gets a letter.
fn name_bodies(star: &str, bodies: &mut [Body]) {
    let mut planets: Vec<(i32, i32, String)> = Vec::new();
    let mut numeral = 0;
    for b in bodies.iter_mut().filter(|b| b.kind == BodyKind::Habitable) {
        numeral += 1;
        b.name = format!("{star} {}", roman(numeral));
        planets.push((b.orbit_radius, b.orbit_angle_mdeg, b.name.clone()));
    }
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    for b in bodies.iter_mut().filter(|b| b.kind == BodyKind::Resource) {
        let host = planets.iter().find(|(_, angle, _)| {
            let d = (b.orbit_angle_mdeg - angle).rem_euclid(TURN_MDEG as i32);
            d.min(TURN_MDEG as i32 - d) <= MOON_ANGLE_MDEG as i32
        });
        let base = match host {
            Some((_, _, planet)) => format!("{planet} moon"),
            None => format!("{star} belt"),
        };
        let seen = counts.entry(base.clone()).or_insert(0);
        b.name = match *seen {
            0 => base,
            n => format!("{base} {}", char::from(b'a' + n as u8)),
        };
        *seen += 1;
    }
}

/// How many stars a wedge region of `style` takes from a catalogue of `n`: from 1/`region_min_den`
/// of them (rounded up) to 1/`region_max_den` (rounded down), at least one (task 109).
pub fn wedge_size(style: &MapStyle, n: usize) -> (usize, usize) {
    let den = |d: i64| usize::try_from(d.max(1)).unwrap_or(usize::MAX);
    let hi = (n / den(style.region_max_den)).clamp(n.min(1), n);
    let lo = n.div_ceil(den(style.region_min_den)).clamp(n.min(1), hi);
    (lo, hi)
}

/// The catalogue stars a wedge region takes (task 109), in id order: with the stars ordered by
/// galactic longitude seen from the Sun (ties by id), a random star and the ones after it,
/// around the circle, up to a random count within [`wedge_size`]. Each layout attempt draws its
/// own from its seeded generator, as a nearest region draws its centre.
fn wedge_stars<'a>(rng: &mut SimRng, rules: &'a Rules, style: &MapStyle) -> Vec<&'a Star> {
    let mut ring: Vec<&Star> = rules.stars.values().collect();
    if ring.is_empty() {
        return ring;
    }
    ring.sort_by_key(|s| (s.glon_mdeg, s.id));
    let (lo, hi) = wedge_size(style, ring.len());
    let count = pick(rng, lo as i64, hi as i64) as usize;
    let first = rng.range(0, ring.len() as u32) as usize;
    let mut region: Vec<&Star> = (0..count).map(|i| ring[(first + i) % ring.len()]).collect();
    region.sort_by_key(|s| s.id);
    region
}

fn layout(
    rng: &mut SimRng,
    rules: &Rules,
    style: &MapStyle,
    races: &[DefId],
    rows: &[&MapStyleFeature],
) -> Option<Layout> {
    let homes = races.len();
    let region = match style.star_region {
        StarRegion::Nearest => {
            let total = (pick(rng, style.systems_min, style.systems_max) as usize).max(homes);
            choose_region(rng, rules, total, style.star_map_radius)?
        }
        StarRegion::Single => return solar_layout(rng, rules, style, races, rows),
        StarRegion::Wedge => wedge_stars(rng, rules, style),
        StarRegion::All => rules.stars.values().collect(),
    };
    let k = region.len();
    if k < homes {
        return None;
    }
    let pts: Vec<Point> = region.iter().map(|s| star_point(s)).collect();
    let neighbours = match style.star_region {
        StarRegion::Wedge | StarRegion::All => WIDE_REACH_NEIGHBOURS,
        StarRegion::Nearest | StarRegion::Single => REACH_NEIGHBOURS,
    };
    // Task 163: a home stands only in a star cluster of which the region holds enough systems.
    let mut in_region: BTreeMap<u32, usize> = BTreeMap::new();
    for s in &region {
        *in_region.entry(s.cluster_id).or_default() += 1;
    }
    let eligible: Vec<bool> = region
        .iter()
        .map(|s| in_region[&s.cluster_id] >= HOME_CLUSTER_MIN_SYSTEMS)
        .collect();
    let chosen = place_homes(rng, &pts, homes, neighbours, &eligible);
    if chosen.len() != homes {
        return None;
    }
    // Homes first, then the other stars, each group by catalogue id.
    let mut order: Vec<usize> = chosen.clone();
    order.sort_by_key(|&i| region[i].id);
    let mut rest: Vec<usize> = (0..k).filter(|i| !chosen.contains(i)).collect();
    rest.sort_by_key(|&i| region[i].id);
    order.extend(rest);
    let stars: Vec<&Star> = order.iter().map(|&i| region[i]).collect();
    let pos: Vec<Point> = stars.iter().map(|s| star_point(s)).collect();
    let routes = connect(&pos, homes, style.route_extra_pct, ROUTE_CLEARANCE)?;
    let systems: Vec<StarSystem> = stars
        .iter()
        .enumerate()
        .map(|(i, s)| StarSystem {
            id: i as u32 + 1,
            name: s.name.clone(),
            x: s.x as i32,
            y: s.y as i32,
            z: s.z as i32,
            star: Some(s.id),
            constellation: rules
                .constellations
                .get(&s.constellation_id)
                .map(|c| c.name.clone())
                .unwrap_or_default(),
            cluster: Some(s.cluster_id),
        })
        .collect();
    let system_of: BTreeMap<u32, u32> = systems
        .iter()
        .filter_map(|s| Some((s.star?, s.id)))
        .collect();
    let figure: Vec<(u32, u32)> = rules
        .constellation_lines
        .iter()
        .filter_map(|l| {
            let (a, b) = (system_of.get(&l.star_a)?, system_of.get(&l.star_b)?);
            Some((*a.min(b), *a.max(b)))
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    // Every home system gets the same contents and the same arrangement (planets by size,
    // belt slot, moons); only the orbit radii and angles differ.
    let n_pick = |rng: &mut SimRng| pick(rng, style.planet_n_min, style.planet_n_max) as u32;
    let home_habitable = pick(
        rng,
        style.habitable_per_system_min,
        style.habitable_per_system_max,
    ) as usize;
    let mut home_planets: Vec<(u32, Option<usize>)> = vec![(style.planet_n_median as u32, Some(0))];
    home_planets.extend((1..home_habitable).map(|_| (n_pick(rng), None)));
    let home_resources = resource_kinds(rng, style, rows, true);
    let home_plan = Arrangement::new(rng, home_planets, home_resources, &[]);

    let mut contents: Vec<SystemContents> = Vec::new();
    for system in &systems {
        let (plan, race) = if let Some(&race) = races.get(system.id as usize - 1) {
            (home_plan.clone(), Some(race))
        } else {
            let habitable = pick(
                rng,
                style.habitable_per_system_min,
                style.habitable_per_system_max,
            );
            let planets = (0..habitable).map(|_| (n_pick(rng), None)).collect();
            let kinds = resource_kinds(rng, style, rows, false);
            (Arrangement::new(rng, planets, kinds, &[]), None)
        };
        let orbits = named(&system.name, plan.orbits(rng, race.as_slice()));
        contents.push((plan, orbits));
    }
    // Home clusters short of their share get more bodies, from a generator of their own so the
    // other systems keep what they had (task 163).
    let mut extra = SimRng::new(mix64(u64::from(rng.next_u32()) ^ 0x7c3a_95e1_0d4b_2f68));
    let top_ups = top_up_home_clusters(
        &mut extra,
        (rules, style, rows),
        &systems,
        &routes,
        homes,
        &mut contents,
    )?;

    let mut bodies = Vec::new();
    let mut home_bodies = BTreeMap::new();
    for (system, (_, orbits)) in systems.iter().zip(contents) {
        bodies.push(Body {
            id: bodies.len() as u32 + 1,
            system_id: system.id,
            kind: BodyKind::Star,
            name: system.name.clone(),
            orbit_radius: 0,
            orbit_angle_mdeg: 0,
            n: None,
            home_race: None,
            node_entity_type: None,
        });
        let group = [system.id as usize - 1];
        push_orbits(&mut bodies, &mut home_bodies, system.id, orbits, &group);
    }
    Some(Layout {
        systems,
        bodies,
        routes,
        figure,
        homes: home_bodies,
        top_ups,
    })
}

/// A system's arrangement and its bodies on their orbits, each with its place among the homes.
type SystemContents = (Arrangement, Vec<(Body, Option<usize>)>);

/// The income of a resource body of node type `kind`.
fn node_income(rules: &Rules, kind: DefId) -> i64 {
    rules
        .entity_types
        .get(&kind)
        .and_then(|e| e.node.as_ref())
        .map_or(0, |n| n.income)
}

/// What a home cluster holds and needs while it is topped up (task 163).
struct ClusterNeed {
    /// System indices (id − 1) of the cluster, homes first.
    members: Vec<usize>,
    /// Home systems in it.
    homes: i64,
    /// Habitable planets besides the homes, resource bodies and their income.
    habitable: i64,
    bodies: i64,
    value: i64,
}

impl ClusterNeed {
    fn measure(
        rules: &Rules,
        members: Vec<usize>,
        homes: i64,
        contents: &[SystemContents],
    ) -> Self {
        let (mut habitable, mut bodies, mut value) = (0, 0, 0);
        for &i in &members {
            let plan = &contents[i].0;
            habitable += plan.planets.iter().filter(|p| p.1.is_none()).count() as i64;
            bodies += plan.resources.len() as i64;
            value += plan
                .resources
                .iter()
                .map(|&(kind, _)| node_income(rules, kind))
                .sum::<i64>();
        }
        Self {
            members,
            homes,
            habitable,
            bodies,
            value,
        }
    }
}

/// Task 163: every home cluster (the systems of a home's star cluster joined to it by routes
/// inside the cluster) must hold at least [`HOME_CLUSTER_MIN_SYSTEMS`] systems, and, per home in
/// it, the style's share of habitable planets and resource bodies ([`cluster_share`]) and at
/// least [`FAIR_VALUE_PCT`] percent of the richest home cluster's planets and resource-body
/// income per home. A cluster short of that gets planets and bodies in its systems other than
/// the homes, one at a time to the one holding fewest, up to twice the style's per-system
/// maximum. `None` when a cluster is too small or cannot take what
/// it needs: the layout attempt fails. Returns what was added.
fn top_up_home_clusters(
    rng: &mut SimRng,
    (rules, style, rows): (&Rules, &MapStyle, &[&MapStyleFeature]),
    systems: &[StarSystem],
    routes: &[Route],
    homes: usize,
    contents: &mut [SystemContents],
) -> Option<Vec<TopUp>> {
    let clusters: Vec<Option<u32>> = systems.iter().map(|s| s.cluster).collect();
    let pairs: Vec<(u32, u32)> = routes.iter().map(|r| (r.system_a, r.system_b)).collect();
    let label = cluster_components(&clusters, &pairs);
    let mut needs: BTreeMap<u32, ClusterNeed> = BTreeMap::new();
    for home in 0..homes {
        let component = label[home];
        if let Some(need) = needs.get_mut(&component) {
            need.homes += 1;
            continue;
        }
        let members: Vec<usize> = (0..systems.len())
            .filter(|&i| label[i] == component)
            .collect();
        if members.len() < HOME_CLUSTER_MIN_SYSTEMS {
            return None;
        }
        let need = ClusterNeed::measure(rules, members, 1, contents);
        needs.insert(component, need);
    }
    let total = homes as i64;
    let others = (systems.len() - homes) as i64;
    let mut added: BTreeMap<usize, (Vec<u32>, Vec<DefId>)> = BTreeMap::new();
    let n_pick = |rng: &mut SimRng| pick(rng, style.planet_n_min, style.planet_n_max) as u32;
    // The system of `need` other than a home that holds fewest bodies now, then the lowest id.
    // A topped-up system holds at most twice the style's per-system maximum of planets and of
    // resource bodies, so its orbits keep their room.
    let planet_cap = 2 * style.habitable_per_system_max.max(1) as usize;
    let body_cap = 2 * style.resource_bodies_per_system_max.max(1) as usize;
    // The system of `need` other than a home with room for another planet (or resource body)
    // that holds fewest bodies now, then the lowest id.
    let smallest = |need: &ClusterNeed,
                    contents: &[SystemContents],
                    added: &BTreeMap<usize, (Vec<u32>, Vec<DefId>)>,
                    planet: bool| {
        need.members
            .iter()
            .copied()
            .filter(|&i| i >= homes)
            .filter(|&i| {
                let plan = &contents[i].0;
                let (p, b) = added.get(&i).map_or((0, 0), |(p, b)| (p.len(), b.len()));
                if planet {
                    plan.planets.len() + p < planet_cap
                } else {
                    plan.resources.len() + b < body_cap
                }
            })
            .min_by_key(|&i| {
                let plan = &contents[i].0;
                let extra = added.get(&i).map_or(0, |(p, b)| p.len() + b.len());
                (plan.planets.len() + plan.resources.len() + extra, i)
            })
    };
    // First the share, then the floor of the richest cluster per home; each pass adds what is
    // missing.
    for pass in 0..2 {
        // Floors of habitable planets, resource bodies and their income, cluster by cluster.
        let floors: Vec<(i64, i64, i64)> = if pass == 0 {
            needs
                .values()
                .map(|n| {
                    let (planets, bodies) = cluster_share(style, n.homes, total, others);
                    (planets, bodies, 0)
                })
                .collect()
        } else {
            let richest = |f: fn(&ClusterNeed) -> i64| {
                needs
                    .values()
                    .max_by(|a, b| (f(a) * b.homes).cmp(&(f(b) * a.homes)))
                    .map_or((0, 1), |n| (f(n), n.homes))
            };
            let (hab, hab_homes) = richest(|n| n.habitable);
            let (value, value_homes) = richest(|n| n.value);
            needs
                .values()
                .map(|n| {
                    (
                        fair_floor(hab, hab_homes, n.homes, FAIR_VALUE_PCT),
                        0,
                        fair_floor(value, value_homes, n.homes, FAIR_VALUE_PCT),
                    )
                })
                .collect()
        };
        for (need, &(hab_floor, body_floor, value_floor)) in needs.values_mut().zip(&floors) {
            while need.habitable < hab_floor {
                let i = smallest(need, contents, &added, true)?;
                added.entry(i).or_default().0.push(n_pick(rng));
                need.habitable += 1;
            }
            let mut tries = 0;
            while need.bodies < body_floor || need.value < value_floor {
                tries += 1;
                if tries > MAX_ORBITS * 16 {
                    return None;
                }
                if rows.is_empty() {
                    return None;
                }
                let kind = weighted_kind(rng, rows);
                let income = node_income(rules, kind);
                // Past the share of bodies, only a body that pays raises the value.
                if need.bodies >= body_floor && income <= 0 {
                    continue;
                }
                let i = smallest(need, contents, &added, false)?;
                added.entry(i).or_default().1.push(kind);
                need.bodies += 1;
                need.value += income;
            }
        }
    }
    let mut top_ups = Vec::new();
    for (i, (planets, kinds)) in added {
        let (plan, _) = &contents[i];
        let all_planets: Vec<(u32, Option<usize>)> = plan
            .planets
            .iter()
            .copied()
            .chain(planets.iter().map(|&n| (n, None)))
            .collect();
        let all_kinds: Vec<DefId> = plan
            .resources
            .iter()
            .map(|r| r.0)
            .chain(kinds.iter().copied())
            .collect();
        let plan = Arrangement::topped_up(all_planets, all_kinds);
        let orbits = named(&systems[i].name, plan.orbits(rng, &[]));
        contents[i] = (plan, orbits);
        top_ups.push(TopUp {
            system: systems[i].id,
            planets: planets.len() as u32,
            bodies: kinds.len() as u32,
        });
    }
    Some(top_ups)
}

/// Solar (task 89): one catalogue star chosen by the seed, whose system holds every race's home
/// planet (each race its own, at the median size), `habitable_per_system_min..=max` − 1 more
/// planets (the count of a home system, home included) and the resource bodies; every home planet
/// has the style's `per_player` resource bodies as its moons. No routes.
fn solar_layout(
    rng: &mut SimRng,
    rules: &Rules,
    style: &MapStyle,
    races: &[DefId],
    rows: &[&MapStyleFeature],
) -> Option<Layout> {
    let all: Vec<&Star> = rules.stars.values().collect();
    if all.is_empty() {
        return None;
    }
    let star = all[rng.range(0, all.len() as u32) as usize];
    let system = StarSystem {
        id: 1,
        name: star.name.clone(),
        x: star.x as i32,
        y: star.y as i32,
        z: star.z as i32,
        star: Some(star.id),
        constellation: rules
            .constellations
            .get(&star.constellation_id)
            .map(|c| c.name.clone())
            .unwrap_or_default(),
        cluster: Some(star.cluster_id),
    };
    let others = (pick(
        rng,
        style.habitable_per_system_min,
        style.habitable_per_system_max,
    ) - 1)
        .max(0);
    let mut planets: Vec<(u32, Option<usize>)> = (0..races.len())
        .map(|i| (style.planet_n_median as u32, Some(i)))
        .collect();
    planets.extend((0..others).map(|_| {
        (
            pick(rng, style.planet_n_min, style.planet_n_max) as u32,
            None,
        )
    }));
    let home_moons: Vec<DefId> = rows
        .iter()
        .filter(|r| r.pattern == FeaturePattern::PerPlayer)
        .flat_map(|r| std::iter::repeat_n(r.feature_def_id, r.clumps_min.max(0) as usize))
        .take(usize::from(MOONS_PER_PLANET))
        .collect();
    let count = pick(
        rng,
        style.resource_bodies_per_system_min,
        style.resource_bodies_per_system_max,
    ) as usize;
    let kinds = (0..count.saturating_sub(home_moons.len() * races.len()))
        .map(|_| weighted_kind(rng, rows))
        .collect();
    let plan = Arrangement::new(rng, planets, kinds, &home_moons);
    let mut bodies = vec![Body {
        id: 1,
        system_id: 1,
        kind: BodyKind::Star,
        name: system.name.clone(),
        orbit_radius: 0,
        orbit_angle_mdeg: 0,
        n: None,
        home_race: None,
        node_entity_type: None,
    }];
    let orbits = named(&system.name, plan.orbits(rng, races));
    let groups: Vec<usize> = (0..races.len()).collect();
    let mut homes = BTreeMap::new();
    push_orbits(&mut bodies, &mut homes, 1, orbits, &groups);
    Some(Layout {
        systems: vec![system],
        bodies,
        routes: Vec::new(),
        figure: Vec::new(),
        homes,
        top_ups: Vec::new(),
    })
}

/// Where players start (`match_option` `start_placement`, task 89).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StartPlacement {
    /// `separate`: each race on its own home planet; players of one race share it.
    #[default]
    Separate,
    /// `together`: players of different races may share a planet; the players are put on as
    /// few home planets as fairness allows.
    Together,
}

impl StartPlacement {
    /// The `match_option` key.
    pub const OPTION: &'static str = "start_placement";

    /// The choice of a `match_option_choice.value`.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "separate" => Some(Self::Separate),
            "together" => Some(Self::Together),
            _ => None,
        }
    }

    /// The `match_option_choice.value` of this choice.
    pub fn key(self) -> &'static str {
        match self {
            Self::Separate => "separate",
            Self::Together => "together",
        }
    }

    /// The rules' default (the option's `default_value`); separate when the rules have no
    /// such option.
    pub fn of_rules(rules: &Rules) -> Result<Self, MapGenError> {
        rules
            .match_options
            .get(Self::OPTION)
            .map_or(Some(Self::Separate), |row| Self::parse(&row.default_value))
            .ok_or(MapGenError::InvalidRequest(
                "unknown start_placement default",
            ))
    }
}

struct Checked<'a> {
    rules: &'a Rules,
    style: &'a MapStyle,
    /// One race per home group: the race its home planet is marked with.
    races: Vec<DefId>,
    /// The home group of each player, in player order.
    player_groups: Vec<usize>,
    /// The race of each player, in player order.
    player_races: Vec<DefId>,
    rows: Vec<&'a MapStyleFeature>,
}

impl Checked<'_> {
    /// Players dealt into `groups` home groups in turn (player `p` into group `p % groups`),
    /// each marked with the race of its first player: the together placement.
    fn together(&mut self, groups: usize) -> Result<(), MapGenError> {
        let groups = groups.clamp(1, self.player_races.len());
        self.player_groups = (0..self.player_races.len()).map(|p| p % groups).collect();
        self.races = self.player_races[..groups].to_vec();
        solar_fits(self.style, self.races.len())
    }
}

/// A Solar system holds every home planet and the others within [`MAX_SOLAR_PLANETS`].
fn solar_fits(style: &MapStyle, homes: usize) -> Result<(), MapGenError> {
    if style.star_region == StarRegion::Single
        && homes as i64 + (style.habitable_per_system_max - 1).max(0) > MAX_SOLAR_PLANETS
    {
        return Err(MapGenError::InvalidRequest(
            "a Solar system holds at most 16 planets",
        ));
    }
    Ok(())
}

fn check_request<'a>(
    rules: &'a Rules,
    request: &UniverseRequest,
) -> Result<Checked<'a>, MapGenError> {
    let style = rules
        .map_styles
        .get(&request.style)
        .ok_or(MapGenError::UnknownStyle(request.style))?;
    if !(1..=64).contains(&request.player_factions.len()) {
        return Err(MapGenError::InvalidRequest("players must be 1..=64"));
    }
    if request
        .player_factions
        .iter()
        .any(|f| !rules.factions.contains_key(f))
    {
        return Err(MapGenError::InvalidRequest("unknown faction"));
    }
    if !knobs_ok(style) {
        return Err(MapGenError::InvalidRequest("universe knobs out of range"));
    }
    let player_races: Vec<DefId> = request
        .player_factions
        .iter()
        .map(|&f| rules.race_of(f))
        .collect();
    let races: Vec<DefId> = player_races
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let player_groups = player_races
        .iter()
        .map(|r| races.iter().position(|x| x == r).unwrap_or(0))
        .collect();
    solar_fits(style, races.len())?;
    let mut rows: Vec<&MapStyleFeature> = rules
        .map_style_features
        .get(&request.style)
        .into_iter()
        .flatten()
        .filter(|r| r.region_kind == RegionKind::ResourceBody)
        .collect();
    rows.sort_by_key(|r| r.id);
    if let Some(row) = rows.iter().find(|r| {
        rules
            .entity_types
            .get(&r.feature_def_id)
            .is_none_or(|e| e.node.is_none())
    }) {
        return Err(MapGenError::UnsupportedFeature(row.feature_def_id));
    }
    rows.retain(|r| r.chance_pct > 0);
    if rows.is_empty() && style.resource_bodies_per_system_max > 0 {
        return Err(MapGenError::InvalidRequest(
            "resource bodies wanted but no resource_body feature has a chance",
        ));
    }
    Ok(Checked {
        rules,
        style,
        races,
        player_groups,
        player_races,
        rows,
    })
}

/// Lays out the star map, bodies and routes and records a recipe for every
/// habitable planet, without generating any planet surface; players start as the rules'
/// `start_placement` default says.
pub fn plan_universe(rules: &Rules, request: &UniverseRequest) -> Result<Universe, MapGenError> {
    plan_universe_placed(rules, request, StartPlacement::of_rules(rules)?)
}

/// [`plan_universe`] with the start placement chosen for the match. A together plan puts every
/// player on one home planet; [`generate_universe_placed`] spreads them over more when that
/// planet cannot hold them fairly.
pub fn plan_universe_placed(
    rules: &Rules,
    request: &UniverseRequest,
    placement: StartPlacement,
) -> Result<Universe, MapGenError> {
    let mut checked = check_request(rules, request)?;
    if placement == StartPlacement::Together || checked.style.shared_home {
        checked.together(1)?;
    }
    plan(&checked, request).map(|(u, _)| u)
}

/// [`plan_universe`] with the players dealt over `homes` home planets in turn (player `p` on
/// home `p % homes`), each in its own home system, whatever their races: the together
/// placement's fallback when one planet cannot hold everyone, and a way to test many homes.
pub fn plan_universe_dealt(
    rules: &Rules,
    request: &UniverseRequest,
    homes: usize,
) -> Result<Universe, MapGenError> {
    let mut checked = check_request(rules, request)?;
    checked.together(homes)?;
    plan(&checked, request).map(|(u, _)| u)
}

/// The players (indices in player order) who start on each home planet, by body id.
type HomePlayers = BTreeMap<u32, Vec<usize>>;

fn plan(c: &Checked, request: &UniverseRequest) -> Result<(Universe, HomePlayers), MapGenError> {
    let mut best: Option<(i64, (Universe, HomePlayers))> = None;
    let attempts = match c.style.star_region {
        StarRegion::Nearest | StarRegion::Single => ATTEMPTS,
        StarRegion::Wedge | StarRegion::All => WIDE_ATTEMPTS,
    };
    for attempt in 0..attempts {
        let mut rng = SimRng::new(mix64(
            request.seed ^ attempt.wrapping_mul(0xd1b5_4a32_d192_ed03),
        ));
        let Some(layout) = layout(&mut rng, c.rules, c.style, &c.races, &c.rows) else {
            continue;
        };
        let players: HomePlayers = layout
            .homes
            .iter()
            .map(|(&body, &group)| {
                let on = (0..c.player_groups.len())
                    .filter(|&p| c.player_groups[p] == group)
                    .collect();
                (body, on)
            })
            .collect();
        let mut universe = Universe {
            style: request.style,
            systems: layout.systems,
            bodies: layout.bodies,
            routes: layout.routes,
            figure: layout.figure,
            recipes: BTreeMap::new(),
            planets: BTreeMap::new(),
            starts: Vec::new(),
            dormant: BTreeMap::new(),
            top_ups: layout.top_ups,
            attempts: attempt as u32 + 1,
        };
        for body in &universe.bodies {
            let Some(n) = body.n else { continue };
            let player_factions = players
                .get(&body.id)
                .into_iter()
                .flatten()
                .map(|&p| request.player_factions[p])
                .collect();
            let seed = mix64(request.seed ^ u64::from(body.id).wrapping_mul(0x9e37_79b9_7f4a_7c15));
            universe.recipes.insert(
                body.id,
                SphereRequest {
                    style: request.style,
                    seed,
                    n,
                    player_factions,
                },
            );
        }
        let shares = universe.home_shares(c.rules);
        let low = shares.iter().map(|s| s.value).min().unwrap_or(0);
        let high = shares.iter().map(|s| s.value).max().unwrap_or(0);
        let score = if high == 0 { 1000 } else { low * 1000 / high };
        let fair = universe.layout_problems(c.rules).is_empty();
        if fair {
            add_dormant_surfaces(&mut universe, c.style);
            add_celestial_home(&mut universe, c.rules, c.style);
            return Ok((universe, players));
        }
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, (universe, players)));
        }
    }
    best.map(|(_, (mut u, players))| {
        add_dormant_surfaces(&mut u, c.style);
        add_celestial_home(&mut u, c.rules, c.style);
        (u, players)
    })
    .ok_or(MapGenError::StarMap(match c.style.star_region {
        StarRegion::Nearest => (c.style.systems_max as u32).max(c.races.len() as u32),
        StarRegion::Single => 1,
        StarRegion::Wedge => wedge_size(c.style, c.rules.stars.len()).1 as u32,
        StarRegion::All => c.rules.stars.len() as u32,
    }))
}

/// Gives every resource body its dormant surface (task 77): the style's `life_n` tiles a face
/// of its barren `life_terrain_id`, however small the body is drawn. Without that terrain the
/// bodies get none and cannot be brought to life.
fn add_dormant_surfaces(universe: &mut Universe, style: &MapStyle) {
    let Some(terrain) = style.life_terrain_id else {
        return;
    };
    let n = style.life_n.clamp(4, 4096) as u32;
    for body in universe
        .bodies
        .iter()
        .filter(|b| b.kind == BodyKind::Resource)
    {
        universe
            .dormant
            .insert(body.id, DormantSurface { n, terrain });
    }
}

/// Name of the celestial home's system (task 76).
pub const CELESTIAL_SYSTEM_NAME: &str = "Galactic Centre";
/// Name of the black hole at its centre.
pub const BLACK_HOLE_NAME: &str = "Sagittarius A*";
/// Name of the mythical planet where ascended players live (invented for this project).
pub const CELESTIAL_PLANET_NAME: &str = "Empyrean";
/// The constellation the galactic centre lies in, for its label.
const CELESTIAL_CONSTELLATION: &str = "Sagittarius";
/// Where the mythical planet stands on its orbit, millidegrees.
const CELESTIAL_PLANET_ANGLE: i32 = 40_000;

/// Adds the celestial home (task 76) after the match's systems: a system at the galactic
/// centre's direction from the middle of the match's stars, `celestial.distance_pct` of their
/// radius away (beyond them), joined to nothing by routes, with a black hole at its centre and
/// one mythical planet, Empyrean, the size of the style's smallest habitable planet (task 232:
/// its surface is made with the homes, [`add_celestial_surface`]). Integers only; without the
/// `celestial.*` constants the universe has none.
fn add_celestial_home(universe: &mut Universe, rules: &Rules, style: &MapStyle) {
    let constant = |key| rules.constant(key);
    let (Some(dx), Some(dy), Some(dz), Some(pct), Some(orbit)) = (
        constant("celestial.dir_x"),
        constant("celestial.dir_y"),
        constant("celestial.dir_z"),
        constant("celestial.distance_pct"),
        constant("celestial.planet_orbit"),
    ) else {
        return;
    };
    if universe.systems.is_empty() || universe.celestial_system().is_some() {
        return;
    }
    let n = universe.systems.len() as i64;
    let mean = |f: fn(&StarSystem) -> i32| {
        universe
            .systems
            .iter()
            .map(|s| i64::from(f(s)))
            .sum::<i64>()
            / n
    };
    let centre = (mean(|s| s.x), mean(|s| s.y), mean(|s| s.z));
    let radius = universe
        .systems
        .iter()
        .map(|s| isqrt(dist2((s.x.into(), s.y.into(), s.z.into()), centre)))
        .max()
        .unwrap_or(0)
        .max(100);
    let reach = radius * pct.max(100) / 100;
    let at = |c: i64, d: i64| (c + d * reach / 1_000_000) as i32;
    let id = universe.systems.len() as u32 + 1;
    universe.systems.push(StarSystem {
        id,
        name: CELESTIAL_SYSTEM_NAME.to_owned(),
        x: at(centre.0, dx),
        y: at(centre.1, dy),
        z: at(centre.2, dz),
        star: None,
        constellation: CELESTIAL_CONSTELLATION.to_owned(),
        cluster: None,
    });
    let small = style.planet_n_min.clamp(16, 512) as u32;
    for (kind, name, orbit_radius, angle, n) in [
        (BodyKind::BlackHole, BLACK_HOLE_NAME, 0, 0, None),
        (
            BodyKind::Celestial,
            CELESTIAL_PLANET_NAME,
            orbit.clamp(1, i64::from(i32::MAX)) as i32,
            CELESTIAL_PLANET_ANGLE,
            Some(small),
        ),
    ] {
        universe.bodies.push(Body {
            id: universe.bodies.len() as u32 + 1,
            system_id: id,
            kind,
            name: name.to_owned(),
            orbit_radius,
            orbit_angle_mdeg: angle,
            n,
            home_race: None,
            node_entity_type: None,
        });
    }
}

/// Makes Empyrean's surface before play (task 232): a planet like a habitable one, from its own
/// seed, with land, seas, relief and biomes but no deposits: no map nodes, and every tile of a
/// terrain some building must stand on (`on_terrain`), other than the base land, turned to the
/// base land. Nobody starts there. Does nothing without the celestial planet.
fn add_celestial_surface(
    universe: &mut Universe,
    rules: &Rules,
    seed: u64,
) -> Result<(), MapGenError> {
    let Some((body, n)) = universe
        .bodies
        .iter()
        .find(|b| b.kind == BodyKind::Celestial)
        .and_then(|b| Some((b.id, b.n?)))
    else {
        return Ok(());
    };
    let request = SphereRequest {
        style: universe.style,
        seed: mix64(seed ^ u64::from(body).wrapping_mul(0x9e37_79b9_7f4a_7c15)),
        n,
        player_factions: Vec::new(),
    };
    let mut planet = expand_planet(rules, &request)?;
    let deposits: BTreeSet<DefId> = rules
        .entity_types
        .values()
        .flat_map(|et| &et.placement_rules)
        .filter(|r| r.rule == rom_rules::PlacementKind::OnTerrain)
        .filter_map(|r| r.ref_def_id)
        .filter(|t| *t != planet.base.land)
        .collect();
    let land = planet.base.land;
    for terrain in &mut planet.terrain {
        if deposits.contains(terrain) {
            *terrain = land;
        }
    }
    planet.nodes.clear();
    planet.starts.clear();
    universe.planets.insert(body, planet);
    Ok(())
}

/// Generates a universe: the star map, bodies and routes, then every home
/// planet (median size, shared by all players of its race) with its starts; players start as
/// the rules' `start_placement` default says.
pub fn generate_universe(
    rules: &Rules,
    request: &UniverseRequest,
) -> Result<Universe, MapGenError> {
    generate_universe_placed(rules, request, StartPlacement::of_rules(rules)?)
}

/// [`generate_universe`] with the start placement chosen for the match. Together: every player
/// on one home planet; when that planet has no fair room for them all (no start for every
/// player, or its starts fail the planet's fairness checks), the players are dealt over two
/// home planets, then three, and so on. A `shared_home` style (Planet) puts every player on its
/// one home planet whatever the placement.
pub fn generate_universe_placed(
    rules: &Rules,
    request: &UniverseRequest,
    placement: StartPlacement,
) -> Result<Universe, MapGenError> {
    let mut checked = check_request(rules, request)?;
    if checked.style.shared_home {
        // Planet (task 109): one home planet for everyone, fair or not.
        checked.together(1)?;
        return generate_homes(&checked, request, false);
    }
    if placement == StartPlacement::Separate {
        return generate_homes(&checked, request, false);
    }
    let players = request.player_factions.len();
    let mut last = None;
    for groups in 1..=players {
        checked.together(groups)?;
        match generate_homes(&checked, request, groups < players) {
            Ok(universe) => return Ok(universe),
            Err(e @ (MapGenError::NoRoomForPlayers(_) | MapGenError::UnfairHome)) => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or(MapGenError::NoRoomForPlayers(players as u32)))
}

/// Plans the universe and generates every home planet with its starts; `strict` refuses a home
/// planet whose starts are unfair ([`MapGenError::UnfairHome`]).
fn generate_homes(
    checked: &Checked,
    request: &UniverseRequest,
    strict: bool,
) -> Result<Universe, MapGenError> {
    let (mut universe, players) = plan(checked, request)?;
    let mut starts = vec![None; request.player_factions.len()];
    for (&body, on) in &players {
        let recipe = &universe.recipes[&body];
        let planet = generate_sphere(checked.rules, recipe)?;
        if strict && !planet.fairness(checked.rules).is_empty() {
            return Err(MapGenError::UnfairHome);
        }
        for (&p, &pos) in on.iter().zip(&planet.starts) {
            starts[p] = Some((body, pos));
        }
        universe.planets.insert(body, planet);
    }
    universe.starts = starts
        .into_iter()
        .map(|s| s.ok_or(MapGenError::NoRoomForPlayers(1)))
        .collect::<Result<_, _>>()?;
    add_celestial_surface(&mut universe, checked.rules, request.seed)?;
    Ok(universe)
}

impl Universe {
    /// The planet of a habitable body: the generated one, or its recipe expanded now.
    pub fn expand(&self, rules: &Rules, body: u32) -> Result<SpherePlanet, MapGenError> {
        if let Some(planet) = self.planets.get(&body) {
            return Ok(planet.clone());
        }
        let recipe = self
            .recipes
            .get(&body)
            .ok_or(MapGenError::InvalidRequest("not a habitable body"))?;
        expand_planet(rules, recipe)
    }

    /// The dormant surface of a resource body as a planet (task 77): barren ground at
    /// `life.ground_height` everywhere, no starts, no deposits.
    pub fn dormant_planet(&self, rules: &Rules, body: u32) -> Result<SpherePlanet, MapGenError> {
        let dormant = self.dormant.get(&body).ok_or(MapGenError::InvalidRequest(
            "not a resource body with a dormant surface",
        ))?;
        let surface = rom_geo::CubeSurface { n: dormant.n };
        let height = rules
            .constant("life.ground_height")
            .unwrap_or(128)
            .clamp(0, 255) as u8;
        Ok(SpherePlanet {
            surface,
            terrain: vec![dormant.terrain; surface.len()],
            height: vec![height; surface.len()],
            starts: Vec::new(),
            nodes: Vec::new(),
            base: pick_base(rules)?,
            style: self.style,
        })
    }

    /// The celestial home's system (task 76): the one with a black hole at its centre.
    pub fn celestial_system(&self) -> Option<u32> {
        self.bodies
            .iter()
            .find(|b| b.kind == BodyKind::BlackHole)
            .map(|b| b.system_id)
    }

    /// Empyrean, the celestial home's planet (task 76), whose surface is made before play
    /// (task 232).
    pub fn celestial_planet(&self) -> Option<u32> {
        self.bodies
            .iter()
            .find(|b| b.kind == BodyKind::Celestial)
            .map(|b| b.id)
    }

    /// Home systems as `(race, system id)`, ordered by race.
    pub fn home_systems(&self) -> Vec<(DefId, u32)> {
        let mut homes: Vec<_> = self
            .bodies
            .iter()
            .filter_map(|b| b.home_race.map(|race| (race, b.system_id)))
            .collect();
        homes.sort_unstable();
        homes
    }

    /// Routes needed to reach every system from `from`, indexed by system id − 1.
    pub fn hops_from(&self, from: u32) -> Vec<Option<u32>> {
        let mut hops = vec![None; self.systems.len()];
        let mut queue = VecDeque::from([from]);
        hops[from as usize - 1] = Some(0);
        while let Some(s) = queue.pop_front() {
            let here = hops[s as usize - 1].unwrap_or(0);
            for r in &self.routes {
                let next = if r.system_a == s {
                    r.system_b
                } else if r.system_b == s {
                    r.system_a
                } else {
                    continue;
                };
                if hops[next as usize - 1].is_none() {
                    hops[next as usize - 1] = Some(here + 1);
                    queue.push_back(next);
                }
            }
        }
        hops
    }

    /// Number of routes touching a system.
    pub fn degree(&self, system: u32) -> usize {
        self.routes
            .iter()
            .filter(|r| r.system_a == system || r.system_b == system)
            .count()
    }

    /// Component labels of the systems joined by routes inside one star cluster
    /// ([`cluster_components`]), indexed by system id − 1.
    pub fn cluster_labels(&self) -> Vec<u32> {
        let clusters: Vec<Option<u32>> = self.systems.iter().map(|s| s.cluster).collect();
        let pairs: Vec<(u32, u32)> = self
            .routes
            .iter()
            .map(|r| (r.system_a, r.system_b))
            .collect();
        cluster_components(&clusters, &pairs)
    }

    /// The fairness measure of every home system, ordered by race.
    pub fn home_shares(&self, rules: &Rules) -> Vec<HomeShare> {
        let homes = self.home_systems();
        let home_ids: BTreeSet<u32> = homes.iter().map(|&(_, s)| s).collect();
        let label = self.cluster_labels();
        let home_planets: BTreeSet<u32> = self
            .bodies
            .iter()
            .filter(|b| b.home_race.is_some())
            .map(|b| b.id)
            .collect();
        let cluster_of = |system: u32| {
            let component = label[system as usize - 1];
            let members: BTreeSet<u32> = (1..=self.systems.len() as u32)
                .filter(|&s| label[s as usize - 1] == component)
                .collect();
            let homes = home_ids.iter().filter(|s| members.contains(s)).count() as u32;
            let inside = || {
                self.bodies
                    .iter()
                    .filter(|b| members.contains(&b.system_id))
            };
            let habitable = inside()
                .filter(|b| b.kind == BodyKind::Habitable && !home_planets.contains(&b.id))
                .count() as u32;
            let incomes: Vec<i64> = inside()
                .filter_map(|b| b.node_entity_type)
                .map(|d| {
                    rules
                        .entity_types
                        .get(&d)
                        .and_then(|e| e.node.as_ref())
                        .map_or(0, |n| n.income)
                })
                .collect();
            (
                members.len() as u32,
                homes,
                habitable,
                incomes.len() as u32,
                incomes.iter().sum::<i64>(),
            )
        };
        homes
            .iter()
            .map(|&(race, system)| {
                let hops = self.hops_from(system);
                let habitable = self
                    .bodies
                    .iter()
                    .filter(|b| b.system_id == system && b.kind == BodyKind::Habitable)
                    .count() as u32;
                let value = self
                    .bodies
                    .iter()
                    .filter(|b| {
                        hops[b.system_id as usize - 1].is_some_and(|h| h <= FAIR_HOPS)
                            && (b.system_id == system || !home_ids.contains(&b.system_id))
                    })
                    .filter_map(|b| b.node_entity_type)
                    .filter_map(|d| rules.entity_types.get(&d)?.node.as_ref())
                    .map(|node| node.income)
                    .sum();
                let mut lengths: Vec<i64> = self
                    .routes
                    .iter()
                    .filter(|r| r.system_a == system || r.system_b == system)
                    .map(|r| i64::from(r.length))
                    .collect();
                lengths.sort_unstable();
                let near = lengths.iter().take(2).sum();
                let (cluster_systems, cluster_homes, cluster_habitable, cluster_bodies, value_in) =
                    cluster_of(system);
                HomeShare {
                    race,
                    system,
                    habitable,
                    value,
                    near,
                    cluster_systems,
                    cluster_homes,
                    cluster_habitable,
                    cluster_bodies,
                    cluster_value: value_in,
                }
            })
            .collect()
    }

    fn layout_problems(&self, rules: &Rules) -> Vec<String> {
        let mut problems = Vec::new();
        // The celestial home is joined to nothing (task 76).
        let celestial = self.celestial_system();
        if let Some(first) = self.systems.first()
            && self
                .hops_from(first.id)
                .iter()
                .enumerate()
                .any(|(i, h)| h.is_none() && Some(i as u32 + 1) != celestial)
        {
            problems.push("not every system is reachable".to_owned());
        }
        let shares = self.home_shares(rules);
        // Systems routes may join: all but the celestial home.
        let joinable = self.systems.len() - usize::from(celestial.is_some());
        for s in &shares {
            if joinable > 2 && self.degree(s.system) < 2 {
                problems.push(format!(
                    "home system {} has fewer than two routes",
                    s.system
                ));
            }
        }
        if let (Some(a), Some(b)) = (
            shares.iter().map(|s| s.habitable).min(),
            shares.iter().map(|s| s.habitable).max(),
        ) && a != b
        {
            problems.push(format!("home systems hold {a} to {b} habitable planets"));
        }
        let low = shares.iter().map(|s| s.value).min().unwrap_or(0);
        let high = shares.iter().map(|s| s.value).max().unwrap_or(0);
        if low * 100 < high * FAIR_VALUE_PCT {
            problems.push(format!(
                "resource-body value within {FAIR_HOPS} routes ranges {low} to {high}"
            ));
        }
        let low = shares.iter().map(|s| s.near).min().unwrap_or(0);
        let high = shares.iter().map(|s| s.near).max().unwrap_or(0);
        if low * 100 < high * FAIR_NEAR_PCT {
            problems.push(format!(
                "the two shortest routes of a home system total {low} to {high}"
            ));
        }
        if !self.routes.is_empty() {
            problems.extend(self.home_cluster_problems(rules, &shares));
        }
        problems
    }

    /// Task 163: each home cluster has room ([`HOME_CLUSTER_MIN_SYSTEMS`]), its homes' share
    /// ([`cluster_share`]), and per home at least [`FAIR_VALUE_PCT`] percent of the richest home
    /// cluster's habitable planets and resource-body income.
    fn home_cluster_problems(&self, rules: &Rules, shares: &[HomeShare]) -> Vec<String> {
        let mut problems = Vec::new();
        let Some(style) = rules.map_styles.get(&self.style) else {
            return problems;
        };
        let total = shares.len() as i64;
        let celestial = usize::from(self.celestial_system().is_some());
        let others = (self.systems.len() - celestial - shares.len()) as i64;
        for s in shares {
            if (s.cluster_systems as usize) < HOME_CLUSTER_MIN_SYSTEMS {
                problems.push(format!(
                    "home system {} is in a cluster of {} systems",
                    s.system, s.cluster_systems
                ));
            }
            let (planets, bodies) = cluster_share(style, i64::from(s.cluster_homes), total, others);
            if i64::from(s.cluster_habitable) < planets || i64::from(s.cluster_bodies) < bodies {
                problems.push(format!(
                    "the home cluster of system {} holds {} planets and {} resource bodies for {} \
                     homes, short of {planets} and {bodies}",
                    s.system, s.cluster_habitable, s.cluster_bodies, s.cluster_homes
                ));
            }
        }
        let per_player = |f: fn(&HomeShare) -> i64| {
            let low = shares
                .iter()
                .min_by(|a, b| {
                    (f(a) * i64::from(b.cluster_homes)).cmp(&(f(b) * i64::from(a.cluster_homes)))
                })
                .map(|s| (f(s), i64::from(s.cluster_homes)));
            let high = shares
                .iter()
                .max_by(|a, b| {
                    (f(a) * i64::from(b.cluster_homes)).cmp(&(f(b) * i64::from(a.cluster_homes)))
                })
                .map(|s| (f(s), i64::from(s.cluster_homes)));
            low.zip(high)
        };
        for (what, f) in [
            (
                "habitable planets",
                (|s: &HomeShare| i64::from(s.cluster_habitable)) as fn(&HomeShare) -> i64,
            ),
            ("resource-body value", |s: &HomeShare| s.cluster_value),
        ] {
            if let Some(((low, lp), (high, hp))) = per_player(f)
                && !within_pct(low, lp, high, hp, FAIR_VALUE_PCT)
            {
                problems.push(format!(
                    "home clusters hold {low} for {lp} homes to {high} for {hp} homes of {what}"
                ));
            }
        }
        problems
    }

    /// Problems that make the universe unfair; empty means fair. Checks the
    /// star map (reachability, two routes per home system, equal habitable
    /// counts, comparable resource-body value within two routes) and every
    /// generated home planet.
    pub fn fairness(&self, rules: &Rules) -> Vec<String> {
        let mut problems = self.layout_problems(rules);
        // Empyrean (task 232) holds no starts: only the planets players start on are judged.
        let celestial = self.celestial_planet();
        for (body, planet) in self.planets.iter().filter(|(b, _)| Some(**b) != celestial) {
            for p in planet.fairness(rules) {
                problems.push(format!("planet {body}: {p}"));
            }
        }
        problems
    }

    /// FNV-1a 64 over systems (their clusters included, task 162), bodies, routes, recipes,
    /// generated planets and starts.
    pub fn hash(&self) -> u64 {
        let mut h = 0xcbf29ce484222325_u64;
        let mut feed = |bytes: &[u8]| {
            for &b in bytes {
                h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
            }
        };
        let opt = |v: Option<u32>| {
            v.map_or([0; 5], |v| {
                let b = v.to_le_bytes();
                [1, b[0], b[1], b[2], b[3]]
            })
        };
        feed(&self.style.0.to_le_bytes());
        feed(&(self.systems.len() as u64).to_le_bytes());
        for s in &self.systems {
            feed(&s.id.to_le_bytes());
            feed(&(s.name.len() as u64).to_le_bytes());
            feed(s.name.as_bytes());
            feed(&s.x.to_le_bytes());
            feed(&s.y.to_le_bytes());
            feed(&s.z.to_le_bytes());
            feed(&opt(s.star));
            feed(&(s.constellation.len() as u64).to_le_bytes());
            feed(s.constellation.as_bytes());
            feed(&opt(s.cluster));
        }
        feed(&(self.bodies.len() as u64).to_le_bytes());
        for b in &self.bodies {
            feed(&b.id.to_le_bytes());
            feed(&b.system_id.to_le_bytes());
            feed(b.kind.key().as_bytes());
            feed(&(b.name.len() as u64).to_le_bytes());
            feed(b.name.as_bytes());
            feed(&b.orbit_radius.to_le_bytes());
            feed(&b.orbit_angle_mdeg.to_le_bytes());
            feed(&opt(b.n));
            feed(&opt(b.home_race.map(|d| d.0)));
            feed(&opt(b.node_entity_type.map(|d| d.0)));
        }
        feed(&(self.routes.len() as u64).to_le_bytes());
        for r in &self.routes {
            feed(&r.system_a.to_le_bytes());
            feed(&r.system_b.to_le_bytes());
            feed(&r.length.to_le_bytes());
        }
        feed(&(self.figure.len() as u64).to_le_bytes());
        for (a, b) in &self.figure {
            feed(&a.to_le_bytes());
            feed(&b.to_le_bytes());
        }
        for (id, r) in &self.recipes {
            feed(&id.to_le_bytes());
            feed(&r.seed.to_le_bytes());
            feed(&r.n.to_le_bytes());
            feed(&(r.player_factions.len() as u64).to_le_bytes());
            for f in &r.player_factions {
                feed(&f.0.to_le_bytes());
            }
        }
        for (id, p) in &self.planets {
            feed(&id.to_le_bytes());
            feed(&p.hash().to_le_bytes());
        }
        for (id, p) in &self.starts {
            feed(&id.to_le_bytes());
            feed(&[p.face]);
            feed(&p.x.to_le_bytes());
            feed(&p.y.to_le_bytes());
        }
        for (id, d) in &self.dormant {
            feed(&id.to_le_bytes());
            feed(&d.n.to_le_bytes());
            feed(&d.terrain.0.to_le_bytes());
        }
        h
    }
}

#[cfg(test)]
mod tests {
    use super::{roman, segment_dist2};

    #[test]
    fn distance_to_a_segment_in_3d() {
        // Beside the middle, beyond either end, and on the segment.
        assert_eq!(segment_dist2((0, 0, 0), (10, 0, 0), (5, 3, 4)), 25);
        assert_eq!(segment_dist2((0, 0, 0), (10, 0, 0), (-3, 4, 0)), 25);
        assert_eq!(segment_dist2((0, 0, 0), (10, 0, 0), (13, 0, 4)), 25);
        assert_eq!(segment_dist2((0, 0, 0), (10, 0, 0), (4, 0, 0)), 0);
    }

    #[test]
    fn planets_take_roman_numerals() {
        let all: Vec<String> = [1, 2, 3, 4, 9, 14, 40].map(roman).into();
        assert_eq!(all, ["I", "II", "III", "IV", "IX", "XIV", "XL"]);
    }
}
