// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Stellarators for a material computer player (task 236, `docs/ascended-play.md` sections 4
//! and 5). It dials only addresses in its book (the ones it found, or every one with the
//! Stellarator Survey) and never guesses one: a link is opened when a stellarator near its
//! army leads to stellarators beside the target and only there, and the way through is much
//! shorter than the ground, or than space.
//!
//! - **Invasion.** The enemy world the invasion manager would invade (`invasion::choose`): the
//!   gathered main army at home, if it is enough for that world, goes through a stellarator of
//!   its home that leads to that world, instead of waiting for transports.
//! - **The long way on the ground.** The main army on its way to a target on its own planet:
//!   the members for which the stellarator near them and the one near the target save a third
//!   of the way go through.
//!
//! The dialing stellarator is the player's own until its link closes; units walking to it are
//! left to it by the other managers.

use crate::{
    Weights,
    army::{MIN_WAVE, fighters},
    fleet, invasion,
    memory::{Memory, Phase, Role},
    plan::Plan,
    view::{View, far},
};
use rom_sim::{DIAL_STELLARATOR, Entity, EntityId, GO_THROUGH, Pos, RingLink, StellaratorAddress};
use std::collections::BTreeMap;

/// A target at least this far by the ground is worth a stellarator, milli-tiles.
const LONG_WAY: u64 = 40_000;

/// A stellarator in the world.
struct Ring {
    id: EntityId,
    pos: Pos,
    system: u32,
    link: Option<RingLink>,
}

/// The stellarators and the addresses the player knows, by star system.
struct Rings {
    list: Vec<Ring>,
    book: BTreeMap<u32, StellaratorAddress>,
}

/// The way through a stellarator to a place.
struct Route {
    /// The stellarator to go through.
    ring: EntityId,
    /// The address to dial, when it is idle; `None` while its own link stands.
    dial: Option<StellaratorAddress>,
    /// The farthest from the place a traveller may come out.
    exit: Pos,
}

/// The star system a body belongs to; 0 in a world of one surface.
fn system_of(view: &View<'_>, body: rom_sim::BodyId) -> u32 {
    view.world.body(body).map_or(0, |b| b.system)
}

impl Rings {
    fn new(view: &View<'_>) -> Self {
        let world = view.world;
        let list = world
            .stellarators()
            .filter_map(|(id, _)| {
                let e = world.entity(id)?;
                Some(Ring {
                    id,
                    pos: e.pos,
                    system: system_of(view, e.pos.body),
                    link: world.stellarator_link(id),
                })
            })
            .collect();
        let book = world
            .stellarator_book(view.me)
            .into_iter()
            .map(|(address, system)| (system, address))
            .collect();
        Self { list, book }
    }

    /// Where a traveller through `ring` to the address of `system` may come out, the farthest
    /// from `to`: every other stellarator of that system must stand on `to`'s body (any of them
    /// may answer), and one must be idle unless the link already dials.
    fn exit(
        &self,
        view: &View<'_>,
        ring: EntityId,
        system: u32,
        to: Pos,
        dialing: bool,
    ) -> Option<Pos> {
        let answering: Vec<&Ring> = self
            .list
            .iter()
            .filter(|o| o.id != ring && o.system == system)
            .collect();
        if answering.iter().any(|o| o.pos.body != to.body)
            || (!dialing && answering.iter().all(|o| o.link.is_some()))
        {
            return None;
        }
        answering
            .iter()
            .map(|o| o.pos)
            .max_by_key(|p| (far(view.world, *p, to), p.face, p.x, p.y))
    }

    /// The best way through a stellarator on `from`'s body to `to`: one that is idle, or dials
    /// for the player the address of `to`'s system, whose far end stands on `to`'s body; the
    /// shortest walk to it plus from the far end to `to`, the lower id on a tie. Returns it with
    /// that length.
    fn route(&self, view: &View<'_>, from: Pos, to: Pos) -> Option<(u64, Route)> {
        let system = system_of(view, to.body);
        let address = self.book.get(&system).copied()?;
        let mut best: Option<(u64, Route)> = None;
        for ring in self.list.iter().filter(|r| r.pos.body == from.body) {
            let (exit, dial) = match ring.link {
                None => match self.exit(view, ring.id, system, to, false) {
                    Some(exit) => (exit, Some(address)),
                    None => continue,
                },
                Some(link)
                    if link.dialing
                        && link.link.player == view.me
                        && link.link.address == address =>
                {
                    let exit = match link.peer {
                        Some(peer) => self
                            .list
                            .iter()
                            .find(|o| o.id == peer)
                            .map(|o| o.pos)
                            .filter(|p| p.body == to.body),
                        None => self.exit(view, ring.id, system, to, true),
                    };
                    match exit {
                        Some(exit) => (exit, None),
                        None => continue,
                    }
                }
                _ => continue,
            };
            let length = far(view.world, from, ring.pos).saturating_add(far(view.world, exit, to));
            if best
                .as_ref()
                .is_none_or(|(l, r)| (length, ring.id) < (*l, r.ring))
            {
                best = Some((
                    length,
                    Route {
                        ring: ring.id,
                        dial,
                        exit,
                    },
                ));
            }
        }
        best
    }
}

