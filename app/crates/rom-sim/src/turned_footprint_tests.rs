// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 179: a building turned 45 degrees reserves the ground its turned corners reach; the
//! pieces of a line keep the square of their longer side, so a diagonal line still joins.

use crate::construction::footprint;
use crate::geometry::Tile;
use crate::{Command, EntityId, MapGrid, Player, PlayerId, Pos, SimError, World};
use rom_rules::{DefId, Rules, build_rules_db};
use std::sync::Arc;

const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);

/// A plain of `w` × `h` tiles; players 1 and 2 are enemies, each starting in `age` with 5 000 of
/// every resource. Buildings do not shoot; a town claims sixteen tiles round it.
fn world_sized(w: u32, h: u32, age: &str) -> World {
    let db = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    db.execute_batch(
        "UPDATE et_weapon SET shots=0 WHERE entity_type_id IN (SELECT id FROM entity_type WHERE class='building');
         UPDATE et_territory SET border_radius=16000, economic_radius=16000 WHERE is_city=1;",
    )
    .unwrap();
    let rules = Arc::new(Rules::load(&db).unwrap());
    let players = (0..=2)
        .map(|n| Player {
            id: PlayerId(n),
            team: n,
            faction: rules.id_of("nation.romans").unwrap(),
            age: rules.id_of(age).unwrap(),
            resources: rules.resources.keys().map(|r| (*r, 5_000)).collect(),
            techs: Default::default(),
        })
        .collect();
    let ground = rules.id_of("ter.plain").unwrap();
    World::new(
        rules,
        MapGrid::new(w, h, vec![ground; (w * h) as usize]).unwrap(),
        1,
        players,
    )
    .unwrap()
}
fn id(w: &World, key: &str) -> DefId {
    w.rules.id_of(key).unwrap()
}
fn at(x: i32, y: i32) -> Pos {
    Pos::flat(x * 1000 + 500, y * 1000 + 500)
}
fn tile(w: &World, unit: EntityId) -> (i32, i32) {
    let p = w.entity(unit).unwrap().pos;
    (p.x.div_euclid(1000), p.y.div_euclid(1000))
}
fn ticks(w: &mut World, n: u64) {
    for _ in 0..n {
        w.step();
    }
}
fn order(
    w: &mut World,
    executor: EntityId,
    kind: &str,
    subject: Option<DefId>,
    target_pos: Option<Pos>,
    facing: Option<u16>,
) -> Result<(), SimError> {
    let player = w.entity(executor).unwrap().owner;
    w.submit(Command {
        player,
        executor,
        kind: kind.into(),
        subject,
        target_entity: None,
        target_pos,
        queue: false,
        text: None,
        facing,
    })
    .map(|_| ())
}

/// The drawn shape of a `side`-tile square building turned 45 degrees about `centre`: the
/// points within `side / √2` of it in |dx| + |dy|. Whether the inside of `bounds` reaches into
/// it, in integers: 2 · (nearest |dx| + |dy|)² < side².
fn reaches_into_turned(centre: Pos, side: i64, bounds: [i64; 4]) -> bool {
    let gap = |c: i32, low: i64, high: i64| (low - i64::from(c)).max(i64::from(c) - high).max(0);
    let l1 = gap(centre.x, bounds[0], bounds[2]) + gap(centre.y, bounds[1], bounds[3]);
    2 * l1 * l1 < side * side
}

/// Whether two square buildings turned 45 degrees about `a` and `b`, of sides `s` and `t`,
/// overlap: they reach (s + t) / √2 together, so 2 · l1² < (s + t)².
fn turned_overlap(a: Pos, b: Pos, s: i64, t: i64) -> bool {
    let l1 = i64::from((a.x - b.x).abs()) + i64::from((a.y - b.y).abs());
    2 * l1 * l1 < (s + t) * (s + t)
}

