// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 258: a planet brought to life is generated at random by the match's planet generator,
//! which every match installs: two generations give two worlds, a scenario of bringing to life,
//! generating twice and painting runs alike twice, and a save in the middle loads with the
//! generator and goes on alike.

use rom_match::{
    ComputerPlayers, ContentRequest, MapKind, MatchSettings, PLAYER_ONE, ScriptSetup, load_match,
    save_match,
};
use rom_save::MatchInfo;
use rom_sim::{BodyId, Command, EntityId, Pos, World};
use std::sync::Arc;

/// A universe match of two players where player one ascended, took the good and brought the
/// first dormant body of its home system to life.
fn living() -> (World, BodyId) {
    let probe = rom_match::load_rules().expect("rules");
    let last = probe.ages.values().max_by_key(|a| a.ordinal).unwrap().id;
    let settings = MatchSettings {
        content: ContentRequest {
            seed: 1,
            players: 2,
            ..ContentRequest::default()
        },
        map: MapKind::Universe,
        script: ScriptSetup {
            age: Some(probe.key(last).to_owned()),
            ascension_ready: vec![1],
            ..ScriptSetup::default()
        },
        ai: Some(Vec::new()),
        humans: vec![PLAYER_ONE],
        ..MatchSettings::default()
    };
    let built = settings.build().expect("match");
    let mut world = built.game.world;
    assert!(world.has_surface_generator(), "every match installs it");
    let rules = Arc::clone(world.rules());
    let city = built.game.starts[0].city_pos;
    let library = rules.id_of("bld.library").unwrap();
    let library = world
        .place_for_setup(library, PLAYER_ONE, world.offset(city, 12_000, 0))
        .expect("a library");
    let tech = rules.production[&rules.id_of("bld.library").unwrap()]
        .iter()
        .find(|p| rules.ascends(p.product_def_id))
        .unwrap()
        .product_def_id;
    world
        .submit(Command {
            subject: Some(tech),
            ..power(library, "research")
        })
        .unwrap();
    while !world.is_ascended(PLAYER_ONE) {
        world.step();
        assert!(world.tick() < 20_000);
    }
    let avatar = world.avatar_choices(PLAYER_ONE).first().copied();
    world
        .submit(Command {
            subject: avatar,
            ..power(EntityId(0), rom_sim::ASCEND_GOOD)
        })
        .unwrap();
    world.step();
    let home = world.home_body(PLAYER_ONE).unwrap();
    let system = world.body(home).unwrap().system;
    let rock = world
        .dormant_bodies()
        .map(|(b, _)| b)
        .find(|b| world.body(*b).is_some_and(|i| i.system == system))
        .expect("a rock at home");
    let marker = world.body_marker(rock).unwrap();
    world
        .submit(Command {
            target_entity: Some(marker),
            ..power(EntityId(0), "bring_life")
        })
        .unwrap();
    world.step();
    assert!(world.living(rock).is_some());
    (world, rock)
}

fn power(executor: EntityId, kind: &str) -> Command {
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

fn regenerate(world: &mut World, rock: BodyId) {
    let marker = world.body_marker(rock).unwrap();
    world
        .submit(Command {
            target_entity: Some(marker),
            ..power(EntityId(0), rom_sim::REGENERATE)
        })
        .unwrap();
}

fn paint(world: &mut World, rock: BodyId, brush: &str, face: u8) {
    let brush = world.rules().id_of(brush).unwrap();
    world
        .submit(Command {
            subject: Some(brush),
            target_pos: Some(Pos::on(rock, face, 20_500, 20_500)),
            ..power(EntityId(0), "paint")
        })
        .unwrap();
}

/// The surface of `rock`: terrain and heights per tile, and its deposits.
fn surface(world: &World, rock: BodyId) -> (Vec<rom_rules::DefId>, Vec<u8>, Vec<Pos>) {
    let deposits = world
        .entities()
        .filter(|e| e.pos.body == rock && world.rules().entity_types[&e.type_id].node.is_some())
        .map(|e| e.pos)
        .collect();
    (
        world.surface(rock).unwrap().terrain().to_vec(),
        world.living(rock).unwrap().heights.clone(),
        deposits,
    )
}

/// Generates twice, then paints, and runs on: the hash at the end.
fn scenario(world: &mut World, rock: BodyId) -> u64 {
    let barren = surface(world, rock);
    regenerate(world, rock);
    world.step();
    let first = surface(world, rock);
    assert_ne!(first.0, barren.0, "a world replaced the barren rock");
    let rules = Arc::clone(world.rules());
    let sea = world.sea_height();
    let ground = first
        .0
        .iter()
        .filter(|t| rules.terrains[*t].layer == rom_rules::Layer::Ground)
        .count();
    assert!(ground > 0 && ground < first.0.len(), "land and sea");
    for (t, h) in first.0.iter().zip(&first.1) {
        let land = rules.terrains[t].layer == rom_rules::Layer::Ground;
        assert_eq!(land, *h >= sea, "water below the sea, ground above");
    }
    regenerate(world, rock);
    world.step();
    let second = surface(world, rock);
    assert_ne!(second.0, first.0, "each generation a new world");
    assert_ne!(second.1, first.1);
    paint(world, rock, "brush.land.huge", 0);
    world.step();
    let living = world.living(rock).unwrap();
    assert_eq!((living.generations, living.strokes), (2, 3));
    for _ in 0..100 {
        world.step();
    }
    world.hash()
}

#[test]
fn a_planet_generated_twice_then_painted_runs_alike() {
    let (world, rock) = living();
    let rules = Arc::clone(world.rules());
    let mut twin = World::restore(Arc::clone(&rules), world.snapshot()).unwrap();
    // A restored world has no generator until one is installed, as `load_match` does (a save
    // naming no style takes the default style of a universe match, as this one was made).
    assert!(!twin.has_surface_generator());
    let mut world = world;
    let info = MatchInfo {
        seed: 1,
        speed_pct: 100,
        ..MatchInfo::default()
    };
    rom_match::computer::install_surface_generator(&mut twin, &info);
    assert!(twin.has_surface_generator());
    assert_eq!(scenario(&mut world, rock), scenario(&mut twin, rock));
}

#[test]
fn a_save_between_generations_loads_and_goes_on_alike() {
    let (mut world, rock) = living();
    regenerate(&mut world, rock);
    world.step();
    // Saved with the second generation still to be applied.
    regenerate(&mut world, rock);
    let dir = std::env::temp_dir().join(format!("rom-regenerate-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("match.rom");
    let info = MatchInfo {
        seed: 1,
        speed_pct: 100,
        ..MatchInfo::default()
    };
    let computers = ComputerPlayers::new(&mut world, &[], 1, &[PLAYER_ONE]).unwrap();
    save_match(&path, &world, &info, &computers).unwrap();
    let rules = Arc::clone(world.rules());
    let (mut loaded, _, _) = load_match(&path, &rules).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert!(loaded.has_surface_generator(), "the loader installs it");
    assert_eq!(loaded.hash(), world.hash());
    for w in [&mut world, &mut loaded] {
        w.step();
        paint(w, rock, "brush.mountains.small", 1);
        w.step();
        regenerate(w, rock);
        for _ in 0..60 {
            w.step();
        }
        assert_eq!(w.living(rock).unwrap().generations, 3);
    }
    assert_eq!(loaded.hash(), world.hash());
    assert_eq!(surface(&loaded, rock), surface(&world, rock));
}
