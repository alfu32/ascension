// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Switching teams during a match (task 196): a request, its acceptance or refusal and its
//! expiry; leaving a team and the grace time before former teammates fight; the setup option
//! that forbids it all; the same hash on a second run and after a snapshot.

use crate::{ACCEPT_TEAM, DECLINE_TEAM, LEAVE_TEAM, REQUEST_TEAM};
use crate::{Command, EntityId, MapGrid, Player, PlayerId, Pos, SimError, World};
use rom_rules::{Rules, build_rules_db};
use std::{collections::BTreeMap, sync::Arc};

const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);
const P4: PlayerId = PlayerId(4);
const P6: PlayerId = PlayerId(6);

fn rules(sql: &str) -> Arc<Rules> {
    let db = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    db.execute_batch(sql).unwrap();
    Arc::new(Rules::load(&db).unwrap())
}

/// A 96×96 plain with the neutral player and `players` players, each on its own team;
/// `teams` then puts players in the teams a setup chose.
fn world_of(sql: &str, players: u32, teams: &[(PlayerId, u32)]) -> World {
    let rules = rules(sql);
    let list = (0..=players)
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
        list,
    )
    .unwrap()
    .with_elimination(crate::Elimination::Capital)
    .unwrap();
    for (player, team) in teams {
        w.set_team_for_setup(*player, *team).unwrap();
    }
    w
}

/// Players one and two in team 1, three and four in team 2.
fn two_against_two(sql: &str) -> World {
    world_of(sql, 4, &[(P1, 1), (P2, 1), (P3, 2), (P4, 2)])
}

fn order(player: PlayerId, kind: &str, text: Option<String>) -> Command {
    Command {
        player,
        executor: EntityId(0),
        kind: kind.into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text,
        facing: None,
    }
}

fn request(player: PlayerId, team: u32) -> Command {
    order(player, REQUEST_TEAM, Some(team.to_string()))
}

fn accept(member: PlayerId, asker: PlayerId) -> Command {
    order(member, ACCEPT_TEAM, Some(asker.0.to_string()))
}

fn decline(member: PlayerId, asker: PlayerId) -> Command {
    order(member, DECLINE_TEAM, Some(asker.0.to_string()))
}

fn leave(player: PlayerId) -> Command {
    order(player, LEAVE_TEAM, None)
}

fn ticks(w: &mut World, n: u64) {
    for _ in 0..n {
        w.step();
    }
}

fn soldier(w: &mut World, owner: PlayerId, pos: Pos) -> EntityId {
    let id = w
        .place_for_setup(w.rules.id_of("unit.spearman").unwrap(), owner, pos)
        .unwrap();
    let stance = w
        .rules
        .stances
        .values()
        .find(|s| s.behavior == "aggressive")
        .unwrap()
        .id;
    w.set_stance(owner, id, stance).unwrap();
    id
}

fn hp(w: &World, id: EntityId) -> i64 {
    w.entity(id).map_or(0, |e| e.hp)
}

