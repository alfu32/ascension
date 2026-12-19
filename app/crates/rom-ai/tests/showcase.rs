// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 248: the movie's options of the brain, each off by default. With
//! `Brain::set_garrison_outside` the buildings that train soldiers and the forts stand outside the
//! city's grown economic radius, round the fort; with `set_city_walls` the capital is ringed
//! with walls, gates and towers beside them, and its people still get in and out; with
//! `set_air_patrol` aircraft fly a patrol round the capital; with `set_sea_patrol` warships
//! patrol the water nearest it. Each option, on, runs the same start twice to the same state.

mod common;

use common::rules;
use rom_ai::Brain;
use rom_rules::{DefId, EntityClass, Layer, PlacementKind, ProductionMode, ResourceKind, Rules};
use rom_sim::{BodyId, Entity, MapGrid, MatchOptions, Player, PlayerId, Pos, World};
use std::{collections::BTreeMap, sync::Arc};

const P1: PlayerId = PlayerId(1);
/// Side of the world in tiles.
const SIDE: i32 = 160;
/// The city's tile.
const CITY: (i32, i32) = (70, 80);
/// The first column of the sea, east of the city: shallows, then deep water.
const SEA: i32 = 106;
/// Width of the shallows along the shore.
const SHALLOWS: i32 = 3;

/// Which options a run turns on.
#[derive(Clone, Copy, Default)]
struct Options {
    garrison: bool,
    walls: bool,
    air: bool,
    sea: bool,
}

fn age(rules: &Rules, ordinal: i64) -> DefId {
    rules
        .ages
        .values()
        .find(|a| a.ordinal == ordinal)
        .expect("age")
        .id
}

/// A type that fights and moves on water and on no buildable ground: a warship.
fn is_warship(rules: &Rules, type_id: DefId) -> bool {
    let et = &rules.entity_types[&type_id];
    let Some(class) = et.movement.as_ref().map(|m| m.movement_class_id) else {
        return false;
    };
    let crosses = |layer: Layer, buildable_only: bool| {
        rules
            .movement_class_terrain
            .get(&class)
            .into_iter()
            .flatten()
            .any(|row| {
                let t = &rules.terrains[&row.terrain_id];
                row.speed_pct > 0 && t.layer == layer && (t.buildable || !buildable_only)
            })
    };
    et.class == EntityClass::Unit
        && !et.weapons.is_empty()
        && !rules.movement_classes[&class].flies
        && crosses(Layer::Fluid, false)
        && !crosses(Layer::Ground, true)
}

/// The building that trains warships, and the shore terrain it must stand beside.
fn dock(rules: &Rules) -> (DefId, DefId) {
    let dock = rules
        .entity_types
        .values()
        .find(|et| {
            et.class == EntityClass::Building
                && rules
                    .production
                    .get(&et.id)
                    .into_iter()
                    .flatten()
                    .any(|row| {
                        row.mode == ProductionMode::Train && is_warship(rules, row.product_def_id)
                    })
        })
        .expect("a dock");
    let shore = dock
        .placement_rules
        .iter()
        .find(|r| r.rule == PlacementKind::AdjacentTerrain)
        .and_then(|r| r.ref_def_id)
        .expect("the dock names its shore");
    (dock.id, shore)
}

