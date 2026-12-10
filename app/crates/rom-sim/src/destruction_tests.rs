// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 234: the evil path. An ascended player of the evil destroys five cities (buildings to
//! ruins, the units in the area dead), which opens planetary destruction; it destroys five
//! bodies, the last a planet with a player's last city, who is then defeated; it destroys five
//! star systems with their bodies, ships and routes, and the fifth wins the match. Never an
//! ally's, never the galactic centre. Run twice with equal state hashes, and restored from a
//! snapshot in the middle.

use crate::{
    AscendedPath, BodyId, BodyInfo, Command, DESTROY_CITY, DESTROY_PLANET, DESTROY_STAR,
    DormantSurface, EndReason, EntityId, PlanetSurface, Player, PlayerId, PlayerStatus, Pos,
    RouteInfo, Side, SimError, SystemInfo, UniverseSetup, World,
};
use rom_geo::CubeSurface;
use rom_rules::{BodyKind, Rules, build_rules_db};
use std::{collections::BTreeMap, sync::Arc};

/// The evil, ascended.
const EVIL: PlayerId = PlayerId(2);
/// Six cities on the home planet, one on each face.
const MANY: PlayerId = PlayerId(3);
/// One city on planet B, in system 2.
const LONE: PlayerId = PlayerId(4);
/// The evil's ally: a city on planet C, in system 3.
const ALLY: PlayerId = PlayerId(5);
const HOME: BodyId = BodyId(2);
const PLANET_B: BodyId = BodyId(10);
const PLANET_C: BodyId = BodyId(12);
/// The resource bodies: three in the home system, one in system 2.
const ROCKS: [BodyId; 4] = [BodyId(3), BodyId(4), BodyId(5), BodyId(7)];
const N: u32 = 32;
const CITY_COOLDOWN: u64 = 30;
const PLANET_COOLDOWN: u64 = 50;
const STAR_COOLDOWN: u64 = 70;

fn rules() -> Arc<Rules> {
    let db = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    let mut rules = Rules::load(&db).unwrap();
    for (key, value) in [
        ("ascended.destroy_city_cooldown", CITY_COOLDOWN),
        ("ascended.destroy_planet_cooldown", PLANET_COOLDOWN),
        ("ascended.destroy_star_cooldown", STAR_COOLDOWN),
    ] {
        rules.game_constants.get_mut(key).unwrap().value = value as i64;
    }
    Arc::new(rules)
}

