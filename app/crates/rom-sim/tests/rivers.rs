// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Shallow rivers (task 205): soldiers and vehicles ford a river from the first age, slower
//! than on the plain and without swimming; ships sail the wide water near a river's mouth but
//! never the narrow river above it. Every scenario runs twice and compares state hashes.

use std::sync::Arc;

use rom_rules::{DefId, Rules, build_rules_db};
use rom_sim::{Command, EntityId, MapGrid, Player, PlayerId, Pos, World};

const P1: PlayerId = PlayerId(1);

fn rules() -> Arc<Rules> {
    let conn = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    Arc::new(Rules::load(&conn).unwrap())
}

fn player(rules: &Rules, n: u32, age: &str) -> Player {
    Player {
        id: PlayerId(n),
        team: n,
        faction: rules.id_of("nation.romans").unwrap(),
        age: rules.id_of(age).unwrap(),
        resources: rules.resources.keys().map(|r| (*r, 1_000_000)).collect(),
        techs: Default::default(),
    }
}

/// A 64 x 64 map: plain, a river two tiles wide down columns 30 and 31 that widens (boats may
/// enter) from row 40 and meets the shallows of rows 56 and below.
fn valley(x: i32, y: i32) -> &'static str {
    match (x, y) {
        (_, 56..) => "ter.coast",
        (30..32, 40..) => "ter.river_wide",
        (30..32, _) => "ter.river",
        _ => "ter.plain",
    }
}

fn world(age: &str) -> World {
    let rules = rules();
    let tiles = (0..64 * 64)
        .map(|i| rules.id_of(valley(i % 64, i / 64)).unwrap())
        .collect();
    let map = MapGrid::new(64, 64, tiles).unwrap();
    let players = vec![player(&rules, 1, age), player(&rules, 2, age)];
    World::new(rules, map, 11, players).unwrap()
}

fn at(x: i32, y: i32) -> Pos {
    Pos::flat(x, y)
}

fn id(w: &World, key: &str) -> DefId {
    w.rules().id_of(key).unwrap()
}

fn spawn(w: &mut World, key: &str, pos: Pos) -> EntityId {
    let kind = id(w, key);
    w.spawn(kind, P1, pos).unwrap()
}

fn move_to(w: &mut World, unit: EntityId, to: Pos) {
    w.submit(Command {
        player: P1,
        executor: unit,
        kind: "move".into(),
        subject: None,
        target_entity: None,
        target_pos: Some(to),
        queue: false,
        text: None,
        facing: None,
    })
    .unwrap();
}

fn terrain_key(w: &World, pos: Pos) -> String {
    let t = w.terrain_at(pos).unwrap();
    w.rules().key(t).to_string()
}

/// What a walk did: where the unit ended, the ticks it took, whether it stood in the river
/// (and ever swam), and its longest whole step in the river and on the plain, milli-tiles.
struct Trip {
    end: Pos,
    ticks: u32,
    waded: bool,
    swam: bool,
    river_step: i64,
    land_step: i64,
}

fn walk(w: &mut World, unit: EntityId, to: Pos, ticks: u32) -> Trip {
    move_to(w, unit, to);
    let mut trip = Trip {
        end: w.entity(unit).unwrap().pos,
        ticks: 0,
        waded: false,
        swam: false,
        river_step: 0,
        land_step: 0,
    };
    let river = |w: &World, p: Pos| terrain_key(w, p).starts_with("ter.river");
    for tick in 0..ticks {
        let before = w.entity(unit).unwrap().pos;
        w.step();
        let now = w.entity(unit).unwrap().pos;
        let step = i64::from((now.x - before.x).abs().max((now.y - before.y).abs()));
        if river(w, before) && river(w, now) {
            trip.river_step = trip.river_step.max(step);
        } else if !river(w, before) && !river(w, now) {
            trip.land_step = trip.land_step.max(step);
        }
        trip.waded |= river(w, now);
        trip.swam |= w.swimming(unit);
        trip.end = now;
        trip.ticks = tick + 1;
        if w.entity(unit).unwrap().orders().is_empty() {
            break;
        }
    }
    trip
}

