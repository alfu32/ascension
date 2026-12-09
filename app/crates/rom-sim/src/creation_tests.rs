// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 233: the good path. An ascended player of the good terraforms every body of a small
//! map (fewer than `ascended.good_terraform_n`), which opens planet creation; it creates bodies
//! on free orbits and brings them to life, which opens star creation; it creates stars joined
//! by the route rule, and the fifth wins the match. Run twice with equal state hashes, and
//! restored from a snapshot in the middle.

use crate::{
    AscendedPath, BodyId, BodyInfo, CREATE_BODY, CREATE_STAR, Command, DormantSurface, EndReason,
    EntityId, PlanetSurface, Player, PlayerId, PlayerStatus, Pos, RouteInfo, Side, SimError,
    SystemInfo, UniverseSetup, World, map_point_text,
};
use rom_geo::CubeSurface;
use rom_rules::{BodyKind, Rules, build_rules_db};
use std::{collections::BTreeMap, sync::Arc};

const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);
const HOME: BodyId = BodyId(2);
/// The resource bodies of the map: three in the home system, one in system 2.
const ROCKS: [BodyId; 4] = [BodyId(3), BodyId(4), BodyId(5), BodyId(7)];
const N: u32 = 24;
const ROCK_N: u32 = 8;
/// Cooldowns shortened for the test (the seed's are checked apart).
const BODY_COOLDOWN: u64 = 40;
const STAR_COOLDOWN: u64 = 80;

fn rules() -> Arc<Rules> {
    let db = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    let mut rules = Rules::load(&db).unwrap();
    for (key, value) in [
        ("ascended.create_body_cooldown", BODY_COOLDOWN),
        ("ascended.create_star_cooldown", STAR_COOLDOWN),
    ] {
        rules.game_constants.get_mut(key).unwrap().value = value as i64;
    }
    Arc::new(rules)
}