/// Systems 1 to 8 in a line (system 4 is the celestial home: a black hole, no route): the home
/// system holds the home planet and three ore bodies, system 2 planet B and an ore body, system
/// 3 the ally's planet C, systems 5 to 8 nothing but their stars.
fn world() -> World {
    let rules = rules();
    let ore = rules.id_of("node.ore_asteroid").unwrap();
    let barren = rules.id_of("ter.barren").unwrap();
    let plain = rules.id_of("ter.plain").unwrap();
    let body = |id: u32, system: u32, kind: BodyKind, orbit: i32| BodyInfo {
        id: BodyId(id),
        system,
        kind,
        name: format!("Body {id}"),
        orbit_radius: orbit,
        orbit_angle_mdeg: (id as i32 * 70_000) % 360_000,
        n: (kind == BodyKind::Habitable).then_some(N),
        home_race: None,
        node_type: (kind == BodyKind::Resource).then_some(ore),
    };
    let system = |id: u32, x: i32| SystemInfo {
        id,
        name: format!("System {id}"),
        x,
        y: 0,
        z: 0,
        constellation: String::new(),
        cluster: (id != 4).then_some(7),
    };
    let route = |a: u32, b: u32| RouteInfo {
        system_a: a,
        system_b: b,
        length: 300,
    };
    let planet = || PlanetSurface {
        surface: CubeSurface { n: N },
        terrain: vec![plain; 6 * (N * N) as usize],
        nodes: Vec::new(),
    };
    let setup = UniverseSetup {
        systems: [1, 2, 3, 4, 5, 6, 7, 8]
            .map(|id| system(id, id as i32 * 300))
            .to_vec(),
        bodies: vec![
            body(1, 1, BodyKind::Star, 0),
            body(2, 1, BodyKind::Habitable, 6000),
            body(3, 1, BodyKind::Resource, 2000),
            body(4, 1, BodyKind::Resource, 9000),
            body(5, 1, BodyKind::Resource, 12_000),
            body(6, 2, BodyKind::Star, 0),
            body(7, 2, BodyKind::Resource, 4000),
            body(9, 4, BodyKind::BlackHole, 0),
            body(10, 2, BodyKind::Habitable, 8000),
            body(11, 3, BodyKind::Star, 0),
            body(12, 3, BodyKind::Habitable, 5000),
            body(13, 5, BodyKind::Star, 0),
            body(14, 6, BodyKind::Star, 0),
            body(15, 7, BodyKind::Star, 0),
            body(16, 8, BodyKind::Star, 0),
        ],
        routes: vec![
            route(1, 2),
            route(2, 3),
            route(3, 5),
            route(1, 5),
            route(5, 6),
            route(6, 7),
            route(7, 8),
        ],
        planets: BTreeMap::from([(HOME, planet()), (PLANET_B, planet()), (PLANET_C, planet())]),
        figure: vec![(1, 2), (5, 6)],
        dormant: ROCKS
            .iter()
            .map(|b| {
                (
                    *b,
                    DormantSurface {
                        n: 8,
                        terrain: barren,
                    },
                )
            })
            .collect(),
    };
    let players = (1..=5)
        .map(|n| Player {
            id: PlayerId(n),
            // The evil and its ally share a team.
            team: if n == ALLY.0 { EVIL.0 } else { n },
            faction: rules.id_of("nation.romans").unwrap(),
            age: rules.id_of("age.expansion").unwrap(),
            resources: BTreeMap::new(),
            techs: BTreeMap::new(),
        })
        .collect();
    let homes = BTreeMap::from([
        (PlayerId(1), HOME),
        (EVIL, HOME),
        (MANY, HOME),
        (LONE, PLANET_B),
        (ALLY, PLANET_C),
    ]);
    let mut w = World::from_universe(rules, setup, 17, players, homes).unwrap();
    let city = w.rules.id_of("bld.city").unwrap();
    let citizen = w.rules.id_of("unit.citizen").unwrap();
    for face in 0..6 {
        w.place_for_setup(city, MANY, Pos::on(HOME, face, 16_500, 16_500))
            .unwrap();
    }
    // Two citizens beside the first city, one far from every city (between faces 0's city and
    // the edge it shares with face 1).
    for (x, y) in [(18_500, 16_500), (16_500, 19_000)] {
        w.spawn(citizen, MANY, Pos::on(HOME, 0, x, y)).unwrap();
    }
    w.spawn(citizen, MANY, Pos::on(HOME, 0, 31_500, 500))
        .unwrap();
    w.place_for_setup(city, LONE, Pos::on(PLANET_B, 0, 16_500, 16_500))
        .unwrap();
    w.place_for_setup(city, ALLY, Pos::on(PLANET_C, 0, 16_500, 16_500))
        .unwrap();
    // Ships: one in the orbit of planet B, one beside the first rock, one in system 5's plane.
    let ship = w.rules.id_of("unit.survey_ship").unwrap();
    w.launch_for_setup(ship, LONE, Pos::on(PLANET_B, 0, 4_500, 4_500))
        .unwrap();
    let rock = w.body_position(ROCKS[0]).unwrap();
    w.spawn(
        ship,
        MANY,
        Pos {
            x: rock.x + 1_500,
            ..rock
        },
    )
    .unwrap();
    let plane = w.space_of(5).unwrap();
    let at = w.body_position(plane).unwrap();
    w.spawn(
        ship,
        MANY,
        Pos {
            x: at.x + 9_000,
            ..at
        },
    )
    .unwrap();
    for p in [PlayerId(1), EVIL] {
        w.victory.statuses.insert(p, PlayerStatus::Ascended);
        w.ascension.ascended.insert(p, 0);
        w.ascension.times.insert(p, 1);
    }
    w
}

fn command(player: PlayerId, kind: &str) -> Command {
    Command {
        player,
        executor: EntityId(0),
        kind: kind.into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    }
}

fn wait(w: &mut World, ticks: u64) {
    for _ in 0..ticks {
        w.step();
    }
}

