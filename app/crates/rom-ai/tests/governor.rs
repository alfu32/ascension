// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The governor of an automated colony (task 73): it keeps its sites standing up to the caps
//! in data, inside the colony's area, through ordinary orders; it rebuilds what is lost,
//! stops while paused, says what it waits for, and runs the same twice. A brain in the
//! abundance age builds a colony and keeps its governor on; a brain in the colony's own age
//! researches it and founds one (task 214), also in a town crowded to its edges (task 219).

mod common;

use rom_ai::{Brain, Waiting, colony_status, run_governors};
use rom_geo::CubeSurface;
use rom_rules::{DefId, Rules};
use rom_sim::{Command, EntityId, MatchOptions, Player, PlayerId, Pos, World};
use std::sync::Arc;

const P1: PlayerId = PlayerId(1);

fn id(rules: &Rules, key: &str) -> DefId {
    rules.id_of(key).unwrap_or_else(|| panic!("{key}"))
}

fn colony_type(rules: &Rules) -> DefId {
    rules
        .entity_types
        .values()
        .find(|et| et.colony.is_some())
        .expect("a colony type")
        .id
}

fn at(x: i32, y: i32) -> Pos {
    Pos {
        x,
        y,
        face: 0,
        ..Pos::default()
    }
}

/// The research a city offers (the colony's among it), the abundance age, and `stock` of
/// every resource; without the age's own research, so prices stand.
fn player(rules: &Rules, n: u32, stock: i64) -> Player {
    let city = id(rules, "bld.city");
    let techs = rules
        .production
        .get(&city)
        .into_iter()
        .flatten()
        .filter(|p| rules.techs.contains_key(&p.product_def_id))
        .map(|p| (p.product_def_id, 1))
        .collect();
    Player {
        id: PlayerId(n),
        team: n,
        faction: id(rules, "nation.romans"),
        age: id(rules, "age.abundance"),
        resources: rules.resources.keys().map(|r| (*r, stock)).collect(),
        techs,
    }
}

/// A plain planet with a wood east of the colony, player 1's city at the middle of face 0
/// and a complete colony 40 tiles east of it.
fn world(rules: &Arc<Rules>, stock: i64) -> (World, EntityId) {
    world_with(rules, stock, None)
}

/// As `world`, with one resource's stock set apart.
fn world_with(rules: &Arc<Rules>, stock: i64, special: Option<(DefId, i64)>) -> (World, EntityId) {
    let surface = CubeSurface { n: 256 };
    let plain = id(rules, "ter.plain");
    let forest = id(rules, "ter.forest");
    let mut terrain = vec![plain; surface.len()];
    for y in 120..136 {
        for x in 184..190 {
            terrain[y * 256 + x] = forest;
        }
    }
    let mut w = World::from_sphere(
        rules.clone(),
        surface,
        terrain,
        &[],
        73,
        vec![{
            let mut p = player(rules, 1, stock);
            if let Some((resource, amount)) = special {
                p.resources.insert(resource, amount);
            }
            p
        }],
    )
    .unwrap();
    w.place_for_setup(id(rules, "bld.city"), P1, at(128_500, 128_500))
        .unwrap();
    let colony = w
        .place_for_setup(colony_type(rules), P1, at(168_500, 128_500))
        .unwrap();
    (w, colony)
}

fn run(w: &mut World, ticks: u64) {
    for _ in 0..ticks {
        run_governors(w);
        w.step();
    }
}

fn counts(w: &World, colony: EntityId) -> Vec<(i64, i64)> {
    colony_status(w, colony)
        .unwrap()
        .sites
        .iter()
        .map(|s| (s.count, s.cap))
        .collect()
}