#[test]
fn a_diagonal_reserves_the_square_its_turned_corners_reach() {
    for (side, reserved) in [
        (1, 2),
        (2, 3),
        (3, 5),
        (4, 6),
        (5, 8),
        (6, 9),
        (7, 10),
        (8, 12),
    ] {
        assert_eq!(
            crate::diagonal_side(side, side),
            reserved,
            "{side} × {side}"
        );
        assert_eq!(
            crate::turned_size(side, side, 45, false),
            (reserved, reserved)
        );
        assert_eq!(
            crate::turned_size(side, side, 315, false),
            (reserved, reserved)
        );
        // A line piece keeps the square of its longer side (task 147).
        assert_eq!(crate::turned_size(side, side, 135, true), (side, side));
    }
    assert_eq!(crate::turned_size(3, 1, 45, false), (3, 3));
    assert_eq!(crate::turned_size(3, 1, 90, false), (1, 3));
    assert_eq!(crate::turned_size(4, 4, 0, false), (4, 4));
    // The smallest square that holds the turned rectangle: 2n² ≥ (w + h)² > 2(n − 1)².
    for w in 1..=12 {
        for h in 1..=12 {
            let n = crate::diagonal_side(w, h);
            assert!(2 * n * n >= (w + h) * (w + h) && 2 * (n - 1) * (n - 1) < (w + h) * (w + h));
        }
    }
    // The reserved bounds are the size the ghost is given, for every building and facing.
    let w = world_sized(24, 24, "age.ancient");
    for et in w.rules.entity_types.values() {
        if et.class != rom_rules::EntityClass::Building {
            continue;
        }
        for facing in (0..360).step_by(45) {
            let (across, down) = crate::turned_footprint(et, facing);
            let b = footprint(et, at(10, 10), facing);
            assert_eq!((b[2] - b[0], b[3] - b[1]), (across * 1000, down * 1000));
            assert!(across.max(down) <= w.max_footprint.0.max(w.max_footprint.1));
        }
    }
}

/// A barracks turned 45 degrees, then every barracks and tower (straight and turned) that
/// placement allows round it on a 40 × 40 plain; returns the state hash and the world after a
/// citizen has built the nearest turned barracks east of it.
fn beside_a_turned_barracks() -> (u64, World) {
    let mut w = world_sized(40, 40, "age.classical");
    let barracks = id(&w, "bld.barracks");
    let first = w
        .place_turned_for_setup(barracks, P1, at(20, 20), 45)
        .unwrap();
    let centre = w.entity(first).unwrap().pos;
    let drawn = w.rules.entity_types[&barracks].footprint_w * 1000;
    assert_eq!(drawn, 4000);
    // The square kept before task 179 left the drawn corners bare: a barracks straight beside
    // it, east, stood on its east corner.
    let east = Pos {
        x: centre.x + 4000,
        ..centre
    };
    let east_bounds = footprint(&w.rules.entity_types[&barracks], east, 0);
    assert!(reaches_into_turned(centre, drawn, east_bounds));
    assert_eq!(
        w.placement_turned(P1, barracks, east, 0, true),
        Err(SimError::PlacementOverlap)
    );
    let mut allowed = 0;
    for key in ["bld.barracks", "bld.tower"] {
        let def = id(&w, key);
        let et = &w.rules.entity_types[&def];
        for facing in [0, 45] {
            for dy in -9..=9 {
                for dx in -9..=9 {
                    let Ok(pos) = w.placement_turned(P1, def, at(20 + dx, 20 + dy), facing, true)
                    else {
                        continue;
                    };
                    allowed += 1;
                    let bounds = footprint(et, pos, facing);
                    if facing == 0 {
                        assert!(
                            !reaches_into_turned(centre, drawn, bounds),
                            "{key} at {pos:?} stands on the turned barracks"
                        );
                    } else {
                        assert!(
                            !turned_overlap(centre, pos, drawn, et.footprint_w * 1000),
                            "turned {key} at {pos:?} overlaps the turned barracks"
                        );
                    }
                }
            }
        }
    }
    assert!(allowed > 100, "{allowed} placements round it");
    // As close as allowed: the next turned barracks east stands six tiles on, corner to corner
    // clear of the first.
    let next = Pos {
        x: centre.x + 6000,
        ..centre
    };
    assert_eq!(w.placement_turned(P1, barracks, next, 45, true), Ok(next));
    assert!(!turned_overlap(centre, next, drawn, drawn));
    w.place_for_setup(id(&w, "bld.city"), P1, at(30, 14))
        .unwrap();
    w.complete_research(P1, id(&w, "tech.military.1"));
    let builder = w
        .place_for_setup(id(&w, "unit.citizen"), P1, at(30, 30))
        .unwrap();
    order(
        &mut w,
        builder,
        "construct",
        Some(barracks),
        Some(next),
        Some(45),
    )
    .unwrap();
    ticks(&mut w, 3000);
    let built: Vec<(Pos, u16, bool)> = w
        .entities()
        .filter(|e| e.type_id == barracks)
        .map(|e| (e.pos, e.facing, e.build_progress.is_none()))
        .collect();
    assert_eq!(built, vec![(centre, 45, true), (next, 45, true)]);
    (w.hash(), w)
}