fn path(w: &World) -> AscendedPath {
    w.ascended_path(EVIL).unwrap()
}

fn cities_of(w: &World, player: PlayerId) -> Vec<EntityId> {
    w.entities()
        .filter(|e| e.owner == player && w.is_city_type(e.type_id))
        .map(|e| e.id)
        .collect()
}

fn destroy_city(w: &mut World, player: PlayerId, city: EntityId) -> Result<(), SimError> {
    w.submit(Command {
        target_entity: Some(city),
        ..command(player, DESTROY_CITY)
    })
    .map(|_| ())
}

fn destroy_planet(w: &mut World, player: PlayerId, body: BodyId) -> Result<(), SimError> {
    w.submit(Command {
        target_entity: w.body_marker(body).or(Some(EntityId(u32::MAX))),
        ..command(player, DESTROY_PLANET)
    })
    .map(|_| ())
}

fn destroy_star(w: &mut World, player: PlayerId, body: BodyId) -> Result<(), SimError> {
    w.submit(Command {
        target_pos: Some(Pos::on(body, 0, 4_000, 4_000)),
        ..command(player, DESTROY_STAR)
    })
    .map(|_| ())
}

/// Sides chosen; five cities destroyed.
fn cities(w: &mut World) {
    let first = cities_of(w, MANY)[0];
    // Nothing before a side is chosen; the good destroys nothing; a material player neither.
    assert_eq!(destroy_city(w, EVIL, first), Err(SimError::NotEvil));
    w.submit(command(PlayerId(1), Side::Good.order_kind()))
        .unwrap();
    w.submit(command(EVIL, Side::Evil.order_kind())).unwrap();
    w.step();
    assert_eq!(destroy_city(w, PlayerId(1), first), Err(SimError::NotEvil));
    assert_eq!(destroy_city(w, MANY, first), Err(SimError::OrdersClosed));
    let progress = w.evil_progress(EVIL).unwrap();
    assert_eq!(
        (
            progress.cities_needed,
            progress.planets_needed,
            progress.systems_needed
        ),
        (5, 5, 5)
    );
    assert!(w.good_progress(EVIL).is_none());
    // Never an ally's city, never anything but a city; planets not yet.
    let allied = cities_of(w, ALLY)[0];
    assert_eq!(destroy_city(w, EVIL, allied), Err(SimError::AlliedTarget));
    let marker = w.body_marker(ROCKS[0]).unwrap();
    assert_eq!(
        destroy_city(w, EVIL, marker),
        Err(SimError::NotAForeignCity)
    );
    assert_eq!(
        destroy_planet(w, EVIL, ROCKS[0]),
        Err(SimError::PowerLocked)
    );
    let far = w
        .entities()
        .filter(|e| e.owner == MANY && !w.is_city_type(e.type_id) && e.pos.body == HOME)
        .map(|e| e.id)
        .max()
        .unwrap();
    let stains = w.stains(HOME).count();
    destroy_city(w, EVIL, first).unwrap();
    // One power waits at a time.
    let second = cities_of(w, MANY)[1];
    assert_eq!(destroy_city(w, EVIL, second), Err(SimError::PowerCooling));
    w.step();
    assert!(w.entity(first).is_none());
    // The citizens beside it died; the one far away lives; ruins mark the ground.
    let left: Vec<EntityId> = w
        .entities()
        .filter(|e| e.owner == MANY && !w.is_city_type(e.type_id) && e.pos.body == HOME)
        .map(|e| e.id)
        .collect();
    assert_eq!(left, vec![far]);
    assert!(w.stains(HOME).count() >= stains + 3);
    let (id, record) = w.destroyed_cities().next().unwrap();
    assert_eq!((id, record.by, record.owner), (first, EVIL, MANY));
    assert_eq!(path(w).cities_destroyed, 1);
    assert_eq!(destroy_city(w, EVIL, second), Err(SimError::PowerCooling));
    for k in 1..5 {
        wait(w, CITY_COOLDOWN);
        let city = cities_of(w, MANY)[0];
        destroy_city(w, EVIL, city).unwrap();
        w.step();
        assert_eq!(path(w).cities_destroyed, k + 1);
    }
    // One city and the far citizen left: still playing.
    assert_eq!(cities_of(w, MANY).len(), 1);
    assert_eq!(w.player_status(MANY), Some(PlayerStatus::Playing));
    assert!(w.evil_progress(EVIL).unwrap().planets_open());
}

