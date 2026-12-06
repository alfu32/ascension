// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The space centre (task 215): a Freedom-age player launches the four orbiters, paid in energy;
//! the observation satellite lifts the fog along its inclined path and decays; communication and
//! navigation satellites give their bonuses while they are up, capped; the probe flies round the
//! home system and finds its bodies. Every scenario runs twice for equal hashes.

use rom_geo::CubeSurface;
use rom_rules::{BodyKind, Context, DefId, Rules, build_rules_db};
use rom_sim::{
    BodyId, BodyInfo, Command, EntityId, PlanetSurface, Player, PlayerId, Pos, SimError,
    SystemInfo, UniverseSetup, World,
};
use std::{collections::BTreeMap, sync::Arc};

const P1: PlayerId = PlayerId(1);
const HOME: BodyId = BodyId(2);
const NEIGHBOUR: BodyId = BodyId(5);
const ORE: BodyId = BodyId(6);
const TAR: BodyId = BodyId(7);
const N: u32 = 64;
const ORBITERS: [&str; 4] = [
    "unit.observation_satellite",
    "unit.communication_satellite",
    "unit.navigation_satellite",
    "unit.deep_space_probe",
];

fn rules() -> Arc<Rules> {
    let conn = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    Arc::new(Rules::load(&conn).unwrap())
}

fn id(w: &World, key: &str) -> DefId {
    w.rules().id_of(key).unwrap_or_else(|| panic!("{key}"))
}

fn at(body: BodyId, x: i32, y: i32) -> Pos {
    Pos {
        x,
        y,
        face: 0,
        body,
    }
}

/// One star system: the home planet, a neighbour planet and two resource bodies. Player one is
/// in the Freedom age (key `age.information`) with every track research up to its level (8:
/// Computing, the space centre's), `energy` of energy and plenty of everything else, a city and
/// a finished space centre on the home planet.
fn world(rules: &Arc<Rules>, energy: i64) -> (World, EntityId) {
    let tracks: BTreeMap<DefId, u32> = rules
        .techs
        .iter()
        .filter(|(_, t)| !t.track.is_empty() && t.level <= 8)
        .map(|(k, _)| (*k, 1))
        .collect();
    let energy_id = rules.id_of("res.energy").unwrap();
    let players = (0..=1)
        .map(|p| Player {
            id: PlayerId(p),
            team: p,
            faction: rules.id_of("nation.romans").unwrap(),
            age: rules.id_of("age.information").unwrap(),
            resources: rules
                .resources
                .keys()
                .map(|r| (*r, if *r == energy_id { energy } else { 1_000_000 }))
                .collect(),
            techs: if p == 1 {
                tracks.clone()
            } else {
                BTreeMap::new()
            },
        })
        .collect();
    let body = |n, kind, radius, angle, node: Option<&str>| BodyInfo {
        id: BodyId(n),
        system: 1,
        kind,
        name: format!("Body {n}"),
        orbit_radius: radius,
        orbit_angle_mdeg: angle,
        n: (kind == BodyKind::Habitable).then_some(N),
        home_race: None,
        node_type: node.map(|k| rules.id_of(k).unwrap()),
    };
    let setup = UniverseSetup {
        dormant: Default::default(),
        figure: Vec::new(),
        systems: vec![SystemInfo {
            z: 0,
            constellation: String::new(),
            cluster: None,
            id: 1,
            x: 0,
            y: 0,
            name: "System 1".into(),
        }],
        bodies: vec![
            body(1, BodyKind::Star, 0, 0, None),
            body(2, BodyKind::Habitable, 20, 0, None),
            body(5, BodyKind::Habitable, 40, 90_000, None),
            body(
                6,
                BodyKind::Resource,
                30,
                180_000,
                Some("node.ore_asteroid"),
            ),
            body(7, BodyKind::Resource, 50, 270_000, Some("node.tar_moon")),
        ],
        routes: Vec::new(),
        planets: BTreeMap::from([(
            HOME,
            PlanetSurface {
                surface: CubeSurface { n: N },
                terrain: vec![rules.id_of("ter.plain").unwrap(); 6 * (N * N) as usize],
                nodes: vec![],
            },
        )]),
    };
    let mut w = World::from_universe(
        rules.clone(),
        setup,
        215,
        players,
        BTreeMap::from([(P1, HOME)]),
    )
    .unwrap();
    w.place_for_setup(id(&w, "bld.city"), P1, at(HOME, 20_500, 32_500))
        .unwrap();
    let centre = w
        .place_for_setup(id(&w, "bld.space_centre"), P1, at(HOME, 34_000, 33_000))
        .unwrap();
    (w, centre)
}

