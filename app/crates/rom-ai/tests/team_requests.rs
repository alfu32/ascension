// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! A computer player answers requests to join its team (task 196): it accepts a player it has
//! not fought in the last five minutes and declines one it has; a teammate may still accept
//! the request it declined.

mod common;

use rom_ai::Brain;
use rom_sim::{Command, EntityId, PlayerId, REQUEST_TEAM, World};

fn request(player: PlayerId, team: u32) -> Command {
    Command {
        player,
        executor: EntityId(0),
        kind: REQUEST_TEAM.into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: Some(team.to_string()),
        facing: None,
    }
}

/// Lets the brain think and submits what it orders, until `done` holds or a minute passes.
fn think_until(world: &mut World, brain: &mut Brain, done: impl Fn(&World) -> bool) {
    for _ in 0..1200 {
        let tick = world.tick();
        for command in brain.think(world, tick) {
            let _ = world.submit(command);
        }
        if done(world) {
            return;
        }
        world.step();
    }
    panic!("the computer player did not answer");
}

#[test]
fn a_computer_accepts_a_player_at_peace_and_declines_one_at_war() {
    let rules = common::rules();
    let (mut world, mut brains) = common::start(
        &rules,
        11,
        &[
            ("balanced", "moderate"),
            ("balanced", "moderate"),
            ("balanced", "moderate"),
        ],
    );
    let (p1, p2, p3) = (PlayerId(1), PlayerId(2), PlayerId(3));
    // Player 3's soldier strikes player 2's: the two are at war.
    let spearman = rules.id_of("unit.spearman").unwrap();
    let city = world
        .entities()
        .find(|e| e.owner == p2 && world.rules().entity_types[&e.type_id].territory.is_some())
        .map(|e| e.pos)
        .unwrap();
    let victim = world
        .spawn(spearman, p2, world.offset(city, 3000, 3000))
        .unwrap();
    let striker = world
        .spawn(spearman, p3, world.offset(city, 4000, 3000))
        .unwrap();
    world
        .submit(Command {
            player: p3,
            executor: striker,
            kind: "attack".into(),
            subject: None,
            target_entity: Some(victim),
            target_pos: None,
            queue: false,
            text: None,
            facing: None,
        })
        .unwrap();
    for _ in 0..200 {
        world.step();
        if world.last_fight(p2, p3).is_some() {
            break;
        }
    }
    assert!(world.last_fight(p2, p3).is_some(), "a blow struck");
    assert!(world.last_fight(p1, p2).is_none());
    // Both ask to join player 2's team; player 2's brain answers.
    let team = world.team_of(p2).unwrap();
    world.submit(request(p1, team)).unwrap();
    world.submit(request(p3, team)).unwrap();
    let brain = &mut brains[1];
    assert_eq!(brain.player(), p2);
    think_until(&mut world, brain, |w| w.team_requests_to(p2).is_empty());
    assert_eq!(world.team_of(p1), Some(team), "at peace: accepted");
    assert_ne!(world.team_of(p3), Some(team), "at war: declined");
    // Player 1, a teammate now, may still accept the request player 2 declined.
    assert_eq!(world.team_requests_to(p1).len(), 1);
}