/// An open world with a block of every node terrain beside the city and a sea to the east;
/// player one in the age of `ordinal` with everything of it researched, 50 000 of every base
/// resource, its city and eight builders.
fn start(rules: &Arc<Rules>, ordinal: i64) -> World {
    let city_type = rules
        .entity_types
        .values()
        .find(|t| t.territory.as_ref().is_some_and(|t| t.is_city))
        .expect("city");
    let ground = city_type
        .placement_rules
        .iter()
        .find(|r| r.rule == PlacementKind::OnTerrain)
        .and_then(|r| r.ref_def_id)
        .expect("the city names its ground");
    let (_, shallows) = dock(rules);
    let warship = rules
        .entity_types
        .keys()
        .copied()
        .find(|t| is_warship(rules, *t))
        .expect("a warship");
    let class = rules.entity_types[&warship]
        .movement
        .as_ref()
        .unwrap()
        .movement_class_id;
    let deep = rules.movement_class_terrain[&class]
        .iter()
        .map(|r| r.terrain_id)
        .find(|t| *t != shallows && rules.terrains[t].layer == Layer::Fluid)
        .expect("deep water");
    let nodes: Vec<DefId> = rules
        .entity_types
        .values()
        .filter_map(|t| t.gather_site.as_ref())
        .filter(|s| s.slots_per_node > 0)
        .filter_map(|s| s.needs_node_terrain_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut terrain = vec![ground; (SIDE * SIDE) as usize];
    for y in 0..SIDE {
        for x in SEA..SIDE {
            terrain[(y * SIDE + x) as usize] = if x < SEA + SHALLOWS { shallows } else { deep };
        }
    }
    let (cx, cy) = CITY;
    for (i, node) in nodes.iter().enumerate() {
        let x0 = cx - 18 + 14 * i as i32;
        for y in cy - 14..cy - 8 {
            for x in x0..x0 + 8 {
                terrain[(y * SIDE + x) as usize] = *node;
            }
        }
    }
    let faction = common::factions(rules, 1)[0];
    let player = |id: u32| Player {
        id: PlayerId(id),
        team: id,
        faction,
        age: age(rules, ordinal),
        resources: if id == 0 {
            BTreeMap::new()
        } else {
            rules
                .resources
                .values()
                .filter(|r| r.kind == ResourceKind::Base)
                .map(|r| (r.id, 50_000))
                .collect()
        },
        techs: BTreeMap::new(),
    };
    let mut world = World::new(
        Arc::clone(rules),
        MapGrid::new(SIDE as u32, SIDE as u32, terrain).unwrap(),
        11,
        vec![player(0), player(1)],
    )
    .unwrap()
    .with_match_options(MatchOptions {
        victories: Default::default(),
        ..MatchOptions::default()
    })
    .unwrap();
    world.complete_research_for_setup(P1).unwrap();
    world.reveal_terrain(P1, BodyId(0));
    let centre = Pos::flat(cx * 1000 + 500, cy * 1000 + 500);
    world.place_for_setup(city_type.id, P1, centre).unwrap();
    let builder = rules
        .entity_types
        .values()
        .find(|et| et.builder.is_some() && et.movement.is_some())
        .expect("builder")
        .id;
    for (dx, dy) in [
        (5000, 0),
        (0, 5000),
        (-5000, 0),
        (0, -5000),
        (4000, 4000),
        (-4000, 4000),
        (4000, -4000),
        (-4000, -4000),
    ] {
        world
            .spawn(builder, P1, world.offset(centre, dx, dy))
            .unwrap();
    }
    world
}

/// Plays the start in the age of `ordinal` for `ticks` ticks with `options` on.
fn play(ordinal: i64, options: Options, ticks: u64) -> World {
    let rules = rules();
    let mut world = start(&rules, ordinal);
    let mut brain = Brain::new(rules, P1, "balanced", "toughest", 11).unwrap();
    brain.set_garrison_outside(options.garrison);
    brain.set_city_walls(options.walls);
    brain.set_air_patrol(options.air);
    brain.set_sea_patrol(options.sea);
    assert_eq!(
        (
            brain.garrison_outside(),
            brain.city_walls(),
            brain.air_patrol(),
            brain.sea_patrol()
        ),
        (options.garrison, options.walls, options.air, options.sea)
    );
    for _ in 0..ticks {
        brain.step(&mut world);
        world.step();
    }
    world
}

fn centre() -> Pos {
    Pos::flat(CITY.0 * 1000 + 500, CITY.1 * 1000 + 500)
}

/// The farthest economic radius the city can grow to.
fn grown(rules: &Rules) -> i64 {
    let city = rules
        .entity_types
        .values()
        .find(|t| t.territory.as_ref().is_some_and(|t| t.is_city))
        .expect("city");
    city.territory.as_ref().unwrap().economic_radius
        + rules
            .constant("city.radius_from_buildings_max")
            .unwrap_or(0)
}

fn has_tag(rules: &Rules, def: DefId, key: &str) -> bool {
    rules
        .tags
        .values()
        .find(|t| t.key == key)
        .is_some_and(|t| rules.has_tag(def, t.id))
}

/// Own buildings that train soldiers (a weapon, a move, no work) or are forts, other than those
/// bound to the shore.
fn garrison(world: &World) -> Vec<&Entity> {
    let rules = world.rules();
    world
        .entities()
        .filter(|e| e.owner == P1)
        .filter(|e| {
            let et = &rules.entity_types[&e.type_id];
            et.class == EntityClass::Building
                && et.territory.as_ref().is_none_or(|t| !t.is_city)
                && !et
                    .placement_rules
                    .iter()
                    .any(|r| r.rule == PlacementKind::AdjacentTerrain)
                && (has_tag(rules, e.type_id, "fort")
                    || rules
                        .production
                        .get(&e.type_id)
                        .into_iter()
                        .flatten()
                        .any(|row| {
                            let unit = &rules.entity_types.get(&row.product_def_id);
                            row.mode == ProductionMode::Train
                                && unit.is_some_and(|u| {
                                    u.class == EntityClass::Unit
                                        && !u.weapons.is_empty()
                                        && u.harvester.is_empty()
                                        && u.builder.is_none()
                                })
                        }))
        })
        .collect()
}

#[test]
fn garrison_outside_puts_the_soldiers_buildings_round_a_fort_beyond_the_city() {
    const TICKS: u64 = 4_000;
    let on = Options {
        garrison: true,
        ..Options::default()
    };
    let world = play(2, on, TICKS);
    let rules = world.rules().clone();
    let hash = world.hash();
    let built = garrison(&world);
    assert!(
        built.len() >= 2,
        "the brain built soldiers' buildings: {}",
        built.len()
    );
    assert!(
        built.iter().any(|e| has_tag(&rules, e.type_id, "fort")),
        "a fort among them"
    );
    let inner = grown(&rules) as u64;
    for e in &built {
        let d = centre().distance(e.pos);
        assert!(
            d > inner,
            "{} stands {d} from the centre, inside the grown radius {inner}",
            rules.key(e.type_id)
        );
    }
    // Grouped: every one within a few buildings of a fort.
    let forts: Vec<Pos> = built
        .iter()
        .filter(|e| has_tag(&rules, e.type_id, "fort"))
        .map(|e| e.pos)
        .collect();
    for e in &built {
        let near = forts.iter().map(|f| f.distance(e.pos)).min().unwrap();
        assert!(
            near <= 20_000,
            "{} stands {near} from the nearest fort",
            rules.key(e.type_id)
        );
    }
    // The same start twice gives the same state.
    assert_eq!(play(2, on, TICKS).hash(), hash);
    // Off, the brain builds them inside the city as before.
    let off = play(2, Options::default(), TICKS);
    assert!(
        garrison(&off)
            .iter()
            .any(|e| centre().distance(e.pos) <= inner),
        "without the option the soldiers' buildings stand in the city"
    );
}

#[test]
fn city_walls_ring_the_capital_with_gates_and_towers_and_keep_the_way_open() {
    const TICKS: u64 = 6_000;
    let on = Options {
        walls: true,
        ..Options::default()
    };
    let world = play(1, on, TICKS);
    let rules = world.rules().clone();
    let hash = world.hash();
    // The ring stands at four fifths of the city's border radius.
    let border = rules
        .entity_types
        .values()
        .find(|t| t.territory.as_ref().is_some_and(|t| t.is_city))
        .and_then(|t| t.territory.as_ref())
        .unwrap()
        .border_radius;
    let ring = border * 80 / 100;
    let near_ring = |e: &&Entity| (centre().distance(e.pos) as i64 - ring).abs() <= 4000;
    let fortifications: Vec<&Entity> = world
        .entities()
        .filter(|e| e.owner == P1 && rules.entity_types[&e.type_id].fortification.is_some())
        .filter(near_ring)
        .collect();
    let gates = fortifications
        .iter()
        .filter(|e| {
            rules.entity_types[&e.type_id]
                .fortification
                .as_ref()
                .is_some_and(|f| f.gate)
        })
        .count();
    let finished = fortifications
        .iter()
        .filter(|e| e.build_progress.is_none())
        .count();
    assert!(
        fortifications.len() >= 60 && finished >= 30,
        "the ring stands: {} sites, {finished} finished",
        fortifications.len()
    );
    assert!(gates >= 3, "gates in the ring: {gates}");
    let towers = world
        .entities()
        .filter(|e| e.owner == P1 && has_tag(&rules, e.type_id, "tower"))
        .filter(|e| (centre().distance(e.pos) as i64 - ring).abs() <= 6000)
        .count();
    assert!(towers >= 2, "towers beside the gates: {towers}");
    // People still get in and out: a builder in the city reaches the ground beyond the ring.
    let builder = rules
        .entity_types
        .values()
        .find(|et| et.builder.is_some() && et.movement.is_some())
        .unwrap()
        .id;
    let inside = world.offset(centre(), 6000, 0);
    for k in 0..4 {
        let (dx, dy) = [(1, 0), (0, 1), (-1, 0), (0, -1)][k];
        // Beyond the ring, short of the sea to the east.
        let outside = world.offset(centre(), dx * (ring + 2500), dy * (ring + 2500));
        assert_eq!(
            world.reachable_for(P1, builder, inside, outside),
            Some(true),
            "the way out toward {k} stays open"
        );
    }
    assert_eq!(play(1, on, TICKS).hash(), hash);
}

/// Own units with a patrol order whose type passes `test`.
fn patrolling(world: &World, test: impl Fn(DefId) -> bool) -> usize {
    world
        .entities()
        .filter(|e| e.owner == P1 && test(e.type_id))
        .filter(|e| e.orders().iter().any(|o| o.kind == "patrol"))
        .count()
}

#[test]
fn air_patrol_flies_aircraft_round_the_capital() {
    const TICKS: u64 = 5_000;
    let on = Options {
        air: true,
        ..Options::default()
    };
    let world = play(6, on, TICKS);
    let hash = world.hash();
    let flying = patrolling(&world, |t| world.is_aircraft_type(t));
    assert!(flying >= 2, "aircraft on patrol: {flying}");
    assert_eq!(play(6, on, TICKS).hash(), hash);
    let off = play(6, Options::default(), TICKS);
    assert_eq!(patrolling(&off, |t| off.is_aircraft_type(t)), 0);
}

#[test]
fn sea_patrol_sails_warships_off_the_capital() {
    // The patrol's ships are upgraded with the ages (frigates to ironclads to dreadnoughts);
    // after an upgrade the patrol is given again at the next thought.
    const TICKS: u64 = 5_600;
    let on = Options {
        sea: true,
        ..Options::default()
    };
    let world = play(3, on, TICKS);
    let rules = world.rules().clone();
    let hash = world.hash();
    let ships = patrolling(&world, |t| is_warship(&rules, t));
    assert!(ships >= 2, "warships on patrol: {ships}");
    assert_eq!(play(3, on, TICKS).hash(), hash);
    let off = play(3, Options::default(), TICKS);
    assert_eq!(patrolling(&off, |t| is_warship(&rules, t)), 0);
}