fn train(w: &mut World, centre: EntityId, key: &str) -> Result<rom_sim::OrderId, SimError> {
    let subject = id(w, key);
    w.submit(Command {
        player: P1,
        executor: centre,
        kind: "train".into(),
        subject: Some(subject),
        target_entity: None,
        target_pos: None,
        queue: true,
        text: None,
        facing: None,
    })
}

fn run_until(w: &mut World, limit: u64, done: impl Fn(&World) -> bool) {
    for _ in 0..limit {
        if done(w) {
            return;
        }
        w.step();
    }
    assert!(done(w), "not reached in {limit} ticks (tick {})", w.tick());
}

fn own(w: &World, key: &str) -> Vec<EntityId> {
    let kind = id(w, key);
    w.entities()
        .filter(|e| e.owner == P1 && e.type_id == kind)
        .map(|e| e.id)
        .collect()
}

fn in_orbit(w: &World, unit: EntityId) -> bool {
    w.orbit(unit).is_some_and(|o| o.body == HOME)
}

fn energy(w: &World) -> i64 {
    let energy = id(w, "res.energy");
    w.players().find(|p| p.id == P1).unwrap().resources[&energy]
}

/// The energy price of one more of `key` for player one.
fn energy_price(w: &World, key: &str) -> i64 {
    let energy = id(w, "res.energy");
    w.price(P1, id(w, key))
        .into_iter()
        .find(|(r, _)| *r == energy)
        .map_or(0, |(_, a)| a)
}

#[test]
fn a_space_centre_launches_each_orbiter_and_spends_energy() {
    let rules = rules();
    let play = || {
        let (mut w, centre) = world(&rules, 5_000);
        // Neither a spaceport's satellite nor a starship comes from here.
        for key in ["unit.satellite", "unit.corvette"] {
            assert!(train(&mut w, centre, key).is_err(), "{key}");
        }
        let before = energy(&w);
        let mut prices = 0;
        for key in ORBITERS {
            prices += energy_price(&w, key);
            train(&mut w, centre, key).unwrap_or_else(|e| panic!("{key}: {e}"));
        }
        // One probe a player.
        assert_eq!(
            train(&mut w, centre, "unit.deep_space_probe"),
            Err(SimError::LimitReached)
        );
        assert_eq!(
            before - energy(&w),
            prices,
            "the launches are paid in energy"
        );
        let paid = energy(&w);
        run_until(&mut w, 6000, |w| {
            ORBITERS[..3]
                .iter()
                .all(|key| own(w, key).iter().any(|u| in_orbit(w, *u)))
                && !own(w, "unit.deep_space_probe").is_empty()
        });
        let launched = w.hash();
        // The centre paid its upkeep, 10 energy a period, while it worked: the four took 1 240
        // ticks to make, three periods.
        let upkeep = paid - energy(&w);
        assert_eq!(upkeep, 30, "upkeep");
        // The observation satellite circles on its path and refuses orders; the others hold.
        let watcher = own(&w, "unit.observation_satellite")[0];
        let start = w.orbit(watcher).unwrap().pos;
        for _ in 0..100 {
            w.step();
        }
        assert_ne!(w.orbit(watcher).unwrap().pos, start, "it moves on its path");
        assert_eq!(
            w.submit(Command {
                player: P1,
                executor: watcher,
                kind: "move".into(),
                subject: None,
                target_entity: None,
                target_pos: Some(at(HOME, 10_000, 10_000)),
                queue: false,
                text: None,
                facing: None,
            }),
            Err(SimError::BoundToOrbit)
        );
        (launched, w.hash())
    };
    let first = play();
    assert_eq!(first, play());
}

#[test]
fn without_energy_the_space_centre_waits() {
    let rules = rules();
    let (mut w, centre) = world(&rules, 0);
    // The launch is paid in energy: none in store, no order.
    assert!(train(&mut w, centre, "unit.communication_satellite").is_err());
    // With the price but nothing for the upkeep, the work waits.
    let energy_id = id(&w, "res.energy");
    let price = energy_price(&w, "unit.communication_satellite");
    w.grant(P1, energy_id, price).unwrap();
    train(&mut w, centre, "unit.communication_satellite").unwrap();
    for _ in 0..400 {
        w.step();
    }
    assert!(own(&w, "unit.communication_satellite").is_empty());
    let waiting = w.entity(centre).unwrap().orders()[0].progress_ticks;
    assert_eq!(waiting, 0, "no work without the upkeep");
    w.grant(P1, energy_id, 10).unwrap();
    run_until(&mut w, 1000, |w| {
        !own(w, "unit.communication_satellite").is_empty()
    });
    assert_eq!(energy(&w), 0);
}