fn near(a: Pos, b: Pos) -> bool {
    (a.x - b.x).abs() <= 1000 && (a.y - b.y).abs() <= 1000
}

#[test]
fn soldiers_ford_a_river_in_the_first_age_at_half_speed() {
    let run = || {
        let mut w = world("age.ancient");
        let soldier = spawn(&mut w, "unit.spearman", at(10_500, 20_500));
        let kind = id(&w, "unit.spearman");
        let east = at(50_500, 20_500);
        assert_eq!(
            w.reachable_for(P1, kind, at(10_500, 20_500), east),
            Some(true)
        );
        let trip = walk(&mut w, soldier, east, 3000);
        assert!(near(trip.end, east), "it crossed: {:?}", trip.end);
        assert!(trip.waded, "it went through the river");
        assert!(!trip.swam, "fording is not swimming");
        // 1 250 milli-tiles a second is 62.5 a tick; in the river half of it.
        assert!((62..=63).contains(&trip.land_step), "{}", trip.land_step);
        assert!((31..=32).contains(&trip.river_step), "{}", trip.river_step);
        w.hash()
    };
    assert_eq!(run(), run());
}

#[test]
fn a_crossing_costs_time_but_no_detour() {
    let run = || {
        let mut w = world("age.ancient");
        let across = spawn(&mut w, "unit.spearman", at(10_500, 20_500));
        let along = spawn(&mut w, "unit.spearman", at(40_500, 2_500));
        // Forty tiles across the river, and forty on the plain east of it.
        let wet = walk(&mut w, across, at(50_500, 20_500), 3000);
        let dry = walk(&mut w, along, at(40_500, 42_500), 3000);
        assert!(near(wet.end, at(50_500, 20_500)) && near(dry.end, at(40_500, 42_500)));
        // Two tiles at half speed cost about two tiles more: slower, never a wall.
        let extra = i64::from(wet.ticks) - i64::from(dry.ticks);
        assert!((20..=60).contains(&extra), "the river cost {extra} ticks");
        w.hash()
    };
    assert_eq!(run(), run());
}

#[test]
fn vehicles_ford_slower_than_soldiers() {
    let run = || {
        let mut w = world("age.modern");
        let tank = spawn(&mut w, "unit.light_tank", at(10_500, 20_500));
        let east = at(50_500, 20_500);
        let trip = walk(&mut w, tank, east, 3000);
        assert!(near(trip.end, east), "it crossed: {:?}", trip.end);
        assert!(trip.waded && !trip.swam);
        // 1 600 milli-tiles a second is 80 a tick; in the river 40 % of it.
        assert_eq!(trip.land_step, 80);
        assert_eq!(trip.river_step, 32);
        w.hash()
    };
    assert_eq!(run(), run());
}

#[test]
fn ships_sail_the_wide_water_but_not_the_narrow_river() {
    let run = || {
        let mut w = world("age.classical");
        let ship = spawn(&mut w, "unit.trireme", at(30_500, 60_500));
        let kind = id(&w, "unit.trireme");
        let (sea, mouth, upstream) = (at(30_500, 60_500), at(30_500, 44_500), at(30_500, 20_500));
        assert_eq!(w.reachable_for(P1, kind, sea, mouth), Some(true));
        assert_eq!(w.reachable_for(P1, kind, sea, upstream), Some(false));
        let trip = walk(&mut w, ship, mouth, 2000);
        assert!(near(trip.end, mouth), "it sailed up: {:?}", trip.end);
        assert!(trip.waded);
        // 2 400 milli-tiles a second is 120 a tick; on the river 60 % of it.
        assert_eq!(trip.river_step, 72);
        let trip = walk(&mut w, ship, upstream, 2000);
        assert!(
            trip.end.y >= 40_000,
            "it stays below the narrow river: {:?}",
            trip.end
        );
        assert_eq!(terrain_key(&w, trip.end), "ter.river_wide");
        w.hash()
    };
    assert_eq!(run(), run());
}
