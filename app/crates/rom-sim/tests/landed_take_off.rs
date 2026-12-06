// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Landed flyers take off (task 213, issue #217): an orbital craft trained at an airfield comes
//! out landed beside it, as a jet does; a move, attack or patrol given to a landed jet or craft
//! takes it off first, and it flies to the target. On the ground it never moves but by its
//! take-off roll along its heading. Every scenario runs twice and compares state hashes.

use rom_geo::CubeSurface;
use rom_rules::{BodyKind, DefId, Rules, build_rules_db};
use rom_sim::{
    BodyId, BodyInfo, Command, EntityId, PlanetSurface, Player, PlayerId, Pos, SystemInfo,
    UniverseSetup, World,
};
use std::{collections::BTreeMap, sync::Arc};

const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const HOME: BodyId = BodyId(2);
const N: u32 = 64;
const AIRFIELD: (i32, i32) = (34_000, 40_000);

fn rules() -> Arc<Rules> {
    let conn = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    Arc::new(Rules::load(&conn).unwrap())
}

fn id(w: &World, key: &str) -> DefId {
    w.rules().id_of(key).unwrap()
}

/// Every face plain except face 1, deep sea.
fn planet(rules: &Rules) -> PlanetSurface {
    let side = (N * N) as usize;
    let mut terrain = vec![rules.id_of("ter.plain").unwrap(); 6 * side];
    terrain[side..2 * side].fill(rules.id_of("ter.deep").unwrap());
    PlanetSurface {
        surface: CubeSurface { n: N },
        terrain,
        nodes: vec![],
    }
}

/// One system with the home planet of both players, in `age` with every technology but the
/// city shields (they would stop the shots aimed at landed flyers), and a city of player one.
fn world(rules: &Arc<Rules>, age: &str) -> World {
    let shield = |t: &DefId| {
        rules
            .modifiers_from(*t)
            .iter()
            .any(|m| m.stat_key.starts_with("intercept.") || m.stat_key == "shield_pool")
    };
    let players = (0..=2)
        .map(|p| Player {
            id: PlayerId(p),
            team: p,
            faction: rules.id_of("nation.romans").unwrap(),
            age: rules.id_of(age).unwrap(),
            resources: rules.resources.keys().map(|r| (*r, 1_000_000)).collect(),
            techs: if p == 0 {
                BTreeMap::new()
            } else {
                rules
                    .techs
                    .keys()
                    .filter(|k| !shield(k))
                    .map(|k| (*k, 1))
                    .collect()
            },
        })
        .collect();
    let body = |n, kind| BodyInfo {
        id: BodyId(n),
        system: 1,
        kind,
        name: format!("Body {n}"),
        orbit_radius: if kind == BodyKind::Star { 0 } else { 20 },
        orbit_angle_mdeg: 0,
        n: (kind == BodyKind::Habitable).then_some(N),
        home_race: None,
        node_type: None,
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
        bodies: vec![body(1, BodyKind::Star), body(2, BodyKind::Habitable)],
        routes: vec![],
        planets: BTreeMap::from([(HOME, planet(rules))]),
    };
    let mut w = World::from_universe(
        rules.clone(),
        setup,
        213,
        players,
        BTreeMap::from([(P1, HOME), (P2, HOME)]),
    )
    .unwrap();
    w.place_for_setup(id(&w, "bld.city"), P1, at(20_500, 32_500))
        .unwrap();
    w
}

fn at(x: i32, y: i32) -> Pos {
    Pos {
        x,
        y,
        face: 0,
        body: HOME,
    }
}