/// Tiles of the home planet player one sees now.
fn visible(w: &World) -> usize {
    w.visibility_tiles(P1, HOME)
        .iter()
        .filter(|v| **v == 2)
        .count()
}

#[test]
fn the_observation_satellite_reveals_a_band_and_stops_when_it_decays() {
    let rules = rules();
    let play = || {
        let (mut w, centre) = world(&rules, 5_000);
        for _ in 0..2 {
            w.step();
        }
        let ground = visible(&w);
        train(&mut w, centre, "unit.observation_satellite").unwrap();
        run_until(&mut w, 2000, |w| {
            own(w, "unit.observation_satellite")
                .first()
                .is_some_and(|u| in_orbit(w, *u))
        });
        let watcher = own(&w, "unit.observation_satellite")[0];
        let made = w.tick();
        // Over the planet it sees a disc beyond what the city sees; as it goes round, the
        // explored band grows far beyond one disc.
        let explored = |w: &World| {
            w.visibility_tiles(P1, HOME)
                .iter()
                .filter(|v| **v > 0)
                .count()
        };
        let first = explored(&w);
        for _ in 0..1200 {
            w.step();
        }
        assert!(visible(&w) > ground, "it lifts the fog under it");
        assert!(explored(&w) > first * 2, "a band, not a disc");
        let band = w.hash();
        // It decays after its life (6 000 ticks) and the fog comes back; the band stays explored.
        let life = w.rules().entity_types[&id(&w, "unit.observation_satellite")]
            .orbiter
            .as_ref()
            .unwrap()
            .life_ticks as u64;
        let lit = explored(&w);
        run_until(&mut w, life, |w| w.entity(watcher).is_none());
        // Made in the tick it was trained, before its launch: it decays `life` ticks from then.
        assert!(w.tick() - made <= life);
        w.step();
        assert_eq!(visible(&w), ground, "the fog comes back");
        assert!(explored(&w) >= lit);
        (band, w.hash())
    };
    let first = play();
    assert_eq!(first, play());
}

/// The research time player one's library would take for `tech` now.
fn research_ticks(w: &World, tech: DefId) -> i64 {
    w.rules().entity_stat_stacked(
        "research_time",
        tech,
        w.rules().techs[&tech].research_ticks,
        &w.active_sources(P1),
        &w.orbit_sources(P1, None),
        &Context::default(),
    )
}

#[test]
fn communication_and_navigation_bonuses_apply_while_up_and_are_capped() {
    let rules = rules();
    let play = || {
        let (mut w, centre) = world(&rules, 50_000);
        let library = w
            .place_for_setup(id(&w, "bld.library"), P1, at(HOME, 14_000, 40_000))
            .unwrap();
        let advance = id(&w, "tech.age.automation");
        let comms = id(&w, "unit.communication_satellite");
        let navs = id(&w, "unit.navigation_satellite");
        let above = at(HOME, 30_000, 30_000);
        // A satellite on the ground (not launched) gives nothing.
        let grounded = w.spawn(comms, P1, at(HOME, 26_000, 40_000)).unwrap();
        assert!(w.orbit_sources(P1, None).is_empty());
        w.despawn(grounded).unwrap();
        let mut times = vec![research_ticks(&w, advance)];
        let mut up = Vec::new();
        for _ in 0..4 {
            up.push(w.launch_for_setup(comms, P1, above).unwrap());
            times.push(research_ticks(&w, advance));
        }
        // 3 % faster for each of the first three; the fourth adds nothing.
        assert!(times[0] > times[1] && times[1] > times[2] && times[2] > times[3]);
        assert_eq!(times[3], times[4]);
        assert_eq!(w.orbit_sources(P1, None).get(&comms), Some(&3));
        // The research the library starts takes that time.
        w.submit(Command {
            player: P1,
            executor: library,
            kind: "research".into(),
            subject: Some(advance),
            target_entity: None,
            target_pos: None,
            queue: false,
            text: None,
            facing: None,
        })
        .unwrap();
        w.step();
        w.step();
        let total = w.entity(library).unwrap().orders()[0].total_ticks.unwrap();
        assert_eq!(total as i64, times[4]);
        // Navigation: what is on the planet below moves faster, two at most.
        let walk = |w: &mut World| {
            let citizen = w
                .spawn(id(w, "unit.citizen"), P1, at(HOME, 10_500, 20_500))
                .unwrap();
            w.submit(Command {
                player: P1,
                executor: citizen,
                kind: "move".into(),
                subject: None,
                target_entity: None,
                target_pos: Some(at(HOME, 60_500, 20_500)),
                queue: false,
                text: None,
                facing: None,
            })
            .unwrap();
            for _ in 0..200 {
                w.step();
            }
            let went = w.entity(citizen).unwrap().pos.x - 10_500;
            w.despawn(citizen).unwrap();
            went
        };
        let mut walked = vec![walk(&mut w)];
        for _ in 0..3 {
            w.launch_for_setup(navs, P1, above).unwrap();
            walked.push(walk(&mut w));
        }
        assert!(walked[0] < walked[1] && walked[1] < walked[2]);
        assert_eq!(walked[2], walked[3], "two count at most");
        // About 3 % farther for each.
        assert!((walked[2] - walked[0]) * 100 / walked[0] >= 5);
        // While up only: one comm satellite fewer, the time grows back to three's (four were up).
        w.despawn(up[0]).unwrap();
        w.despawn(up[1]).unwrap();
        assert_eq!(research_ticks(&w, advance), times[2]);
        let _ = centre;
        w.hash()
    };
    let first = play();
    assert_eq!(first, play());
}