/// Three systems joined in a line and the celestial home (a black hole, no route): the home
/// system holds the home planet and three ore bodies with dormant surfaces, system 2 one more,
/// system 3 nothing but its star. Players one and two are ascended (one will choose the good,
/// two the evil), player three is material and lives on the home planet.
fn world() -> World {
    let rules = rules();
    let ore = rules.id_of("node.ore_asteroid").unwrap();
    let barren = rules.id_of("ter.barren").unwrap();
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
    let system = |id: u32, x: i32, y: i32| SystemInfo {
        id,
        name: format!("System {id}"),
        x,
        y,
        z: 0,
        constellation: String::new(),
        cluster: Some(7),
    };
    let plain = rules.id_of("ter.plain").unwrap();
    let setup = UniverseSetup {
        systems: vec![
            system(1, 0, 0),
            system(2, 300, 0),
            system(3, 600, 0),
            SystemInfo {
                cluster: None,
                ..system(4, 3000, 3000)
            },
        ],
        bodies: vec![
            body(1, 1, BodyKind::Star, 0),
            body(2, 1, BodyKind::Habitable, 6000),
            body(3, 1, BodyKind::Resource, 2000),
            body(4, 1, BodyKind::Resource, 9000),
            body(5, 1, BodyKind::Resource, 12_000),
            body(6, 2, BodyKind::Star, 0),
            body(7, 2, BodyKind::Resource, 4000),
            body(8, 3, BodyKind::Star, 0),
            body(9, 4, BodyKind::BlackHole, 0),
        ],
        routes: vec![
            RouteInfo {
                system_a: 1,
                system_b: 2,
                length: 300,
            },
            RouteInfo {
                system_a: 2,
                system_b: 3,
                length: 300,
            },
        ],
        planets: BTreeMap::from([(
            HOME,
            PlanetSurface {
                surface: CubeSurface { n: N },
                terrain: vec![plain; 6 * (N * N) as usize],
                nodes: Vec::new(),
            },
        )]),
        figure: Vec::new(),
        dormant: ROCKS
            .iter()
            .map(|b| {
                (
                    *b,
                    DormantSurface {
                        n: ROCK_N,
                        terrain: barren,
                    },
                )
            })
            .collect(),
    };
    let players = (1..=3)
        .map(|n| Player {
            id: PlayerId(n),
            team: n,
            faction: rules.id_of("nation.romans").unwrap(),
            age: rules.id_of("age.ancient").unwrap(),
            resources: BTreeMap::new(),
            techs: BTreeMap::new(),
        })
        .collect();
    let homes = BTreeMap::from([(P1, HOME), (P2, HOME), (P3, HOME)]);
    let mut w = World::from_universe(rules, setup, 11, players, homes).unwrap();
    let city = w.rules.id_of("bld.city").unwrap();
    w.place_for_setup(city, P3, Pos::on(HOME, 0, 12_500, 12_500))
        .unwrap();
    for p in [P1, P2] {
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

fn choose(w: &mut World, player: PlayerId, side: Side) {
    w.submit(command(player, side.order_kind())).unwrap();
}

fn bring_life(w: &mut World, player: PlayerId, body: BodyId) -> Result<(), SimError> {
    w.submit(Command {
        target_entity: w.body_marker(body),
        ..command(player, "bring_life")
    })
    .map(|_| ())
}

/// The point of `system`'s plane on the orbit of `radius` system units, `quarter` quarter turns
/// from east (south is a quarter turn).
fn orbit(w: &World, system: u32, radius: i64, quarter: u8) -> Pos {
    let star = w.space_of(system).unwrap();
    let centre = w.body_position(star).unwrap();
    let r = (radius * 1000 / w.system_scale(system)) as i32;
    let (dx, dy) = [(r, 0), (0, r), (-r, 0), (0, -r)][usize::from(quarter % 4)];
    Pos::on(star, 0, centre.x + dx, centre.y + dy)
}

fn create_body(w: &mut World, player: PlayerId, at: Pos) -> Result<BodyId, SimError> {
    w.submit(Command {
        target_pos: Some(at),
        ..command(player, CREATE_BODY)
    })?;
    Ok(w.bodies().last().unwrap().id)
}

fn create_star(w: &mut World, player: PlayerId, at: [i64; 3]) -> Result<u32, SimError> {
    w.submit(Command {
        text: Some(map_point_text(at)),
        ..command(player, CREATE_STAR)
    })?;
    Ok(w.systems().last().unwrap().id)
}

fn wait(w: &mut World, ticks: u64) {
    for _ in 0..ticks {
        w.step();
    }
}

fn path(w: &World) -> AscendedPath {
    w.ascended_path(P1).unwrap()
}

/// The first part of the path: sides chosen, the map terraformed, two bodies created and
/// brought to life.
fn first_half(w: &mut World) {
    // Nothing before a side is chosen; the evil does not terraform.
    assert_eq!(bring_life(w, P1, ROCKS[0]), Err(SimError::NotGood));
    choose(w, P1, Side::Good);
    choose(w, P2, Side::Evil);
    w.step();
    assert_eq!(bring_life(w, P2, ROCKS[0]), Err(SimError::NotGood));
    assert_eq!(bring_life(w, P3, ROCKS[0]), Err(SimError::OrdersClosed));
    let progress = w.good_progress(P1).unwrap();
    // The map has four bodies, fewer than the five the seed asks: all four open the power.
    assert_eq!(
        (progress.terraform_needed, progress.create_needed),
        (4, 5)
    );
    assert!(w.good_progress(P2).is_none());
    let free = orbit(w, 1, 10_500, 1);
    assert_eq!(create_body(w, P1, free), Err(SimError::PowerLocked));
    for (k, rock) in ROCKS.into_iter().enumerate() {
        bring_life(w, P1, rock).unwrap();
        w.step();
        assert_eq!(path(w).terraformed, k as u32 + 1);
    }
    assert!(w.good_progress(P1).unwrap().bodies_open());
    // Not a free orbit: beside another body's, outside the reach, at the star, or a system
    // with no orbit at all (system 3 has nothing but its star); the evil creates nothing.
    for at in [
        orbit(w, 1, 9_050, 0),
        orbit(w, 1, 13_000, 0),
        orbit(w, 1, 50, 0),
        orbit(w, 3, 2_000, 0),
    ] {
        assert_eq!(create_body(w, P1, at), Err(SimError::NoFreeOrbit));
    }
    assert_eq!(create_body(w, P2, free), Err(SimError::NotGood));
    let made = create_body(w, P1, free).unwrap();
    let info = w.body(made).unwrap().clone();
    assert_eq!(
        (info.kind, info.system, info.node_type, info.name.as_str()),
        (BodyKind::Resource, 1, None, "System 1 I")
    );
    assert_eq!(info.orbit_radius, 10_500);
    assert_eq!(info.orbit_angle_mdeg, 90_000);
    assert_eq!(w.dormant(made).map(|d| d.n), Some(ROCK_N));
    let marker = w.entity(w.body_marker(made).unwrap()).unwrap().pos;
    assert!((marker.y - free.y).abs() <= 2 && (marker.x - free.x).abs() <= 2);
    assert_eq!(w.created_bodies().count(), 1);
    // Cooling down; then ready again.
    let other = orbit(w, 2, 2_000, 2);
    assert_eq!(create_body(w, P1, other), Err(SimError::PowerCooling));
    wait(w, BODY_COOLDOWN);
    let second = create_body(w, P1, other).unwrap();
    // Player one brings its creations to life: they count toward the stars.
    for body in [made, second] {
        bring_life(w, P1, body).unwrap();
        w.step();
    }
    assert_eq!((path(w).terraformed, path(w).created_living), (6, 2));
}

/// The rest: three more bodies, five stars, the win.
fn second_half(w: &mut World) {
    assert_eq!(
        create_star(w, P1, [0, -300, 0]),
        Err(SimError::PowerLocked)
    );
    for (k, at) in [
        orbit(w, 2, 3_000, 0),
        orbit(w, 1, 4_000, 3),
        orbit(w, 1, 7_500, 1),
    ]
    .into_iter()
    .enumerate()
    {
        wait(w, BODY_COOLDOWN);
        let body = create_body(w, P1, at).unwrap_or_else(|e| panic!("body {k}: {e}"));
        bring_life(w, P1, body).unwrap();
        w.step();
    }
    assert_eq!(path(w).created_living, 5);
    assert!(w.good_progress(P1).unwrap().stars_open());
    // Too near a system, the celestial home's included, or off the map.
    for at in [[30, 0, 0], [3000, 3020, 0], [0, 0, 2_000_000]] {
        assert_eq!(create_star(w, P1, at), Err(SimError::NoRoomForStar));
    }
    let stars = [
        [0, -300, 0],
        [-300, 0, 0],
        [300, 300, 0],
        [600, -300, 100],
        [900, 0, 0],
    ];
    for (k, at) in stars.into_iter().enumerate() {
        if k > 0 {
            assert_eq!(
                create_star(w, P1, [at[0], at[1] + 7, 0]),
                Err(SimError::PowerCooling)
            );
            wait(w, STAR_COOLDOWN);
        }
        assert_eq!(w.match_end(), None);
        let system = create_star(w, P1, at).unwrap();
        let routes: Vec<RouteInfo> = w
            .routes()
            .iter()
            .filter(|r| r.system_a == system || r.system_b == system)
            .copied()
            .collect();
        // Joined to its nearest system at least, never to the celestial home.
        assert!(!routes.is_empty(), "star {k}");
        assert!(routes.iter().all(|r| r.system_a != 4 && r.system_b != 4));
        let star = w.space_of(system).unwrap();
        assert!(w.surface(star).is_some());
        assert_eq!(w.systems().last().unwrap().cluster, Some(7));
        assert_eq!(w.created_star(system).map(|s| s.by), Some(P1));
        if k == 0 {
            // The first star (0, -300) is nearest system 1, and its other neighbours lie
            // behind system 1 or too far for the route rule.
            assert_eq!(routes[0].system_a, 1);
            // Bodies may circle a created star.
            wait(w, BODY_COOLDOWN);
            let at = orbit(w, system, 6_000, 0);
            let body = create_body(w, P1, at).unwrap();
            assert_eq!(w.body(body).unwrap().system, system);
        }
        w.step();
    }
    assert_eq!(path(w).stars, 5);
    let end = w.match_end().expect("the fifth star wins");
    assert_eq!(end.reason, EndReason::AscendedVictory { player: P1 });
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
        ("ascended.good_terraform_n", 5),
        ("ascended.good_create_n", 5),
        ("ascended.good_star_n", 5),
        ("ascended.create_body_cooldown", 6000),
        ("ascended.create_star_cooldown", 12_000),
    ] {
        assert_eq!(rules.constant(key), Some(value), "{key}");
    }
    for kind in [CREATE_BODY, CREATE_STAR] {
        assert!(rules.order_kinds.contains_key(kind));
    }
}

#[test]
fn the_good_terraforms_creates_bodies_and_stars_and_wins_deterministically() {
    let run = || {
        let mut w = world();
        first_half(&mut w);
        second_half(&mut w);
        w.hash()
    };
    assert_eq!(run(), run());
}

#[test]
fn a_restored_world_creates_on_alike() {
    let mut w = world();
    first_half(&mut w);
    let mut restored = World::restore(Arc::clone(&w.rules), w.snapshot()).unwrap();
    assert_eq!(restored.hash(), w.hash());
    second_half(&mut w);
    second_half(&mut restored);
    assert_eq!(restored.hash(), w.hash());
    // Restored after the end, the created systems and their routes come back too.
    let again = World::restore(Arc::clone(&w.rules), w.snapshot()).unwrap();
    assert_eq!(again.hash(), w.hash());
    assert_eq!(again.created_stars().count(), 5);
}

#[test]
fn a_body_another_good_player_created_counts_as_terraformed_only() {
    let mut w = world();
    first_half(&mut w);
    // Had player two chosen the good, a body player one created is terraformed for it, but it
    // is not one of its own creations.
    w.ascension
        .paths
        .insert(P2, AscendedPath::new(Side::Good, None));
    wait(&mut w, BODY_COOLDOWN);
    let at = orbit(&w, 2, 1_000, 0);
    let made = create_body(&mut w, P1, at).unwrap();
    bring_life(&mut w, P2, made).unwrap();
    w.step();
    let two = w.ascended_path(P2).unwrap();
    assert_eq!((two.terraformed, two.created_living), (1, 0));
    assert_eq!(path(&w).created_living, 2);
    assert_eq!(w.living(made).map(|l| l.by), Some(P2));
}