fn order(
    w: &mut World,
    executor: EntityId,
    kind: &str,
    entity: Option<EntityId>,
    pos: Option<Pos>,
) {
    w.submit(Command {
        player: w.entity(executor).unwrap().owner,
        executor,
        kind: kind.into(),
        subject: None,
        target_entity: entity,
        target_pos: pos,
        queue: false,
        text: None,
        facing: None,
    })
    .unwrap_or_else(|e| panic!("{kind}: {e}"));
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

/// Trains `count` flyers of `key` at a fresh airfield of player one.
fn train(w: &mut World, key: &str, count: usize) -> Vec<EntityId> {
    let airfield = w
        .place_for_setup(id(w, "bld.airfield"), P1, at(AIRFIELD.0, AIRFIELD.1))
        .unwrap();
    let kind = id(w, key);
    for _ in 0..count {
        w.submit(Command {
            player: P1,
            executor: airfield,
            kind: "train".into(),
            subject: Some(kind),
            target_entity: None,
            target_pos: None,
            queue: true,
            text: None,
            facing: None,
        })
        .unwrap();
    }
    run_until(w, 6000, |w| {
        w.entities().filter(|e| e.type_id == kind).count() == count
    });
    w.entities()
        .filter(|e| e.type_id == kind)
        .map(|e| e.id)
        .collect()
}

/// The ground a flyer rolls while it takes off: the constant `air.takeoff_run` (none of the
/// flyers here has its own), with a little room for rounding on the cube face.
fn run(w: &World) -> u64 {
    w.rules().constant("air.takeoff_run").unwrap() as u64 + 50
}

/// Steps the landed flyer `id` until it is in the air, checking every tick on the ground that it
/// moves only by its take-off roll: never turning, never farther from where it stood than the
/// run, and only as its climb rises. Returns the ticks it took.
fn watch_take_off(w: &mut World, id: EntityId) -> u64 {
    let e = w.entity(id).unwrap();
    let (start, facing) = (e.pos, e.facing);
    let ticks = w.rise_ticks(e.type_id).unwrap();
    let mut climbed = 0;
    let mut taken = 0;
    while w.is_grounded(id) {
        assert!(taken <= ticks, "still on the ground after {taken} ticks");
        w.step();
        taken += 1;
        let e = w.entity(id).unwrap();
        // It fires nothing from the ground.
        assert!(e.cooldowns.is_empty(), "{id:?} fired on the ground");
        if w.is_grounded(id) {
            assert_eq!(e.facing, facing, "{id:?} turned on the ground");
            let now = w.flight_climbed(id).unwrap();
            assert!(now > climbed, "{id:?} on the ground without climbing");
            climbed = now;
        }
        let rolled = w.distance(start, e.pos).unwrap();
        assert!(rolled <= run(w), "{id:?} slid {rolled} along the ground");
    }
    assert_eq!(w.flight_pct(id), Some(100));
    taken
}

#[test]
fn a_landed_orbital_fighter_ordered_to_a_point_takes_off_and_arrives_flying() {
    let rules = rules();
    let play = || {
        let mut w = world(&rules, "age.expansion");
        let fighters = train(&mut w, "unit.orbital_fighter", 2);
        let trained = w.hash();
        let kind = id(&w, "unit.orbital_fighter");
        assert_eq!(w.takeoff_ticks(kind), None);
        assert_eq!(w.rise_ticks(kind), w.climb_ticks(kind));
        // Both stand landed beside the airfield: ground targets that cannot fire.
        let tank = w
            .spawn(id(&w, "unit.tank"), P2, at(AIRFIELD.0 - 14_000, AIRFIELD.1))
            .unwrap();
        for f in &fighters {
            assert_eq!(w.flight_pct(*f), Some(0));
            assert!(w.is_grounded(*f) && w.orbit(*f).is_none());
            assert!(w.can_target(tank, *f));
        }
        w.despawn(tank).unwrap();
        let parked = w.entity(fighters[1]).unwrap().pos;
        // Sent to a point, it takes off over its climb ticks, then flies there.
        let goal = at(12_000, 14_000);
        order(&mut w, fighters[0], "move", None, Some(goal));
        let taken = watch_take_off(&mut w, fighters[0]);
        assert_eq!(taken, w.rise_ticks(kind).unwrap());
        let up = w.hash();
        run_until(&mut w, 3000, |w| {
            w.entity(fighters[0]).unwrap().orders().is_empty()
        });
        let there = w.entity(fighters[0]).unwrap().pos;
        assert!(w.distance(there, goal).unwrap() < 1_500, "{there:?}");
        // Arrived, it stays in the air above the point, as a craft does after a move.
        for _ in 0..200 {
            w.step();
        }
        assert_eq!(w.flight_pct(fighters[0]), Some(100));
        assert!(!w.is_grounded(fighters[0]) && w.orbit(fighters[0]).is_none());
        assert_eq!(w.altitude_pct(fighters[0]), None);
        // The other one, never ordered, has not moved at all.
        assert_eq!(w.entity(fighters[1]).unwrap().pos, parked);
        assert_eq!(w.flight_pct(fighters[1]), Some(0));
        // A save keeps the landed one landed.
        let restored = World::restore(rules.clone(), w.snapshot()).unwrap();
        assert_eq!(restored.hash(), w.hash());
        assert!(restored.is_grounded(fighters[1]));
        (trained, up, w.hash())
    };
    let first = play();
    assert_eq!(first, play());
    println!(
        "a_landed_orbital_fighter_ordered_to_a_point_takes_off_and_arrives_flying \
         hashes={first:016x?}"
    );
}

#[test]
fn a_landed_orbital_bomber_ordered_to_attack_takes_off_first() {
    let rules = rules();
    let play = || {
        let mut w = world(&rules, "age.expansion");
        let bombers = train(&mut w, "unit.orbital_bomber", 1);
        let bomber = bombers[0];
        let target = w
            .place_for_setup(id(&w, "bld.factory"), P2, at(20_000, 52_000))
            .unwrap();
        order(&mut w, bomber, "attack", Some(target), None);
        let taken = watch_take_off(&mut w, bomber);
        assert_eq!(taken, w.climb_ticks(id(&w, "unit.orbital_bomber")).unwrap());
        // In the air a tank's gun no longer reaches it; the attack goes on.
        let tank = w
            .spawn(id(&w, "unit.tank"), P2, at(AIRFIELD.0 - 14_000, AIRFIELD.1))
            .unwrap();
        assert!(!w.can_target(tank, bomber));
        w.despawn(tank).unwrap();
        let up = w.hash();
        let order_kind = w
            .entity(bomber)
            .unwrap()
            .orders()
            .front()
            .map(|o| o.kind.clone());
        assert_eq!(order_kind.as_deref(), Some("attack"));
        for _ in 0..200 {
            w.step();
        }
        assert!(!w.is_grounded(bomber));
        (up, w.hash())
    };
    let first = play();
    assert_eq!(first, play());
    println!("a_landed_orbital_bomber_ordered_to_attack_takes_off_first hashes={first:016x?}");
}

/// A landed orbital craft told to climb to orbit takes off into the air first, then climbs.
#[test]
fn a_landed_craft_takes_off_before_it_climbs_to_orbit() {
    let rules = rules();
    let play = || {
        let mut w = world(&rules, "age.expansion");
        let fighters = train(&mut w, "unit.orbital_fighter", 1);
        let fighter = fighters[0];
        order(&mut w, fighter, "lift", None, None);
        watch_take_off(&mut w, fighter);
        assert_eq!(w.altitude_pct(fighter), None);
        run_until(&mut w, 400, |w| w.orbit(fighter).is_some());
        assert_eq!(w.flight_pct(fighter), Some(100));
        assert!(!w.is_grounded(fighter));
        w.hash()
    };
    let first = play();
    assert_eq!(first, play());
    println!("a_landed_craft_takes_off_before_it_climbs_to_orbit hash={first:016x}");
}

/// Jets, orbital fighters and bombers alike: a move, an attack or a patrol given on the ground
/// takes each off first, rolling only along its heading; a landed one with no order stays put.
#[test]
fn no_landed_flyer_moves_on_the_ground_but_by_its_take_off() {
    let rules = rules();
    let play = || {
        let mut hashes = Vec::new();
        for (age, key) in [
            ("age.information", "unit.jet_fighter"),
            ("age.expansion", "unit.orbital_fighter"),
            ("age.expansion", "unit.orbital_bomber"),
        ] {
            let mut w = world(&rules, age);
            let flyers = train(&mut w, key, 4);
            let enemy = w
                .place_for_setup(id(&w, "bld.factory"), P2, at(14_000, 54_000))
                .unwrap();
            let still = w.entity(flyers[3]).unwrap().pos;
            for (n, kind) in ["move", "attack_move", "patrol"].into_iter().enumerate() {
                let goal = at(10_000 + 6_000 * n as i32, 16_000);
                order(&mut w, flyers[n], kind, None, Some(goal));
                watch_take_off(&mut w, flyers[n]);
            }
            order(&mut w, flyers[2], "attack", Some(enemy), None);
            for _ in 0..300 {
                w.step();
            }
            for f in &flyers[..3] {
                assert!(!w.is_grounded(*f), "{key}: {f:?} came back down");
            }
            assert_eq!(w.entity(flyers[3]).unwrap().pos, still, "{key}");
            assert!(w.is_grounded(flyers[3]), "{key}");
            hashes.push(w.hash());
        }
        hashes
    };
    let first = play();
    assert_eq!(first, play());
    println!("no_landed_flyer_moves_on_the_ground_but_by_its_take_off hashes={first:016x?}");
}