#[test]
fn a_building_beside_a_turned_barracks_never_stands_on_its_drawn_corners() {
    let (first, _) = beside_a_turned_barracks();
    let (second, _) = beside_a_turned_barracks();
    assert_eq!(first, second);
}

/// A barracks turned 45 degrees and an enemy priest sent along a row that passes a tile and a
/// half off its centre, inside its drawn corner and outside the square kept before task 179.
/// Returns the state hash and every tick's distance check.
fn past_a_turned_corner() -> (u64, World) {
    let mut w = world_sized(40, 40, "age.classical");
    let barracks = id(&w, "bld.barracks");
    let building = w
        .place_turned_for_setup(barracks, P1, at(20, 20), 45)
        .unwrap();
    let centre = w.entity(building).unwrap().pos;
    assert_eq!(centre, Pos::flat(21_000, 21_000));
    let drawn = w.rules.entity_types[&barracks].footprint_w * 1000;
    // No tile the drawn barracks reaches into can be walked on, by anyone.
    let class = w.rules.entity_types[&id(&w, "unit.priest")]
        .movement
        .as_ref()
        .unwrap()
        .movement_class_id;
    for y in 14..28 {
        for x in 14..28 {
            let bounds = [
                i64::from(x) * 1000,
                i64::from(y) * 1000,
                i64::from(x + 1) * 1000,
                i64::from(y + 1) * 1000,
            ];
            if reaches_into_turned(centre, drawn, bounds) {
                for team in [1, 2] {
                    assert!(
                        !w.surfaces[0].pathing.passable_as(
                            class,
                            Some(team),
                            Tile::new(0, x, y),
                            None
                        ),
                        "tile {:?} under the drawn barracks is open to team {team}",
                        (x, y)
                    );
                }
            }
        }
    }
    let priest = w
        .place_for_setup(id(&w, "unit.priest"), P2, at(10, 23))
        .unwrap();
    order(&mut w, priest, "move", None, Some(at(32, 23)), None).unwrap();
    for _ in 0..1500 {
        w.step();
        let p = w.entity(priest).unwrap().pos;
        let l1 = i64::from((p.x - centre.x).abs()) + i64::from((p.y - centre.y).abs());
        assert!(
            2 * l1 * l1 >= drawn * drawn,
            "the priest at {p:?} walks through the barracks' corner"
        );
    }
    assert!(tile(&w, priest).0 >= 31, "arrived: {:?}", tile(&w, priest));
    (w.hash(), w)
}

#[test]
fn a_unit_never_walks_through_a_turned_barracks_corner() {
    let (first, _) = past_a_turned_corner();
    let (second, _) = past_a_turned_corner();
    assert_eq!(first, second);
}

/// A stone wall laid along the diagonal of a 24 × 24 plain, piece by piece with its line's
/// facing, and an enemy sent across it.
fn diagonal_wall() -> (u64, World) {
    let mut w = world_sized(24, 24, "age.classical");
    let wall = id(&w, "bld.stone_wall");
    let sites = w
        .line_sites(P1, wall, &[at(0, 23), at(23, 0)], &[])
        .unwrap();
    assert_eq!(sites.len(), 24, "one piece a tile of the diagonal");
    let rules = w.rules.clone();
    let et = &rules.entity_types[&wall];
    for site in &sites {
        assert_eq!(site.facing % 90, 45, "{site:?}");
        // A line piece keeps a one-tile square, so it joins the piece before it corner to
        // corner instead of overlapping it.
        assert_eq!(crate::turned_footprint(et, site.facing), (1, 1));
        assert_eq!(
            w.placement_turned(P1, wall, site.pos, site.facing, true),
            Ok(site.pos)
        );
        w.place_turned_for_setup(wall, P1, site.pos, site.facing)
            .unwrap();
    }
    let enemy = w
        .place_for_setup(id(&w, "unit.priest"), P2, at(4, 4))
        .unwrap();
    order(&mut w, enemy, "move", None, Some(at(18, 18)), None).unwrap();
    ticks(&mut w, 1200);
    let (x, y) = tile(&w, enemy);
    assert!(x + y < 23, "the enemy stays on its side: {:?}", (x, y));
    (w.hash(), w)
}

#[test]
fn a_turned_wall_line_still_joins() {
    let (first, _) = diagonal_wall();
    let (second, _) = diagonal_wall();
    assert_eq!(first, second);
}