#[test]
fn a_request_shows_to_the_team_and_the_first_to_accept_brings_the_player_in() {
    let mut w = two_against_two("");
    let before = w.hash();
    assert_eq!(w.team_grace_ticks(), 1200, "60 s, from the rules data");
    assert_eq!(w.team_request_ticks(), 2400, "2 min, from the rules data");
    // Not its own team, not the neutral player's, not a team nobody is in.
    assert_eq!(w.submit(request(P1, 1)), Err(SimError::AlreadyInTeam));
    assert_eq!(w.submit(request(P1, 0)), Err(SimError::NoSuchTeam));
    assert_eq!(w.submit(request(P1, 9)), Err(SimError::NoSuchTeam));
    assert_eq!(
        w.submit(order(P1, REQUEST_TEAM, None)),
        Err(SimError::WrongTargetShape)
    );
    assert_eq!(w.hash(), before, "a refused order changes nothing");
    w.submit(request(P1, 2)).unwrap();
    assert_ne!(w.hash(), before, "a standing request is state");
    assert_eq!(w.team_request_of(P1).map(|r| r.team), Some(2));
    // It shows to both members of team 2, not to P1's teammate.
    assert_eq!(w.team_requests_to(P3).len(), 1);
    assert_eq!(w.team_requests_to(P4).len(), 1);
    assert!(w.team_requests_to(P2).is_empty());
    // Only a member of the team asked answers it.
    assert_eq!(w.submit(accept(P2, P1)), Err(SimError::NoTeamRequest));
    ticks(&mut w, 5);
    w.submit(accept(P3, P1)).unwrap();
    assert_eq!(w.team_of(P1), Some(2));
    assert!(w.allied(P1, P3) && w.allied(P1, P4));
    assert!(!w.may_harm(P1, P3));
    // The first acceptance did it: the request is gone, a second one is refused.
    assert!(w.team_request_of(P1).is_none());
    assert_eq!(w.submit(accept(P4, P1)), Err(SimError::NoTeamRequest));
    // The former teammate is no ally, but no enemy either while the grace time runs.
    assert!(!w.allied(P1, P2));
    assert!(!w.enemies(P1, P2) && !w.may_harm(P2, P1));
    assert_eq!(w.grace_until(P1, P2), Some(5 + 1200));
    ticks(&mut w, 1199);
    assert!(!w.enemies(P1, P2));
    ticks(&mut w, 1);
    assert!(w.enemies(P1, P2) && w.may_harm(P2, P1));
    assert_eq!(w.grace_until(P1, P2), None);
}

#[test]
fn a_request_expires_and_one_declined_by_every_member_is_gone() {
    let mut w = two_against_two("");
    w.submit(request(P1, 2)).unwrap();
    ticks(&mut w, 2399);
    assert!(w.team_request_of(P1).is_some(), "two minutes less a tick");
    ticks(&mut w, 1);
    assert!(w.team_request_of(P1).is_none(), "expired after two minutes");
    assert!(w.team_requests_to(P3).is_empty());
    assert_eq!(w.submit(accept(P3, P1)), Err(SimError::NoTeamRequest));
    // A new request; one member declines, the other may still accept.
    w.submit(request(P1, 2)).unwrap();
    w.submit(decline(P3, P1)).unwrap();
    assert!(w.team_requests_to(P3).is_empty(), "answered");
    assert_eq!(w.team_requests_to(P4).len(), 1);
    assert_eq!(w.submit(accept(P3, P1)), Err(SimError::NoTeamRequest));
    w.submit(decline(P4, P1)).unwrap();
    assert!(w.team_request_of(P1).is_none(), "every member declined");
    // Nothing is left behind.
    assert!(w.raw_team_requests().next().is_none());
}

#[test]
fn a_player_who_leaves_is_alone_and_fights_its_old_team_after_the_grace_time() {
    let mut w = world_of(
        "UPDATE et_weapon SET range_max=5000;",
        4,
        &[(P1, 1), (P2, 1)],
    );
    let a = soldier(&mut w, P1, Pos::flat(20_000, 20_000));
    let b = soldier(&mut w, P2, Pos::flat(21_500, 20_000));
    let full = [hp(&w, a), hp(&w, b)];
    assert_eq!(w.submit(leave(P3)), Err(SimError::TeamOfOne));
    w.submit(leave(P2)).unwrap();
    // A team of one, as at setup: MAX_TEAMS + its id.
    assert_eq!(w.team_of(P2), Some(crate::MAX_TEAMS + 2));
    assert!(!w.can_leave_team(P1), "P1 is alone now too");
    ticks(&mut w, 1199);
    assert_eq!(
        [hp(&w, a), hp(&w, b)],
        full,
        "no blow during the grace time"
    );
    assert_eq!(w.last_fight(P1, P2), None);
    ticks(&mut w, 200);
    assert!(
        hp(&w, a) < full[0] || hp(&w, b) < full[1],
        "enemies after the grace time"
    );
    let fought = w.last_fight(P2, P1).expect("a fight remembered");
    assert!(fought > 1200 && fought <= w.tick());
}