/// Five planets: four ore bodies and planet B with the lone player's only city.
fn planets(w: &mut World) {
    assert_eq!(
        destroy_star(w, EVIL, BodyId(13)),
        Err(SimError::PowerLocked)
    );
    // Not the ally's planet, not a star or the black hole (no marker), not Empyrean.
    assert_eq!(
        destroy_planet(w, EVIL, PLANET_C),
        Err(SimError::AlliedTarget)
    );
    assert_eq!(
        destroy_planet(w, EVIL, BodyId(9)),
        Err(SimError::NotDestructible)
    );
    wait(w, 25); // the ship beside the first rock claims it
    assert_eq!(
        w.claims().find(|(b, _)| *b == ROCKS[0]).map(|c| c.1),
        Some(MANY)
    );
    let mut last_body = 0;
    for (k, body) in [ROCKS[0], ROCKS[1], ROCKS[2], ROCKS[3], PLANET_B]
        .into_iter()
        .enumerate()
    {
        if k > 0 {
            assert_eq!(destroy_planet(w, EVIL, body), Err(SimError::PowerCooling));
            wait(w, PLANET_COOLDOWN);
        }
        destroy_planet(w, EVIL, body).unwrap();
        w.step();
        assert!(w.body(body).is_none(), "body {k}");
        assert!(w.surface(body).is_none() && w.body_marker(body).is_none());
        assert!(w.is_destroyed(body));
        assert!(w.entities().all(|e| e.pos.body != body));
        assert_eq!(path(w).planets_destroyed, k as u32 + 1);
        last_body = body.0;
    }
    assert_eq!(last_body, PLANET_B.0);
    // The claim went with the rock; the ship beside it keeps station in the plane.
    assert!(w.claims().all(|(b, _)| b != ROCKS[0]));
    assert_eq!(w.dormant(ROCKS[0]), None);
    // The lone player lost its only city and its ship in orbit: defeated, its home gone.
    assert_eq!(w.player_status(LONE), Some(PlayerStatus::Defeated));
    assert_eq!(w.home_body(LONE), None);
    assert!(w.entities().all(|e| e.owner != LONE));
    assert!(w.evil_progress(EVIL).unwrap().systems_open());
}

/// Five systems: system 2 (its star alone now), then 5 to 8; the fifth wins.
fn systems(w: &mut World) {
    // Not the ally's system, nor the galactic centre (it has no plane).
    assert_eq!(
        destroy_star(w, EVIL, BodyId(11)),
        Err(SimError::AlliedTarget)
    );
    assert_eq!(
        destroy_star(w, EVIL, BodyId(9)),
        Err(SimError::NotDestructible)
    );
    let stars = [BodyId(6), BodyId(13), BodyId(14), BodyId(15), BodyId(16)];
    for (k, star) in stars.into_iter().enumerate() {
        let system = w.body(star).unwrap().system;
        if k > 0 {
            assert_eq!(destroy_star(w, EVIL, star), Err(SimError::PowerCooling));
            wait(w, STAR_COOLDOWN);
        }
        assert_eq!(w.match_end(), None);
        destroy_star(w, EVIL, star).unwrap();
        w.step();
        assert!(w.systems().iter().all(|s| s.id != system), "system {k}");
        assert!(w.bodies().iter().all(|b| b.system != system));
        assert!(
            w.routes()
                .iter()
                .all(|r| r.system_a != system && r.system_b != system)
        );
        assert!(w.surface(star).is_none());
        assert!(w.entities().all(|e| e.pos.body != star));
        assert_eq!(path(w).systems_destroyed, k as u32 + 1);
    }
    // The ship in system 5's plane went with it; the one beside the first rock's place stays.
    let ships: Vec<BodyId> = w
        .entities()
        .filter(|e| e.owner == MANY && e.type_id == w.rules.id_of("unit.survey_ship").unwrap())
        .map(|e| e.pos.body)
        .collect();
    assert_eq!(ships, vec![BodyId(1)]);
    let end = w.match_end().expect("the fifth system wins");
    assert_eq!(end.reason, EndReason::AscendedVictory { player: EVIL });
    // The home system, the ally's and the galactic centre stand.
    let left: Vec<u32> = w.systems().iter().map(|s| s.id).collect();
    assert_eq!(left, vec![1, 3, 4]);
}

