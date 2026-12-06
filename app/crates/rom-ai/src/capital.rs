// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The capital (task 221): a computer player moves its capital away when it is under siege and
//! a safer, large city of its own exists. Its home and defence follow the capital by
//! themselves: the view lists the capital first, and the home guard guards it.
//!
//! The rule: the capital is under siege when it is struck down (held at no hit points) or below
//! half its hit points. A city is safer when it is complete, at three quarters of its hit points
//! or more, and is large when it holds at least half as many own buildings as the capital
//! (`World::city_sizes`). The largest such city, then the oldest, gets the `move_capital` order,
//! if the simulation would take it now: one move under way at a time, none during the
//! cooldown after a move, and the price paid from the purse.

use crate::plan::Plan;
use rom_sim::MOVE_CAPITAL;

/// Moves the capital when the rule above says so.
pub(crate) fn command(plan: &mut Plan<'_>) {
    let world = plan.view.world;
    let me = plan.view.me;
    if world.capital_move(me).is_some() || world.tick() < world.capital_move_ready(me) {
        return;
    }
    let Some(capital) = world
        .capital(me)
        .and_then(|id| world.entity(id))
        .filter(|e| e.owner == me)
    else {
        return;
    };
    let besieged = capital.neutralised || capital.hp.saturating_mul(2) < capital.max_hp;
    if !besieged {
        return;
    }
    let sizes = world.city_sizes(me);
    let size = sizes.get(&capital.id).copied().unwrap_or(1);
    let refuge = sizes
        .iter()
        .filter(|(id, n)| **id != capital.id && n.saturating_mul(2) >= size)
        .filter(|(id, _)| {
            world.entity(**id).is_some_and(|e| {
                !e.neutralised && e.hp.saturating_mul(4) >= e.max_hp.saturating_mul(3)
            })
        })
        .max_by_key(|(id, n)| (**n, std::cmp::Reverse(**id)))
        .map(|(id, _)| *id);
    if let Some(city) = refuge
        && world.check_capital_move(me, city).is_ok()
    {
        plan.order(city, MOVE_CAPITAL, None, None, None);
    }
}