#[test]
fn the_governor_keeps_fifteen_sites_in_its_area_and_rebuilds_them() {
    let rules = rules();
    let run_once = || {
        let (mut w, colony) = world(&rules, 100_000);
        run(&mut w, 4_000);
        assert_eq!(counts(&w, colony), vec![(5, 5), (5, 5), (5, 5)]);
        assert_eq!(colony_status(&w, colony).unwrap().waiting, Waiting::Nothing);
        let sites: Vec<EntityId> = w.colony_buildings(colony);
        assert_eq!(sites.len(), 15);
        let radius = w.city_economic_radius(colony) as u64;
        let centre = w.entity(colony).unwrap().pos;
        for site in &sites {
            let e = w.entity(*site).unwrap();
            assert!(e.build_progress.is_none(), "unfinished {site:?}");
            assert_eq!(w.city_of(*site), Some(colony));
            assert!(w.distance(centre, e.pos).unwrap() < radius);
        }
        // Each woodcutter's camp stands by the wood east of the colony.
        let camp = rules.entity_types[&colony_type(&rules)]
            .colony
            .as_ref()
            .unwrap()
            .sites[1]
            .site_type_id;
        assert!(
            sites
                .iter()
                .filter_map(|s| w.entity(*s))
                .filter(|e| e.type_id == camp)
                .all(|e| e.pos.x > centre.x),
            "camps by the wood"
        );
        // A site lost is built again.
        w.despawn(sites[0]).unwrap();
        assert_eq!(counts(&w, colony).iter().map(|c| c.0).sum::<i64>(), 14);
        run(&mut w, 600);
        assert_eq!(counts(&w, colony), vec![(5, 5), (5, 5), (5, 5)]);
        w.hash()
    };
    assert_eq!(run_once(), run_once());
}

#[test]
fn a_paused_governor_waits_and_one_without_means_says_what_it_needs() {
    let rules = rules();
    let (mut w, colony) = world(&rules, 100_000);
    w.submit(Command {
        player: P1,
        executor: colony,
        kind: "pause_governor".into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    })
    .unwrap();
    run(&mut w, 400);
    assert_eq!(colony_status(&w, colony).unwrap().waiting, Waiting::Paused);
    assert!(w.colony_buildings(colony).is_empty());

    // A farm priced out of reach: with full stores for everything else, the kinds it can pay for
    // are built meanwhile, and the governor names what the farm lacks.
    let priced = {
        let db = rom_rules::build_rules_db(
            include_str!("../../../db/schema.sql"),
            &format!(
                "{}\nUPDATE cost SET amount=1000000 WHERE resource_id=\
                 (SELECT id FROM def WHERE key='res.metal') AND def_id=\
                 (SELECT id FROM def WHERE key='bld.auto_farm');",
                include_str!("../../../db/seed.sql")
            ),
        )
        .unwrap();
        Arc::new(Rules::load(&db).unwrap())
    };
    let (mut w, colony) = world(&priced, 100_000);
    run(&mut w, 4_000);
    assert_eq!(counts(&w, colony), vec![(0, 5), (5, 5), (5, 5)]);
    let Waiting::Resources(site, missing) = colony_status(&w, colony).unwrap().waiting else {
        panic!("waits for resources");
    };
    assert_eq!(site, priced.id_of("bld.auto_farm").unwrap());
    let metal = priced.id_of("res.metal").unwrap();
    let have = w.players().find(|p| p.id == P1).unwrap().resources[&metal];
    assert_eq!(missing, vec![(metal, 1_000_000 - have)]);
}

/// With the seed's own prices and a little metal, the governor builds what it can pay for,
/// one of each kind, then waits for the metal of the next farm; twice alike.
#[test]
fn with_the_seed_prices_a_governor_waits_for_metal() {
    let rules = rules();
    let run_once = || {
        let (w, colony) = world(&rules, 10_000);
        let metal = rules.id_of("res.metal").unwrap();
        let kinds: Vec<DefId> = colony_status(&w, colony)
            .unwrap()
            .sites
            .iter()
            .map(|s| s.site_type)
            .collect();
        // Exactly enough metal for one of each kind.
        let one_each: i64 = kinds
            .iter()
            .map(|k| {
                w.price(P1, *k)
                    .iter()
                    .find(|(r, _)| *r == metal)
                    .map_or(0, |(_, n)| *n)
            })
            .sum();
        assert!(one_each > 0, "automated sites have a metal price");
        // The same world, with exactly that much metal.
        let (mut w, colony) = world_with(&rules, 10_000, Some((metal, one_each)));
        run(&mut w, 2_000);
        assert_eq!(counts(&w, colony), vec![(1, 5), (1, 5), (1, 5)]);
        let Waiting::Resources(site, missing) = colony_status(&w, colony).unwrap().waiting else {
            panic!("waits for metal");
        };
        assert_eq!(site, kinds[0]);
        let price = w.price(P1, site);
        let farm_metal = price.iter().find(|(r, _)| *r == metal).unwrap().1;
        assert_eq!(missing, vec![(metal, farm_metal)]);
        w.hash()
    };
    assert_eq!(run_once(), run_once());
}