#[test]
fn the_seed_has_the_owner_s_numbers() {
    let db = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    let rules = Rules::load(&db).unwrap();
    for (key, value) in [
        ("ascended.evil_city_n", 5),
        ("ascended.evil_planet_n", 5),
        ("ascended.evil_star_n", 5),
        ("ascended.destroy_city_cooldown", 12_000),
        ("ascended.destroy_planet_cooldown", 36_000),
        ("ascended.destroy_star_cooldown", 72_000),
    ] {
        assert_eq!(rules.constant(key), Some(value), "{key}");
    }
    for kind in [DESTROY_CITY, DESTROY_PLANET, DESTROY_STAR] {
        assert!(rules.order_kinds.contains_key(kind));
    }
}

#[test]
fn the_evil_destroys_cities_planets_and_systems_and_wins_deterministically() {
    let run = || {
        let mut w = world();
        cities(&mut w);
        planets(&mut w);
        systems(&mut w);
        wait(&mut w, 40);
        w.hash()
    };
    assert_eq!(run(), run());
}

#[test]
fn a_restored_world_destroys_on_alike() {
    let mut w = world();
    cities(&mut w);
    let mut restored = World::restore(Arc::clone(&w.rules), w.snapshot()).unwrap();
    assert_eq!(restored.hash(), w.hash());
    planets(&mut w);
    planets(&mut restored);
    assert_eq!(restored.hash(), w.hash());
    let mut again = World::restore(Arc::clone(&w.rules), w.snapshot()).unwrap();
    assert_eq!(again.hash(), w.hash());
    systems(&mut w);
    systems(&mut again);
    assert_eq!(again.hash(), w.hash());
    // Restored after the end, what is gone stays gone.
    let last = World::restore(Arc::clone(&w.rules), w.snapshot()).unwrap();
    assert_eq!(last.hash(), w.hash());
    assert_eq!(last.destroyed_systems().count(), 5);
    assert_eq!(last.destroyed_cities().count(), 5);
}

#[test]
fn a_body_created_after_a_destruction_takes_a_new_id() {
    let mut w = world();
    cities(&mut w);
    planets(&mut w);
    // Planet B (10) is gone; the highest live body is 16. Destroy the last system so the
    // highest id ever (16) is gone too, then a new id is still above it.
    for star in [BodyId(16), BodyId(15)] {
        wait(&mut w, STAR_COOLDOWN);
        destroy_star(&mut w, EVIL, star).unwrap();
        w.step();
    }
    assert_eq!(w.last_body_id(), Some(16));
    assert_eq!(w.last_system_id(), Some(8));
}

#[test]
fn a_player_left_with_nothing_is_defeated_under_the_capital_rule_too() {
    let mut w = world();
    w.set_elimination(crate::Elimination::Capital).unwrap();
    cities(&mut w);
    // `planets` checks that the lone player is defeated once its planet is gone.
    planets(&mut w);
    assert_eq!(w.player_status(MANY), Some(PlayerStatus::Playing));
}

#[test]
fn orders_aimed_at_what_is_gone_are_forgotten() {
    let mut w = world();
    cities(&mut w);
    planets(&mut w);
    // The ship in the home system sets out for system 8; the systems on its way go one by
    // one.
    let ship = w
        .entities()
        .find(|e| {
            e.owner == MANY
                && e.pos.body == BodyId(1)
                && e.type_id != w.rules.id_of("bld.city").unwrap()
        })
        .map(|e| e.id)
        .unwrap();
    w.submit(Command {
        executor: ship,
        target_pos: Some(Pos::on(BodyId(16), 0, 0, 0)),
        ..command(MANY, "travel")
    })
    .unwrap();
    w.step();
    systems(&mut w);
    wait(&mut w, 200);
    // Whatever became of it, no order of anyone points at a body that is gone.
    assert!(w.entities().all(|e| {
        e.orders
            .iter()
            .all(|o| o.target_pos.is_none_or(|p| !w.is_destroyed(p.body)))
    }));
}