#[test]
fn joining_stops_an_attack_in_progress() {
    let mut w = world_of("UPDATE et_weapon SET range_max=5000;", 2, &[]);
    let a = soldier(&mut w, P1, Pos::flat(20_000, 20_000));
    let b = soldier(&mut w, P2, Pos::flat(21_500, 20_000));
    ticks(&mut w, 40);
    let hurt = [hp(&w, a), hp(&w, b)];
    assert!(hurt[0] > 0 && hurt[1] > 0);
    assert!(w.last_fight(P1, P2).is_some());
    w.submit(request(P1, 2)).unwrap();
    w.submit(accept(P2, P1)).unwrap();
    assert_eq!(w.team_of(P1), Some(2));
    ticks(&mut w, 300);
    // At most the shots already in flight landed; nothing after.
    let settled = [hp(&w, a), hp(&w, b)];
    ticks(&mut w, 300);
    assert_eq!([hp(&w, a), hp(&w, b)], settled, "teammates no longer fight");
    assert!(
        w.entity(a)
            .unwrap()
            .orders
            .iter()
            .all(|o| o.kind != "attack")
    );
}

#[test]
fn the_team_of_one_avoids_a_number_in_use() {
    // Nobody chose a team: each player is its own id. P2 joins P1 and then leaves: MAX_TEAMS + 2
    // is P6's own team, so it gets the first number above every team in use.
    let mut w = world_of("", 6, &[]);
    w.submit(request(P2, 1)).unwrap();
    w.submit(accept(PlayerId(1), P2)).unwrap();
    assert_eq!(w.team_of(P2), Some(1));
    assert_eq!(w.team_of(P6), Some(crate::MAX_TEAMS + 2));
    w.submit(leave(P2)).unwrap();
    assert_eq!(w.team_of(P2), Some(7));
    assert!(w.enemies(P2, P6));
}

#[test]
fn the_setup_can_forbid_switching() {
    let mut w = two_against_two("");
    w.set_fixed_teams(true).unwrap();
    assert!(!w.team_switching());
    let before = w.hash();
    assert_ne!(before, two_against_two("").hash(), "the option is state");
    for command in [request(P1, 2), leave(P1), accept(P3, P1), decline(P3, P1)] {
        assert_eq!(w.submit(command), Err(SimError::TeamsFixed));
    }
    assert_eq!(w.hash(), before);
    // Only before the first tick.
    w.step();
    assert_eq!(w.set_fixed_teams(false), Err(SimError::InvalidOptions));
    // The neutral player gives none of these orders.
    let mut w = two_against_two("");
    assert_eq!(
        w.submit(request(PlayerId(0), 1)),
        Err(SimError::InvalidPlayer)
    );
}

/// The same orders at the same ticks give the same world, and a snapshot taken while a
/// request stands and a grace time runs carries both.
#[test]
fn switching_is_deterministic_and_survives_a_snapshot() {
    let run = |snapshot_at: Option<u64>| {
        let mut w = two_against_two("UPDATE et_weapon SET range_max=5000;");
        soldier(&mut w, P1, Pos::flat(20_000, 20_000));
        soldier(&mut w, P2, Pos::flat(21_500, 20_000));
        soldier(&mut w, P3, Pos::flat(40_000, 20_000));
        let mut hashes = Vec::new();
        for tick in 0..1600u64 {
            match tick {
                10 => {
                    w.submit(request(P2, 2)).unwrap();
                }
                40 => {
                    w.submit(accept(P4, P2)).unwrap();
                }
                50 => {
                    w.submit(request(P1, 2)).unwrap();
                }
                _ => {}
            }
            if snapshot_at == Some(tick) {
                let rules = w.rules.clone();
                let before = w.hash();
                w = World::restore(rules, w.snapshot()).unwrap();
                assert_eq!(w.hash(), before, "restored at tick {tick}");
            }
            w.step();
            hashes.push(w.hash());
        }
        hashes
    };
    let once = run(None);
    assert_eq!(once, run(None));
    assert_eq!(once, run(Some(60)), "a snapshot while both stand");
}