/// A brain in the abundance age, with its city's research done, founds an automated colony
/// and turns a paused governor back on.
#[test]
fn a_brain_builds_a_colony_and_keeps_its_governor_on() {
    let rules = rules();
    let run_once = || {
        let (w, _) = common::plain(&rules, 7, &[("balanced", "moderate")]);
        // The same start in the abundance age with the city's research done.
        let mut players: Vec<Player> = w.players().cloned().collect();
        for p in players.iter_mut().filter(|p| p.id == P1) {
            let abundant = player(&rules, 1, 20_000);
            p.age = abundant.age;
            p.techs = abundant.techs;
            p.resources = abundant.resources;
        }
        let mut world = World::new(rules.clone(), w.map().clone(), 7, players)
            .unwrap()
            .with_match_options(MatchOptions {
                victories: Default::default(),
                ..MatchOptions::default()
            })
            .unwrap();
        for e in w.entities() {
            world.place_for_setup(e.type_id, e.owner, e.pos).unwrap();
        }
        world.reveal_terrain(P1, rom_sim::BodyId(0));
        let mut brain = Brain::new(rules.clone(), P1, "balanced", "moderate", 7).unwrap();
        let mut colony = None;
        for _ in 0..12_000 {
            brain.step(&mut world);
            run_governors(&mut world);
            world.step();
            if colony.is_none()
                && let Some(found) = rom_ai::governor::colonies(&world, P1)
                    .into_iter()
                    .find(|c| world.entity(*c).is_some_and(|e| e.build_progress.is_none()))
            {
                colony = Some(found);
                world
                    .submit(Command {
                        player: P1,
                        executor: found,
                        kind: "pause_governor".into(),
                        subject: None,
                        target_entity: None,
                        target_pos: None,
                        queue: false,
                        text: None,
                        facing: None,
                    })
                    .unwrap();
            }
        }
        let colony = colony.expect("the brain founded a colony");
        assert!(!world.governor_paused(colony), "the brain resumed it");
        assert!(
            !world.colony_buildings(colony).is_empty(),
            "its governor built"
        );
        world.hash()
    };
    assert_eq!(run_once(), run_once());
}

/// Task 214: the colony comes in the age its research needs (the Spacefaring age); a brain that
/// reaches that age without the research researches it, whatever its price, and founds a
/// colony. The same start twice gives the same state.
#[test]
fn a_brain_researches_the_colony_in_its_age_and_founds_one() {
    let rules = rules();
    let research = rules
        .prerequisites
        .get(&colony_type(&rules))
        .into_iter()
        .flatten()
        .map(|p| p.requires_def_id)
        .find(|d| rules.techs.contains_key(d))
        .expect("the colony's research");
    let age = rules
        .prerequisites
        .get(&research)
        .into_iter()
        .flatten()
        .map(|p| p.requires_def_id)
        .find(|d| rules.ages.contains_key(d))
        .expect("the research's age");
    let run_once = || {
        let (w, _) = common::plain(&rules, 7, &[("balanced", "moderate")]);
        let mut players: Vec<Player> = w.players().cloned().collect();
        for p in players.iter_mut().filter(|p| p.id == P1) {
            p.age = age;
            p.resources = rules.resources.keys().map(|r| (*r, 60_000)).collect();
        }
        let mut world = World::new(rules.clone(), w.map().clone(), 7, players)
            .unwrap()
            .with_match_options(MatchOptions {
                victories: Default::default(),
                ..MatchOptions::default()
            })
            .unwrap();
        for e in w.entities() {
            world.place_for_setup(e.type_id, e.owner, e.pos).unwrap();
        }
        world.reveal_terrain(P1, rom_sim::BodyId(0));
        let mut brain = Brain::new(rules.clone(), P1, "balanced", "moderate", 7).unwrap();
        let mut founded = None;
        for _ in 0..12_000 {
            brain.step(&mut world);
            run_governors(&mut world);
            world.step();
            if rom_ai::governor::colonies(&world, P1)
                .into_iter()
                .any(|c| world.entity(c).is_some_and(|e| e.build_progress.is_none()))
            {
                founded = Some(world.tick());
                break;
            }
        }
        let player = world.players().find(|p| p.id == P1).unwrap();
        assert!(player.techs.contains_key(&research), "the research is done");
        let founded = founded.expect("the brain founded a colony");
        (founded, world.hash())
    };
    assert_eq!(run_once(), run_once());
}