#[test]
fn a_probe_finds_the_home_systems_bodies() {
    let rules = rules();
    let play = || {
        let (mut w, centre) = world(&rules, 5_000);
        let spacefaring = id(&w, "tech.age.starfaring");
        let slow = research_ticks(&w, spacefaring);
        for body in [NEIGHBOUR, ORE, TAR] {
            assert!(!w.body_found(P1, body), "{body:?} unknown at first");
        }
        assert!(w.body_found(P1, HOME));
        train(&mut w, centre, "unit.deep_space_probe").unwrap();
        run_until(&mut w, 1000, |w| {
            !own(w, "unit.deep_space_probe").is_empty()
        });
        let probe = own(&w, "unit.deep_space_probe")[0];
        // It leaves the planet before the space ages, flies past every body and comes back.
        run_until(&mut w, 2000, |w| {
            w.orbit(probe).is_none()
                && w.entity(probe)
                    .is_some_and(|e| w.space_of(1) == Some(e.pos.body))
        });
        let out = w.hash();
        run_until(&mut w, 20_000, |w| {
            [NEIGHBOUR, ORE, TAR].iter().all(|b| w.body_found(P1, *b))
        });
        run_until(&mut w, 20_000, |w| in_orbit(w, probe));
        // While it is up the Advance to Spacefaring researches faster by 15 % of its base time
        // (the percentages add up with the science researches').
        let fast = research_ticks(&w, spacefaring);
        let base = w.rules().techs[&spacefaring].research_ticks;
        assert!(
            (slow - fast - base * 15 / 100).abs() <= 1,
            "{slow} -> {fast}"
        );
        // Other researches are as before.
        let other = id(&w, "tech.age.automation");
        assert_eq!(
            research_ticks(&w, other),
            w.rules().player_stat(
                "research_time",
                w.rules().techs[&other].research_ticks,
                &w.active_sources(P1)
            )
        );
        (out, w.hash())
    };
    let first = play();
    assert_eq!(first, play());
}

#[test]
fn ground_weapons_never_reach_a_satellite() {
    let rules = rules();
    let (mut w, _) = world(&rules, 5_000);
    let battery = w
        .place_for_setup(id(&w, "bld.ground_battery"), P1, at(HOME, 26_000, 26_000))
        .unwrap();
    let enemy = w
        .launch_for_setup(
            id(&w, "unit.observation_satellite"),
            PlayerId(0),
            at(HOME, 26_000, 26_000),
        )
        .unwrap();
    let ship = w
        .launch_for_setup(
            id(&w, "unit.satellite"),
            PlayerId(0),
            at(HOME, 26_000, 26_000),
        )
        .unwrap();
    w.step();
    let attack = |w: &mut World, target| {
        w.submit(Command {
            player: P1,
            executor: battery,
            kind: "attack".into(),
            subject: None,
            target_entity: Some(target),
            target_pos: None,
            queue: false,
            text: None,
            facing: None,
        })
    };
    assert_eq!(attack(&mut w, enemy), Err(SimError::InvalidAttackTarget));
    // The spaceport's satellite stays a target.
    attack(&mut w, ship).unwrap();
}