/// Uses the stellarators for one thought (see the module): units already walking to one are
/// left to it, then the invasion and the main army are weighed. Nothing happens in a world
/// without a stellarator.
pub(crate) fn command(plan: &mut Plan<'_>, memory: &mut Memory, weights: &Weights) {
    let world = plan.view.world;
    if world.stellarators().next().is_none() {
        return;
    }
    let going: Vec<EntityId> = plan
        .view
        .own
        .iter()
        .filter(|e| e.orders().front().is_some_and(|o| o.kind == GO_THROUGH))
        .map(|e| e.id)
        .collect();
    plan.view.busy.extend(going);
    let rings = Rings::new(&plan.view);
    invade(plan, memory, weights, &rings);
    shortcut(plan, memory, &rings);
}

/// Readies the route's stellarator: dials it when it is idle. False when the order is not given.
fn go(plan: &mut Plan<'_>, route: &Route) -> bool {
    match route.dial {
        Some(address) => plan.order_text(route.ring, DIAL_STELLARATOR, address.to_string()),
        None => true,
    }
}

/// The gathered main army at home that may go through a stellarator, in id order.
fn walkers<'a>(view: &View<'a>, memory: &Memory, home: rom_sim::BodyId) -> Vec<&'a Entity> {
    let Some(army) = memory
        .armies
        .get(&Role::Attack)
        .filter(|a| a.phase == Phase::Gather)
    else {
        return Vec::new();
    };
    fighters(view)
        .into_iter()
        .filter(|e| {
            army.members.contains(&e.id.0)
                && e.pos.body == home
                && !view.busy.contains(&e.id)
                && view.world.orbit(e.id).is_none()
                && !e.orders().front().is_some_and(|o| o.kind == "enter")
        })
        .collect()
}

/// The invasion through a stellarator: the world the invasion manager would invade, reached by
/// a stellarator of home, with the gathered main army enough for it.
fn invade(plan: &mut Plan<'_>, memory: &mut Memory, weights: &Weights, rings: &Rings) {
    let view = &plan.view;
    let Some(home) = fleet::home(view) else {
        return;
    };
    let Some(target) = invasion::choose(view, memory) else {
        return;
    };
    let Some(from) = memory
        .rally
        .filter(|r| r.body == home)
        .or_else(|| view.cities.first().map(|c| c.pos))
    else {
        return;
    };
    let Some((_, route)) = rings.route(view, from, target.at) else {
        return;
    };
    let wave = walkers(view, memory, home);
    if !invasion::enough(view, memory, weights, &target, &wave) || !go(plan, &route) {
        return;
    }
    let ring = route.ring;
    invasion::send(plan, memory, &wave, &target, |plan, id| {
        plan.order(id, GO_THROUGH, None, Some(ring), None)
    });
}

/// The main army on its way across its own planet: the members whose way through a
/// stellarator is a third shorter than the ground, and at least `LONG_WAY` long by the ground,
/// go through, once they are enough.
fn shortcut(plan: &mut Plan<'_>, memory: &Memory, rings: &Rings) {
    let view = &plan.view;
    let Some(army) = memory
        .armies
        .get(&Role::Attack)
        .filter(|a| a.phase == Phase::Advance)
    else {
        return;
    };
    let Some(goal) = army.goal else {
        return;
    };
    let members: Vec<&Entity> = fighters(view)
        .into_iter()
        .filter(|e| {
            army.members.contains(&e.id.0)
                && e.pos.body == goal.body
                && !view.busy.contains(&e.id)
                && far(view.world, e.pos, goal) >= LONG_WAY
        })
        .collect();
    // The way is weighed from the member farthest behind.
    let Some(rear) = members
        .iter()
        .max_by_key(|e| (far(view.world, e.pos, goal), std::cmp::Reverse(e.id)))
    else {
        return;
    };
    let Some((_, route)) = rings.route(view, rear.pos, goal) else {
        return;
    };
    let Some(ring) = view.world.entity(route.ring).map(|r| r.pos) else {
        return;
    };
    let beyond = far(view.world, route.exit, goal);
    let through: Vec<EntityId> = members
        .iter()
        .filter(|e| {
            let by_ring = far(view.world, e.pos, ring).saturating_add(beyond);
            by_ring.saturating_mul(3) < far(view.world, e.pos, goal).saturating_mul(2)
        })
        .map(|e| e.id)
        .collect();
    if through.len() < MIN_WAVE / 2 || !go(plan, &route) {
        return;
    }
    for id in through {
        if !plan.order(id, GO_THROUGH, None, Some(route.ring), None) {
            break;
        }
    }
}
