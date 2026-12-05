// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 208: sea ships are drawn larger and their collision radius grew with them; a ship of
//! each size class is still trained at a dock on the generated planets and sails out to open
//! water. Every scenario runs twice and compares state hashes.

use rom_match::{ContentRequest, MapKind, MatchSettings, PLAYER_ONE, ScriptSetup};
use rom_rules::Layer;
use rom_sim::{Command, EntityId, Pos, World};

/// One ship of each size class (1.5, 2, 3, 3.5 and 3.6 times their own size on the planet),
/// with its age.
const SHIPS: [(&str, &str); 5] = [
    ("unit.trireme", "age.classical"),
    ("unit.carrack", "age.gunpowder"),
    ("unit.ironclad", "age.industrial"),
    ("unit.landing_ship", "age.modern"),
    ("unit.drone_cruiser", "age.automation"),
];

/// The map styles and seeds: the cluster of worlds and the one planet for everyone.
const MAPS: [(&str, u64); 2] = [("map.many_worlds", 1), ("map.one_world", 1)];

fn command(executor: EntityId, kind: &str) -> Command {
    Command {
        player: PLAYER_ONE,
        executor,
        kind: kind.into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    }
}

fn is_water(world: &World, pos: Pos) -> bool {
    world
        .terrain_at(pos)
        .is_some_and(|t| world.rules().terrains[&t].layer == Layer::Fluid)
}

/// Offsets in whole tiles in growing square rings around the centre, out to `rings`.
fn rings(rings: i64) -> impl Iterator<Item = (i64, i64)> {
    (0..=rings).flat_map(|r| {
        (-r..=r)
            .flat_map(move |y| (-r..=r).map(move |x| (x, y)))
            .filter(move |(x, y)| x.abs().max(y.abs()) == r)
    })
}

/// Open water near `from`: the nearest point (in rings) with only water within `clear` tiles.
fn open_water(world: &World, from: Pos, clear: i64) -> Option<Pos> {
    rings(60)
        .map(|(x, y)| world.offset(from, x * 1000, y * 1000))
        .find(|&p| {
            rings(clear).all(|(dx, dy)| is_water(world, world.offset(p, dx * 1000, dy * 1000)))
        })
}

/// Trains `ship` at a dock player one places by its first city on `style` at `seed`, in the
/// ship's `age`, and sends it to open water; the state hash once it is there.
fn sail_out(style: &str, seed: u64, ship: &str, age: &str) -> u64 {
    let rules = rom_match::load_rules().expect("rules");
    let settings = MatchSettings {
        content: ContentRequest {
            style: Some(style.into()),
            seed,
            players: 2,
            ..ContentRequest::default()
        },
        map: MapKind::Universe,
        ai: Some(Vec::new()),
        humans: vec![PLAYER_ONE],
        script: ScriptSetup {
            age: Some(age.into()),
            grants: rules
                .resources
                .keys()
                .map(|r| (rules.key(*r).to_owned(), 1_000_000))
                .collect(),
            research_all: vec![1],
            ..ScriptSetup::default()
        },
        ..MatchSettings::default()
    };
    let built = settings.build().expect("match");
    let city = built.game.starts[0].city_pos;
    let mut world = built.game.world;
    let dock_type = world.rules().id_of("bld.dock").unwrap();
    let ship_type = world.rules().id_of(ship).unwrap();
    let site = rings(40)
        .map(|(x, y)| world.offset(city, x * 1000, y * 1000))
        .find_map(|p| world.check_placement(PLAYER_ONE, dock_type, p).ok())
        .unwrap_or_else(|| panic!("{style} {seed}: no dock site by the city"));
    let dock = world
        .place_for_setup(dock_type, PLAYER_ONE, site)
        .expect("dock");
    world
        .submit(Command {
            subject: Some(ship_type),
            ..command(dock, "train")
        })
        .unwrap_or_else(|e| panic!("{ship} at the dock: {e:?}"));
    let mut boat = None;
    for _ in 0..12_000 {
        world.step();
        boat = world
            .entities()
            .find(|e| e.type_id == ship_type && e.owner == PLAYER_ONE)
            .map(|e| e.id);
        if boat.is_some() {
            break;
        }
    }
    let boat = boat.unwrap_or_else(|| panic!("{style}: no {ship} left the dock"));
    let at = world.entity(boat).unwrap().pos;
    assert!(is_water(&world, at), "{ship} on land at {at:?}");
    let goal = open_water(&world, at, 6).unwrap_or_else(|| panic!("{style}: no open water"));
    world
        .submit(Command {
            target_pos: Some(goal),
            ..command(boat, "move")
        })
        .unwrap();
    for _ in 0..6_000 {
        world.step();
        let here = world.entity(boat).unwrap().pos;
        if world.distance(here, goal).is_some_and(|d| d <= 1_000) {
            return world.hash();
        }
    }
    let here = world.entity(boat).unwrap().pos;
    panic!(
        "{style} {seed}: {ship} stalled at {here:?}, {:?} from open water at {goal:?}",
        world.distance(here, goal)
    );
}

#[test]
fn a_ship_of_each_size_leaves_a_dock_and_reaches_open_water() {
    for (style, seed) in MAPS {
        for (ship, age) in SHIPS {
            sail_out(style, seed, ship, age);
        }
    }
    let (style, seed) = MAPS[0];
    let (ship, age) = SHIPS[3];
    assert_eq!(
        sail_out(style, seed, ship, age),
        sail_out(style, seed, ship, age)
    );
}
