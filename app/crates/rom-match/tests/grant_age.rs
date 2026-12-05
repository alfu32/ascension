// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 212: a script's age, technology and ascension grants apply on every map kind (flat map,
//! single planet, universe), the same way, and a match built from them runs alike twice.

use rom_match::{ContentRequest, MapKind, MatchSettings, PLAYER_ONE, ScriptSetup};
use rom_rules::{DefId, TechEffectKind, TechKind};
use rom_sim::{PlayerId, World};

/// Industrial age for everyone, its technologies researched for player one, and player two
/// ready to ascend.
const SCRIPT: &str = "0 grant-age age.industrial\n0 research-all 1\n0 ascension-ready 2\n";

/// Ticks each match runs before the hashes are compared.
const TICKS: u64 = 400;

fn settings(map: MapKind, script: &str) -> MatchSettings {
    MatchSettings {
        content: ContentRequest {
            seed: 1,
            players: 2,
            map_size: (96, 96),
            ..ContentRequest::default()
        },
        map,
        script: ScriptSetup::scan(script).expect("script"),
        ai: Some(Vec::new()),
        humans: vec![PLAYER_ONE],
        ..MatchSettings::default()
    }
}

/// The map kinds a script can start: a flat map, one sphere planet and a universe.
fn kinds() -> [MapKind; 3] {
    [MapKind::Flat, MapKind::Sphere(48), MapKind::Universe]
}

/// Builds the match, checks the grants are in the world before the first tick, runs it and
/// returns the state hash at the start and the end.
fn run(map: MapKind) -> (u64, u64) {
    let built = settings(map, SCRIPT).build().expect("match");
    let mut core = built.leader();
    let world = core.world();
    assert_eq!(world.tick(), 0);
    let rules = world.rules().clone();
    let industrial = rules.id_of("age.industrial").expect("industrial");
    for player in world.players().filter(|p| p.id != PlayerId(0)) {
        assert_eq!(player.age, industrial, "{map:?}: player {}", player.id.0);
    }
    let owned = researched_up_to(world, PLAYER_ONE, industrial, map);
    assert!(owned > 0, "{map:?}: no technology of the age");
    assert!(world.ascension_ready(PlayerId(2)), "{map:?}: ascension");
    assert!(
        !world.ascension_ready(PLAYER_ONE),
        "{map:?}: only player two"
    );
    let start = world.hash();
    for _ in 0..TICKS {
        core.lead(Vec::new());
    }
    (start, core.world().hash())
}

fn owns(world: &World, player: PlayerId, tech: DefId) -> bool {
    world
        .players()
        .find(|p| p.id == player)
        .is_some_and(|p| p.techs.get(&tech).is_some_and(|n| *n > 0))
}

/// Checks the player owns every technology it could research up to `age` and none beyond, by
/// the rule `research-all` follows (`rom-sim` `complete_research_for_setup`), and returns how
/// many it owns.
fn researched_up_to(world: &World, player: PlayerId, age: DefId, map: MapKind) -> usize {
    let rules = world.rules();
    let p = world.players().find(|p| p.id == player).expect("player");
    assert_eq!(p.age, age, "{map:?}: the age is kept");
    let reached = rules.ages[&age].ordinal;
    let sources = p.active_sources();
    let age_of = |a: &DefId| rules.ages.get(a).map(|a| a.ordinal);
    for (id, tech) in &rules.techs {
        let needs_later_age = rules
            .prerequisites
            .get(id)
            .into_iter()
            .flatten()
            .filter_map(|r| age_of(&r.requires_def_id))
            .any(|o| o > reached);
        let advance_beyond = rules.tech_effects.get(id).into_iter().flatten().any(|e| {
            e.effect == TechEffectKind::SetAge
                && e.target_def_id.and_then(|a| age_of(&a)) > Some(reached)
        });
        let has = owns(world, player, *id);
        if needs_later_age || advance_beyond || rules.ascends(*id) {
            assert!(!has, "{map:?}: {} is beyond the age", rules.key(*id));
        } else if tech.kind != TechKind::Handicap
            && rules.is_unlocked(*id, &sources, &Default::default())
        {
            assert!(has, "{map:?}: {} was left out", rules.key(*id));
        }
    }
    p.techs.values().filter(|n| **n > 0).count()
}

/// Task 212: on every map kind the script's grants are applied before the first tick, and two
/// runs from the same settings agree.
#[test]
fn grant_age_applies_on_every_map_kind_and_runs_alike_twice() {
    for map in kinds() {
        let first = run(map);
        assert_eq!(first, run(map), "{map:?}: two runs differ");
        // The grants are part of the state: a match without the script is another match.
        let plain = settings(map, "").build().expect("plain").game.world.hash();
        assert_ne!(first.0, plain, "{map:?}: the script changed nothing");
    }
}

/// Every map kind researches the same technologies for the same age.
#[test]
fn every_map_kind_researches_the_same_technologies() {
    let counts: Vec<usize> = kinds()
        .into_iter()
        .map(|map| {
            let built = settings(map, SCRIPT).build().expect("match");
            let world = &built.game.world;
            let industrial = world.rules().id_of("age.industrial").unwrap();
            researched_up_to(world, PLAYER_ONE, industrial, map)
        })
        .collect();
    assert!(counts.windows(2).all(|w| w[0] == w[1]), "{counts:?}");
}

/// An unknown age is refused on every map kind, as in a universe before.
#[test]
fn an_unknown_age_is_refused_everywhere() {
    for map in kinds() {
        let error = settings(map, "0 grant-age age.none\n")
            .build()
            .expect_err("unknown age");
        assert!(error.contains("unknown age"), "{map:?}: {error}");
    }
}

/// A `grant-tech` line gives player one the technology on every map kind, and no one else.
#[test]
fn grant_tech_applies_on_every_map_kind() {
    for map in kinds() {
        let built = settings(
            map,
            "0 grant-age age.industrial\n0 grant-tech tech.age.modern\n",
        )
        .build()
        .expect("match");
        let world = &built.game.world;
        let modern = world.rules().id_of("tech.age.modern").expect("advance");
        assert!(owns(world, PLAYER_ONE, modern), "{map:?}: player one");
        assert!(!owns(world, PlayerId(2), modern), "{map:?}: player two");
    }
}
