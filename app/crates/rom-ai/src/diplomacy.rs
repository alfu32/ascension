// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! A computer player's answers to requests to join its team (task 196).
//!
//! It accepts a request from a player it is not at war with, and declines one from a player
//! it is: war is a blow between the two of them, either way, within the last
//! `team.computer_peace_ticks` (5 minutes), as the world remembers it (`World::last_fight`).
//! The answers are ordinary orders, given at the next thought and paid from no budget.

use rom_sim::{ACCEPT_TEAM, Command, DECLINE_TEAM, EntityId, PlayerId, World};

/// The orders that answer every request to `me`'s team it has not answered yet.
pub(crate) fn answers(world: &World, me: PlayerId) -> Vec<Command> {
    let peace = world
        .rules()
        .constant("team.computer_peace_ticks")
        .unwrap_or(0)
        .max(0) as u64;
    world
        .team_requests_to(me)
        .into_iter()
        .map(|request| {
            let at_war = world
                .last_fight(me, request.player)
                .is_some_and(|tick| world.tick().saturating_sub(tick) < peace);
            Command {
                player: me,
                executor: EntityId(0),
                kind: if at_war { DECLINE_TEAM } else { ACCEPT_TEAM }.into(),
                subject: None,
                target_entity: None,
                target_pos: None,
                queue: false,
                text: Some(request.player.0.to_string()),
                facing: None,
            }
        })
        .collect()
}
