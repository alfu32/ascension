// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 241: a brain told to found its cities further apart than the rules require
//! (`Brain::set_city_spacing`, for the movie) keeps every city it founds that far from every
//! other; without the option, or with one no wider than the rules', it plays exactly as before.
//! Where no site is that far it founds at the rules' spacing, unless the spacing is strict
//! (`Brain::set_city_spacing_strict`). The same start twice gives the same state.

mod common;

use common::rules;
use rom_ai::Brain;
use rom_rules::{DefId, ResourceKind, Rules};
use rom_sim::{BodyId, MapGrid, MatchOptions, Player, PlayerId, Pos, World};
use std::{collections::BTreeMap, sync::Arc};

const P1: PlayerId = PlayerId(1);
/// The movie's spacing: two city areas grown to their cap (16 + 8 tiles) and a gap.
const MOVIE_SPACING: i64 = 52_000;
/// Side of the open world in tiles.
const SIDE: u32 = 192;
/// Ticks the brain plays.
const TICKS: u64 = 2_500;

fn id(rules: &Rules, key: &str) -> DefId {
    rules.id_of(key).unwrap_or_else(|| panic!("{key}"))
}

/// An open world of the city's ground, `SIDE` tiles square, with a block of every node terrain
/// beside the middle; player one in the age that allows free colonisation (Enlightenment), with
/// the first `civic` civic levels (a city limit of one more) and plenty of every resource, its
/// city in the middle and five builders.
fn start(rules: &Arc<Rules>, civic: u32) -> World {
    let city_type = rules
        .entity_types
        .values()
        .find(|t| t.territory.as_ref().is_some_and(|t| t.is_city))
        .expect("city");
    let ground = city_type
        .placement_rules
        .iter()
        .find(|r| r.rule == rom_rules::PlacementKind::OnTerrain)
        .and_then(|r| r.ref_def_id)
        .expect("the city names its ground");
    let node_terrains: Vec<DefId> = rules
        .entity_types
        .values()
        .filter_map(|t| t.gather_site.as_ref())
        .filter(|s| s.slots_per_node > 0)
        .filter_map(|s| s.needs_node_terrain_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let side = SIDE as i32;
    let mut terrain = vec![ground; (SIDE * SIDE) as usize];
    let (cx, cy) = (side / 2, side / 2);
    for (i, node) in node_terrains.iter().enumerate() {
        let x0 = cx - 18 + 14 * i as i32;
        for y in cy - 14..cy - 8 {
            for x in x0..x0 + 8 {
                terrain[(y * side + x) as usize] = *node;
            }
        }
    }
    let age = id(rules, "age.enlightenment");
    let mut techs: BTreeMap<DefId, u32> = (1..=civic)
        .map(|level| (id(rules, &format!("tech.civic.{level}")), 1))
        .collect();
    if let Some(tech) = rom_ai::handicap_tech(rules, "moderate") {
        techs.insert(tech, 1);
    }
    let faction = common::factions(rules, 1)[0];
    let players = vec![
        Player {
            id: PlayerId(0),
            team: 0,
            faction,
            age,
            resources: BTreeMap::new(),
            techs: BTreeMap::new(),
        },
        Player {
            id: P1,
            team: 1,
            faction,
            age,
            resources: rules
                .resources
                .values()
                .filter(|r| r.kind == ResourceKind::Base)
                .map(|r| (r.id, 50_000))
                .collect(),
            techs,
        },
    ];
    let mut world = World::new(
        Arc::clone(rules),
        MapGrid::new(SIDE, SIDE, terrain).unwrap(),
        7,
        players,
    )
    .unwrap()
    .with_match_options(MatchOptions {
        victories: Default::default(),
        ..MatchOptions::default()
    })
    .unwrap();
    world.reveal_terrain(P1, BodyId(0));
    let centre = Pos::flat(cx * 1000 + 500, cy * 1000 + 500);
    world.place_for_setup(city_type.id, P1, centre).unwrap();
    let builder = rules
        .entity_types
        .values()
        .find(|et| et.builder.is_some() && et.movement.is_some())
        .expect("builder")
        .id;
    for (dx, dy) in [(5000, 0), (0, 5000), (-5000, 0), (0, -5000), (4000, 4000)] {
        let at = world.offset(centre, dx, dy);
        world.spawn(builder, P1, at).unwrap();
    }
    world
}

/// Plays the start (four civic levels) for `TICKS` ticks with the brain's city spacing set to
/// `spacing` (left unset for `None` when `set` is false); returns the positions of player one's
/// cities and the state hash.
fn play(spacing: Option<i64>, set: bool) -> (Vec<Pos>, u64) {
    play_with(spacing, set, false, 4, TICKS)
}

/// [`play`] with the spacing `strict` or not, `civic` civic levels and `ticks` ticks.
fn play_with(
    spacing: Option<i64>,
    set: bool,
    strict: bool,
    civic: u32,
    ticks: u64,
) -> (Vec<Pos>, u64) {
    let rules = rules();
    let mut world = start(&rules, civic);
    let mut brain = Brain::new(rules, P1, "balanced", "moderate", 7).unwrap();
    if set {
        brain.set_city_spacing(spacing);
        brain.set_city_spacing_strict(strict);
    }
    assert_eq!(brain.city_spacing(), spacing);
    assert_eq!(brain.city_spacing_strict(), set && strict);
    for _ in 0..ticks {
        brain.step(&mut world);
        world.step();
    }
    let cities = world
        .cities(P1)
        .into_iter()
        .filter_map(|c| world.entity(c).map(|e| e.pos))
        .collect();
    (cities, world.hash())
}

/// The smallest distance between two of the cities, in milli-tiles.
fn nearest(world_cities: &[Pos]) -> Option<u64> {
    let mut least = None;
    for (i, a) in world_cities.iter().enumerate() {
        for b in &world_cities[i + 1..] {
            let d = a.distance(*b);
            least = Some(least.map_or(d, |l: u64| l.min(d)));
        }
    }
    least
}

#[test]
fn a_brain_with_a_wider_city_spacing_founds_its_cities_that_far_apart() {
    let rules_spacing = rules().constant("city.spacing").expect("city spacing");
    assert!(MOVIE_SPACING > rules_spacing);
    let (wide, hash) = play(Some(MOVIE_SPACING), true);
    assert!(wide.len() >= 3, "the brain founds cities: {wide:?}");
    let least = nearest(&wide).unwrap();
    assert!(
        least >= MOVIE_SPACING as u64,
        "no two cities closer than the brain's spacing: {least} in {wide:?}"
    );
    // The same start twice gives the same state.
    assert_eq!(play(Some(MOVIE_SPACING), true), (wide, hash));
}

#[test]
fn without_a_wider_city_spacing_the_brain_plays_as_before() {
    let rules_spacing = rules().constant("city.spacing").expect("city spacing");
    let (before, hash) = play(None, false);
    assert!(before.len() >= 3, "the brain founds cities: {before:?}");
    // Its own cities stand closer than the movie's spacing: the rules' spacing is the bound.
    assert!(nearest(&before).unwrap() < MOVIE_SPACING as u64);
    assert!(nearest(&before).unwrap() >= rules_spacing as u64);
    assert_eq!(play(None, true), (before.clone(), hash));
    // A spacing no wider than the rules' changes nothing.
    assert_eq!(play(Some(rules_spacing), true), (before, hash));
}

/// The open world has room for only a few cities 80 tiles apart, fewer than the city limit
/// (nine with eight civic levels). Without strict spacing the brain founds the rest at the rules'
/// spacing; with it, it founds none nearer than 80 tiles. Strict twice gives the same state.
#[test]
fn a_strict_city_spacing_is_never_given_up() {
    const WIDE: i64 = 80_000;
    const LONG: u64 = 6_000;
    let (loose, _) = play_with(Some(WIDE), true, false, 8, LONG);
    let (strict, hash) = play_with(Some(WIDE), true, true, 8, LONG);
    assert!(strict.len() >= 2, "the brain founds cities: {strict:?}");
    let least = nearest(&strict).unwrap();
    assert!(
        least >= WIDE as u64,
        "no two cities closer than the strict spacing: {least} in {strict:?}"
    );
    assert!(
        loose.len() > strict.len() && nearest(&loose).unwrap() < WIDE as u64,
        "without strict spacing the brain falls back: {loose:?} against {strict:?}"
    );
    assert_eq!(play_with(Some(WIDE), true, true, 8, LONG), (strict, hash));
}
