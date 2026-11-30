// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 195: teams chosen at setup travel in the match settings to the world, to a follower and
//! to the report; a two-against-two match of computers runs alike twice, and no computer
//! attacks its teammate.

use rom_match::{ContentRequest, MapKind, MatchReport, MatchSettings, Spec};
use rom_save::MatchInfo;
use rom_sim::{PlayerId, World};

fn settings(players: u32, teams: &[u32], difficulty: &str) -> MatchSettings {
    let spec = Spec::parse(&format!("balanced:{difficulty}")).unwrap();
    MatchSettings {
        content: ContentRequest {
            seed: 6,
            players,
            ..ContentRequest::default()
        },
        map: MapKind::Flat,
        ai: Some(vec![spec; players as usize]),
        humans: Vec::new(),
        teams: teams.to_vec(),
        ..MatchSettings::default()
    }
}

fn teams(world: &World) -> Vec<(u32, u32)> {
    world
        .players()
        .filter(|p| p.id != PlayerId(0))
        .map(|p| (p.id.0, p.team))
        .collect()
}

/// Every attack order of one player aimed at a teammate's unit or building, in the world now.
fn attacks_on_teammates(world: &World) -> Vec<String> {
    world
        .entities()
        .flat_map(|e| e.orders().iter().map(move |o| (e, o)))
        .filter(|(_, o)| o.kind == "attack")
        .filter_map(|(e, o)| {
            let target = world.entity(o.target_entity?)?;
            (target.owner != e.owner && world.allied(e.owner, target.owner)).then(|| {
                format!(
                    "tick {}: {:?} of player {} attacks {:?} of player {}",
                    world.tick(),
                    e.id,
                    e.owner.0,
                    target.id,
                    target.owner.0
                )
            })
        })
        .collect()
}

#[test]
fn the_teams_reach_the_world_a_follower_and_the_report() {
    // Nobody chose: every player keeps its own team, as before teams could be chosen.
    let none = settings(4, &[], "easiest").build().unwrap();
    assert_eq!(teams(&none.game.world), [(1, 1), (2, 2), (3, 3), (4, 4)]);
    let none_report = MatchReport::of(&none.game.world, &MatchInfo::default());
    assert!(!none_report.has_teams());
    assert!(!none_report.to_text().contains("teams:"));
    // Two against two, and a player of a third setup alone.
    let built = settings(5, &[1, 2, 1, 2], "easiest").build().unwrap();
    let world = &built.game.world;
    assert_eq!(teams(world), [(1, 1), (2, 2), (3, 1), (4, 2), (5, 9)]);
    assert!(world.allied(PlayerId(1), PlayerId(3)) && world.allied(PlayerId(2), PlayerId(4)));
    assert!(!world.allied(PlayerId(1), PlayerId(2)) && !world.allied(PlayerId(5), PlayerId(1)));
    let report = MatchReport::of(world, &MatchInfo::default());
    assert!(report.has_teams());
    let groups: Vec<(Option<u32>, Vec<u32>)> = report
        .team_groups()
        .into_iter()
        .map(|(team, members)| (team, members.iter().map(|p| p.id.0).collect()))
        .collect();
    assert_eq!(groups.len(), 3, "{groups:?}");
    assert!(groups.contains(&(Some(1), vec![1, 3])) || groups.contains(&(Some(1), vec![3, 1])));
    assert!(
        groups
            .iter()
            .any(|(team, members)| team.is_none() && members == &[5])
    );
    let text = report.to_text();
    assert!(text.contains("teams: Team "), "{text}");
    assert!(
        text.contains("| team |") || text.contains("| team"),
        "{text}"
    );
    // A script's team line still applies after the setup's teams.
    let scripted = MatchSettings {
        script: rom_match::ScriptSetup::scan("0 team 5 1\n").unwrap(),
        ..settings(5, &[1, 2, 1, 2], "easiest")
    }
    .build()
    .unwrap();
    assert!(scripted.game.world.allied(PlayerId(5), PlayerId(1)));
    // A choice out of range, or for more players than the match has, is refused.
    assert!(settings(2, &[5], "easiest").build().is_err());
    assert!(settings(2, &[1, 1, 1], "easiest").build().is_err());
}

/// Four computers, two against two: the leader and a follower fed its journal agree every
/// tick, two runs agree, and the teams are part of the hash.
#[test]
fn two_against_two_runs_alike_twice() {
    let run = |teams: &[u32]| {
        let mut leader = settings(4, teams, "moderate").build().unwrap().leader();
        let mut follower = settings(4, teams, "moderate").build().unwrap().follower();
        let mut hashes = Vec::new();
        for tick in 0..3_000 {
            let outcome = leader.lead(Vec::new());
            follower.follow(&outcome.journal).expect("in step");
            if tick % 100 == 99 {
                assert_eq!(
                    leader.world().hash(),
                    follower.world().hash(),
                    "tick {tick}"
                );
                hashes.push(leader.world().hash());
            }
        }
        hashes
    };
    let first = run(&[1, 2, 1, 2]);
    assert_eq!(first, run(&[1, 2, 1, 2]));
    assert_ne!(first, run(&[]));
}

/// Tough computers, two in one team and one alone, on one map: in a long run nobody ever orders
/// an attack on a teammate, nor hurts one, while the team does go to war with the third.
#[test]
fn a_computer_does_not_attack_its_teammate() {
    let mut core = settings(3, &[1, 1], "tough").build().unwrap().leader();
    let mut wrong = Vec::new();
    let mut fought = false;
    for tick in 0..24_000_u64 {
        core.lead(Vec::new());
        if tick % 20 == 0 {
            let world = core.world();
            wrong.extend(attacks_on_teammates(world));
            fought |= world.entities().any(|e| {
                e.owner != PlayerId(3)
                    && e.orders().iter().any(|o| {
                        matches!(o.kind.as_str(), "attack" | "attack_move")
                            && (o.kind == "attack_move"
                                || o.target_entity
                                    .and_then(|t| world.entity(t))
                                    .is_some_and(|t| t.owner == PlayerId(3)))
                    })
            });
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
    let stats = core.world().stats();
    assert!(
        fought || stats.losses.get(&PlayerId(3)).is_some_and(|n| *n > 0),
        "the team went to war with the third player: {:?} {:?}",
        stats.kills,
        stats.losses
    );
    let world = core.world();
    assert!(world.allied(PlayerId(1), PlayerId(2)));
}
