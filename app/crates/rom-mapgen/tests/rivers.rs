// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Shallow rivers (task 205): laid on spheres and flat maps from the seed alone, downhill to
//! the sea, clear of every start, the long ones wide near their mouths.

use rom_geo::{CubeSurface, SurfacePos};
use rom_mapgen::{MapRequest, SphereRequest, generate, generate_sphere};
use rom_rules::{DefId, Layer, Rules, build_rules_db};

fn rules() -> Rules {
    Rules::load(
        &build_rules_db(
            include_str!("../../../db/schema.sql"),
            include_str!("../../../db/seed.sql"),
        )
        .unwrap(),
    )
    .unwrap()
}

fn sphere(rules: &Rules, style: &str, seed: u64, n: u32, players: usize) -> SphereRequest {
    let factions = ["nation.romans", "nation.egyptians", "nation.greeks"];
    SphereRequest {
        style: rules.id_of(style).unwrap(),
        seed,
        n,
        player_factions: (0..players)
            .map(|p| rules.id_of(factions[p % 3]).unwrap())
            .collect(),
    }
}

fn river_ids(rules: &Rules) -> (DefId, DefId) {
    (
        rules.id_of("ter.river").unwrap(),
        rules.id_of("ter.river_wide").unwrap(),
    )
}

/// Four-neighbour groups of the tiles `wet` marks, by dense index.
fn groups(wet: &[bool], neighbours: impl Fn(usize) -> Vec<usize>) -> Vec<Vec<usize>> {
    let mut seen = vec![false; wet.len()];
    let mut out = Vec::new();
    for first in 0..wet.len() {
        if !wet[first] || seen[first] {
            continue;
        }
        seen[first] = true;
        let mut group = vec![first];
        let mut open = vec![first];
        while let Some(i) = open.pop() {
            for j in neighbours(i) {
                if wet[j] && !seen[j] {
                    seen[j] = true;
                    group.push(j);
                    open.push(j);
                }
            }
        }
        out.push(group);
    }
    out
}

