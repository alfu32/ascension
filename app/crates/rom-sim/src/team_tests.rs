// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Teams chosen at setup (task 195): players put in one team by the setup path
//! ([`World::set_team_for_setup`]) are allies in every rule: they do not harm each other, an
//! attack order on a teammate is refused, they share vision, their borders do not wear each
//! other's units down, and they win together.

use crate::{Command, EntityId, MapGrid, Outcome, Player, PlayerId, PlayerStatus, Pos, SimError};
use crate::{Elimination, MatchOptions, SimRng, World};
use rom_rules::{Rules, VictoryRule, build_rules_db};
use std::{collections::BTreeMap, sync::Arc};

const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);
const P4: PlayerId = PlayerId(4);

const GEOMETRY: &str = "UPDATE et_territory SET border_radius=24000, economic_radius=20000 WHERE is_city=1; UPDATE game_constant SET value=24000 WHERE key='city.spacing'; UPDATE game_constant SET value=0 WHERE key IN ('city.radius_per_building','city.radius_from_buildings_max');";

fn rules(sql: &str) -> Arc<Rules> {
    let db = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    db.execute_batch(GEOMETRY).unwrap();
    db.execute_batch(sql).unwrap();
    Arc::new(Rules::load(&db).unwrap())
}

/// A 96×96 plain with the neutral player and four players, each on its own team as setup
/// makes them; `teams` then puts players in the teams a setup chose.
fn world(sql: &str, teams: &[(PlayerId, u32)]) -> World {
    let rules = rules(sql);
    let players = (0..=4)
        .map(|n| Player {
            id: PlayerId(n),
            team: n,
            faction: rules.id_of("nation.romans").unwrap(),
            age: rules.id_of("age.ancient").unwrap(),
            resources: BTreeMap::new(),
            techs: BTreeMap::new(),
        })
        .collect();
    let plain = rules.id_of("ter.plain").unwrap();
    let mut w = World::new(
        rules,
        MapGrid::new(96, 96, vec![plain; 96 * 96]).unwrap(),
        7,
        players,
    )
    .unwrap();
    for (player, team) in teams {
        w.set_team_for_setup(*player, *team).unwrap();
    }
    w
}

/// Players one and two in team 1, three and four in team 2.
fn two_against_two(sql: &str) -> World {
    world(sql, &[(P1, 1), (P2, 1), (P3, 2), (P4, 2)])
}

fn spawn(w: &mut World, key: &str, owner: PlayerId, pos: Pos, behavior: &str) -> EntityId {
    let id = w
        .place_for_setup(w.rules.id_of(key).unwrap(), owner, pos)
        .unwrap();
    if w.rules.entity_types[&w.entity(id).unwrap().type_id]
        .weapons
        .is_empty()
    {
        return id;
    }
    let stance = w
        .rules
        .stances
        .values()
        .find(|s| s.behavior == behavior)
        .unwrap()
        .id;
    w.set_stance(owner, id, stance).unwrap();
    id
}

fn attack(w: &World, executor: EntityId, target: EntityId) -> Command {
    Command {
        player: w.entity(executor).unwrap().owner,
        executor,
        kind: "attack".into(),
        subject: None,
        target_entity: Some(target),
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    }
}

fn hp(w: &World, id: EntityId) -> i64 {
    w.entity(id).unwrap().hp
}

fn ticks(w: &mut World, n: u64) {
    for _ in 0..n {
        w.step();
    }
}

#[test]
fn setup_teams_make_allies_and_change_nothing_else() {
    let w = two_against_two("");
    assert!(w.allied(P1, P2) && w.allied(P3, P4));
    assert!(!w.allied(P1, P3) && !w.allied(P2, P4));
    assert!(!w.enemies(P1, P2) && w.enemies(P2, P3));
    assert!(!w.may_harm(P1, P2) && w.may_harm(P1, P4));
    // The neutral player keeps its own team; setup cannot move it, nor anyone once play began.
    let mut w = world("", &[]);
    assert_eq!(
        w.set_team_for_setup(PlayerId(0), 1),
        Err(SimError::InvalidPlayer)
    );
    w.step();
    assert_eq!(w.set_team_for_setup(P2, 1), Err(SimError::InvalidOptions));
}

/// Aggressive soldiers of two teammates stand side by side, and a teammate's unit stands in
/// the other's borders: nobody is hurt. With the players on their own teams they fight and the
/// borders wear the visitor down.
#[test]
fn teammates_never_damage_each_other() {
    let run = |teams: &[(PlayerId, u32)]| {
        let mut w = world("UPDATE et_weapon SET range_max=5000;", teams);
        spawn(
            &mut w,
            "bld.city",
            P1,
            Pos::flat(50_500, 50_500),
            "hold_fire",
        );
        let a = spawn(
            &mut w,
            "unit.spearman",
            P1,
            Pos::flat(20_000, 20_000),
            "aggressive",
        );
        let b = spawn(
            &mut w,
            "unit.spearman",
            P2,
            Pos::flat(21_500, 20_000),
            "aggressive",
        );
        let guest = spawn(
            &mut w,
            "unit.citizen",
            P2,
            Pos::flat(44_500, 50_500),
            "hold_fire",
        );
        let before = [hp(&w, a), hp(&w, b), hp(&w, guest)];
        ticks(&mut w, 200);
        let after = [a, b, guest].map(|id| w.entity(id).map_or(0, |e| e.hp));
        (before, after)
    };
    let (before, after) = run(&[(P1, 1), (P2, 1)]);
    assert_eq!(before, after, "teammates are unhurt");
    let (before, after) = run(&[]);
    assert!(
        after[0] < before[0] || after[1] < before[1],
        "enemies fight: {before:?} → {after:?}"
    );
    assert!(
        after[2] < before[2],
        "an enemy's borders wear a visitor down"
    );
}