/// Task 219: a brain in a crowded town founds a colony on open ground beyond it. The player is
/// in the colony's age with its research done; towers fill the town out past the ring where a
/// city would be sited (34 tiles), with a tile between them and none left for a colony, so
/// only the land beyond them has room. The brain founds a colony there, at the city spacing
/// from its town, and the colony's governor builds. The same start twice gives the same state.
#[test]
fn a_brain_in_a_crowded_town_founds_a_colony_beyond_it() {
    let rules = rules();
    let colony = colony_type(&rules);
    let research = rules
        .prerequisites
        .get(&colony)
        .into_iter()
        .flatten()
        .map(|p| p.requires_def_id)
        .find(|d| rules.techs.contains_key(d))
        .expect("the colony's research");
    let age = rules
        .prerequisites
        .get(&research)
        .into_iter()
        .flatten()
        .map(|p| p.requires_def_id)
        .find(|d| rules.ages.contains_key(d))
        .expect("the research's age");
    let filler = id(&rules, "bld.tower");
    let (fw, fh) = {
        let t = &rules.entity_types[&filler];
        (t.footprint_w as i32, t.footprint_h as i32)
    };
    let spacing = rules.constant("city.spacing").expect("city spacing");
    let run_once = || {
        let (w, _) = common::plain(&rules, 11, &[("balanced", "moderate")]);
        let mut players: Vec<Player> = w.players().cloned().collect();
        for p in players.iter_mut().filter(|p| p.id == P1) {
            p.age = age;
            p.techs.insert(research, 1);
            p.resources = rules.resources.keys().map(|r| (*r, 60_000)).collect();
        }
        let mut world = World::new(rules.clone(), w.map().clone(), 11, players)
            .unwrap()
            .with_match_options(MatchOptions {
                victories: Default::default(),
                ..MatchOptions::default()
            })
            .unwrap();
        for e in w.entities() {
            world.place_for_setup(e.type_id, e.owner, e.pos).unwrap();
        }
        world.reveal_terrain(P1, rom_sim::BodyId(0));
        let city = world
            .entities()
            .find(|e| e.owner == P1 && world.is_city_type(e.type_id))
            .map(|e| e.pos)
            .unwrap();
        let (cx, cy) = (city.x / 1000, city.y / 1000);
        let units: Vec<Pos> = world
            .entities()
            .filter(|e| e.owner == P1 && !world.is_city_type(e.type_id))
            .map(|e| e.pos)
            .collect();
        // Towers from beside the centre out to 35 tiles, a free tile between them.
        let mut towers = 0;
        for y in (cy - 36..=cy + 36).step_by((fh + 1) as usize) {
            for x in (cx - 36..=cx + 36).step_by((fw + 1) as usize) {
                let (dx, dy) = (x - cx, y - cy);
                if dx.abs() <= 6 && dy.abs() <= 6 || dx * dx + dy * dy > 35 * 35 {
                    continue;
                }
                let at = Pos::flat(x * 1000 + fw * 500, y * 1000 + fh * 500);
                if units
                    .iter()
                    .any(|u| (u.x - at.x).abs() < 2500 && (u.y - at.y).abs() < 2500)
                {
                    continue;
                }
                // Node terrain refuses a building; it stays as it is.
                towers += i32::from(world.place_for_setup(filler, P1, at).is_ok());
            }
        }
        assert!(towers > 300, "the town is crowded: {towers} towers");
        let mut brain = Brain::new(rules.clone(), P1, "balanced", "moderate", 11).unwrap();
        let mut founded = None;
        for _ in 0..16_000 {
            brain.step(&mut world);
            run_governors(&mut world);
            world.step();
            if founded.is_none()
                && let Some(found) = rom_ai::governor::colonies(&world, P1)
                    .into_iter()
                    .find(|c| world.entity(*c).is_some_and(|e| e.build_progress.is_none()))
            {
                founded = Some((world.tick(), found));
            }
            if let Some((_, found)) = founded
                && !world.colony_buildings(found).is_empty()
            {
                break;
            }
        }
        let (tick, found) = founded.expect("the brain founded a colony");
        let at = world.entity(found).unwrap().pos;
        let apart = world.distance(city, at).unwrap();
        assert!(
            apart >= spacing as u64 && apart > 34_000,
            "the colony stands beyond the crowded ring: {apart}"
        );
        assert!(
            !world.colony_buildings(found).is_empty(),
            "its governor built"
        );
        (tick, world.hash())
    };
    assert_eq!(run_once(), run_once());
}

fn rules() -> Arc<Rules> {
    common::rules()
}