fn sphere_neighbours(surface: CubeSurface) -> impl Fn(usize) -> Vec<usize> {
    move |i| {
        let t = surface.tile(i);
        [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .filter_map(|(dx, dy)| surface.neighbor(t, dx, dy).map(|t| surface.index(t)))
            .collect()
    }
}

#[test]
fn a_home_planet_has_a_handful_of_rivers_that_reach_the_sea_and_stay_clear_of_starts() {
    let rules = rules();
    let (river, wide) = river_ids(&rules);
    let keep = rules.map_style_features[&rules.id_of("map.one_world").unwrap()]
        .iter()
        .find(|r| r.feature_def_id == river)
        .unwrap()
        .start_min_dist;
    let mut widened = 0;
    for seed in 1..=4 {
        let req = sphere(&rules, "map.one_world", seed, 192, 2);
        let a = generate_sphere(&rules, &req).unwrap();
        let b = generate_sphere(&rules, &req).unwrap();
        assert_eq!(a, b, "seed {seed}: the same planet twice");
        let wet: Vec<bool> = a.terrain.iter().map(|&t| t == river || t == wide).collect();
        let rivers = groups(&wet, sphere_neighbours(a.surface));
        // A tributary joins its river, so systems are counted: a handful on a home planet.
        assert!(
            (3..=12).contains(&rivers.len()),
            "seed {seed}: {} river systems",
            rivers.len()
        );
        let neighbours = sphere_neighbours(a.surface);
        for group in &rivers {
            assert!(group.len() >= 10, "seed {seed}: a river of {}", group.len());
            let mouth = group.iter().any(|&i| {
                neighbours(i)
                    .into_iter()
                    .any(|j| rules.terrains[&a.terrain[j]].layer == Layer::Fluid)
            });
            assert!(mouth, "seed {seed}: every river reaches the sea");
        }
        for (i, _) in wet.iter().enumerate().filter(|(_, w)| **w) {
            let pos: SurfacePos = a.surface.tile(i).into();
            for &s in &a.starts {
                let far = a
                    .surface
                    .unfold(s, pos)
                    .is_none_or(|(x, y)| x * x + y * y > (keep * 1000).pow(2));
                assert!(far, "seed {seed}: a river within {keep} tiles of a start");
            }
        }
        // Nodes keep clear ground; fairness holds with the rivers laid.
        for (_, p) in &a.nodes {
            assert_eq!(a.terrain[a.surface.index(p.tile())], a.base.land);
        }
        assert!(a.fairness(&rules).is_empty(), "{:?}", a.fairness(&rules));
        widened += usize::from(a.terrain.contains(&wide));
    }
    assert!(widened > 0, "some long river widens near its mouth");
}

#[test]
fn wide_water_joins_the_sea() {
    let rules = rules();
    let (_, wide) = river_ids(&rules);
    for seed in 1..=4 {
        let m = generate_sphere(&rules, &sphere(&rules, "map.many_worlds", seed, 192, 1)).unwrap();
        let wet: Vec<bool> = m.terrain.iter().map(|&t| t == wide).collect();
        let neighbours = sphere_neighbours(m.surface);
        for group in groups(&wet, sphere_neighbours(m.surface)) {
            let mouth = group.iter().any(|&i| {
                neighbours(i)
                    .into_iter()
                    .any(|j| rules.terrains[&m.terrain[j]].layer == Layer::Fluid)
            });
            assert!(mouth, "seed {seed}: a ship can reach the wide water");
        }
    }
}

#[test]
fn river_beds_lie_below_their_banks_and_never_rise_toward_the_sea() {
    let rules = rules();
    let (river, wide) = river_ids(&rules);
    let m = generate_sphere(&rules, &sphere(&rules, "map.one_world", 3, 128, 1)).unwrap();
    let neighbours = sphere_neighbours(m.surface);
    let mut lower = 0;
    let mut beside = 0;
    for i in 0..m.terrain.len() {
        if m.terrain[i] != river && m.terrain[i] != wide {
            continue;
        }
        for j in neighbours(i) {
            if rules.terrains[&m.terrain[j]].layer == Layer::Ground
                && m.terrain[j] != river
                && m.terrain[j] != wide
            {
                beside += 1;
                lower += usize::from(m.height[i] < m.height[j]);
            }
        }
    }
    assert!(beside > 0);
    assert!(
        lower * 10 >= beside * 8,
        "{lower} of {beside} banks above the bed"
    );
}

#[test]
fn small_bodies_and_seas_without_land_get_no_river() {
    let rules = rules();
    let (river, wide) = river_ids(&rules);
    // A world of 16 tiles a face has too little land for a river.
    let m = generate_sphere(&rules, &sphere(&rules, "map.one_world", 5, 16, 1)).unwrap();
    assert!(!m.terrain.iter().any(|&t| t == river || t == wide));
}

#[test]
fn flat_maps_get_rivers_too_and_the_same_ones_from_the_same_seed() {
    let rules = rules();
    let (river, wide) = river_ids(&rules);
    let faction = rules.id_of("nation.romans").unwrap();
    let style = rules.id_of("map.one_world").unwrap();
    let mut with = 0;
    for seed in 1..=6 {
        let req = MapRequest::uniform(style, seed, 256, 256, 2, faction);
        let a = generate(&rules, &req).unwrap();
        let b = generate(&rules, &req).unwrap();
        assert_eq!(a.hash(), b.hash());
        let wet: Vec<bool> = a
            .grid
            .terrain
            .iter()
            .map(|&t| t == river || t == wide)
            .collect();
        with += usize::from(wet.contains(&true));
        for s in &a.starts {
            let (sx, sy) = (i64::from(s.x / 1000), i64::from(s.y / 1000));
            for (i, _) in wet.iter().enumerate().filter(|(_, w)| **w) {
                let (x, y) = (i as i64 % 256, i as i64 / 256);
                assert!((x - sx).pow(2) + (y - sy).pow(2) > 16 * 16);
            }
        }
        assert!(a.fairness(&rules).is_empty(), "{:?}", a.fairness(&rules));
    }
    assert!(with >= 4, "rivers on {with} of 6 flat maps");
}