#[test]
fn an_attack_order_on_a_teammate_is_refused() {
    let mut w = two_against_two("");
    let a = spawn(
        &mut w,
        "unit.spearman",
        P1,
        Pos::flat(20_000, 20_000),
        "hold_fire",
    );
    let friend = spawn(
        &mut w,
        "unit.citizen",
        P2,
        Pos::flat(22_000, 20_000),
        "hold_fire",
    );
    let foe = spawn(
        &mut w,
        "unit.citizen",
        P3,
        Pos::flat(20_000, 22_000),
        "hold_fire",
    );
    let before = w.hash();
    assert_eq!(
        w.submit(attack(&w, a, friend)),
        Err(SimError::InvalidAttackTarget)
    );
    assert_eq!(w.hash(), before);
    w.submit(attack(&w, a, foe)).unwrap();
}

#[test]
fn teammates_share_vision() {
    let mut w = two_against_two("");
    spawn(
        &mut w,
        "unit.citizen",
        P1,
        Pos::flat(20_500, 20_500),
        "hold_fire",
    );
    let foe = spawn(
        &mut w,
        "unit.citizen",
        P3,
        Pos::flat(22_500, 20_500),
        "hold_fire",
    );
    w.step();
    assert!(w.is_visible(P1, 20, 20));
    assert!(w.is_visible(P2, 20, 20), "a teammate sees what P1 sees");
    assert!(w.is_visible(P4, 22, 20), "so does P3's teammate");
    assert!(!w.is_visible(P1, 80, 80) && !w.is_visible(P2, 80, 80));
    let seen = |player| {
        w.visible_entities(player)
            .iter()
            .any(|s| matches!(s, crate::vision::Sighting::Live(e) if e.id == foe))
    };
    assert!(seen(P1) && seen(P2));
}

/// A team of two wins by conquest together when the other team's two players are out.
#[test]
fn the_team_wins_together() {
    let mut w = two_against_two(
        "UPDATE et_weapon SET shots=0 WHERE entity_type_id IN (SELECT id FROM entity_type WHERE class='building');",
    )
    .with_match_options(MatchOptions {
        elimination: Elimination::Conquest,
        ..MatchOptions::default()
    })
    .unwrap();
    for (owner, x) in [(P1, 15_500), (P2, 35_500), (P3, 55_500), (P4, 75_500)] {
        spawn(&mut w, "bld.city", owner, Pos::flat(x, 50_500), "hold_fire");
    }
    w.step();
    assert_eq!(w.outcome(), &Outcome::Playing);
    // Team 2 loses everything it has.
    let theirs: Vec<EntityId> = w
        .entities()
        .filter(|e| e.owner == P3 || e.owner == P4)
        .map(|e| e.id)
        .collect();
    for id in theirs {
        w.despawn(id).unwrap();
    }
    ticks(&mut w, 2);
    assert!(
        matches!(
            w.outcome(),
            Outcome::Won {
                team: 1,
                rule: VictoryRule::Conquest,
                ..
            }
        ),
        "{:?}",
        w.outcome()
    );
    for (player, status) in [
        (P1, PlayerStatus::Won),
        (P2, PlayerStatus::Won),
        (P3, PlayerStatus::Defeated),
        (P4, PlayerStatus::Defeated),
    ] {
        assert_eq!(w.player_status(player), Some(status), "{player:?}");
    }
}

/// Two against two, soldiers of every player in the middle: the same seed gives the same
/// state hash every tick, and the teams are part of it.
#[test]
fn two_against_two_runs_alike_twice() {
    let run = |teams: bool| {
        let mut w = if teams {
            two_against_two("UPDATE et_weapon SET range_max=5000;")
        } else {
            world("UPDATE et_weapon SET range_max=5000;", &[])
        };
        let mut rng = SimRng::new(11);
        for player in [P1, P2, P3, P4] {
            for _ in 0..3 {
                let x = 40_000 + rng.range(0, 16_000) as i32;
                let y = 40_000 + rng.range(0, 16_000) as i32;
                spawn(
                    &mut w,
                    "unit.spearman",
                    player,
                    Pos::flat(x, y),
                    "aggressive",
                );
            }
        }
        let mut hashes = Vec::new();
        for _ in 0..300 {
            w.step();
            hashes.push(w.hash());
        }
        hashes
    };
    let first = run(true);
    assert_eq!(first, run(true));
    assert_ne!(first, run(false));
}
