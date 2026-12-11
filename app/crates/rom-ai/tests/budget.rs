// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The order budget (task 244): a marching army takes two thirds of the orders left, at least
//! one, but never more than are left. A slow mind whose army is on the march used to spend an
//! order it did not have every thought; its credit fell for as long as the march lasted and
//! nothing else it wished for, research included, was ordered until the debt was paid off.

mod common;

use rom_ai::{Brain, Phase, Role};
use rom_rules::{DefId, EntityClass, Rules};
use rom_sim::{PlayerId, Pos, World};
use std::sync::Arc;

const ME: PlayerId = PlayerId(1);
const THEM: PlayerId = PlayerId(2);
/// Orders a minute of the slow mind: a thought every five ticks earns an eighth of an order, so
/// most thoughts start with none left.
const SLOW_ORDERS: i64 = 30;

/// The rules with a slow-handed difficulty that sees through the fog.
fn slow_rules() -> Arc<Rules> {
    let mut rules = (*common::rules()).clone();
    let d = rules.ai_difficulties.get_mut("tougher").unwrap();
    d.sees_all = true;
    d.orders_per_minute = SLOW_ORDERS;
    Arc::new(rules)
}

/// An armed unit type of the first age that fights for a living.
fn soldier(rules: &Rules) -> DefId {
    rules
        .entity_types
        .values()
        .find(|t| {
            t.class == EntityClass::Unit
                && !t.weapons.is_empty()
                && t.harvester.is_empty()
                && t.builder.is_none()
                && t.container.is_none()
                && t.movement.is_some()
                && t.upgrades_from_id.is_none()
        })
        .unwrap()
        .id
}

/// The walking unit type that does most damage to a building of `target`.
fn breaker(rules: &Rules, target: DefId) -> DefId {
    let armour = &rules.entity_types[&target];
    rules
        .entity_types
        .values()
        .filter(|t| {
            t.class == EntityClass::Unit
                && !t.weapons.is_empty()
                && t.harvester.is_empty()
                && t.container.is_none()
                && t.movement.is_some()
        })
        .max_by_key(|t| {
            let damage: i64 = t
                .weapons
                .iter()
                .filter(|w| {
                    !w.orbit_only
                        && w.targets
                            .iter()
                            .any(|l| l.layer == rom_rules::Layer::Ground)
                })
                .map(|w| {
                    let pct = armour
                        .armor_class_id
                        .map_or(100, |a| rules.damage_pct(w.damage_class_id, a));
                    (w.damage * pct / 100 - armour.armor).max(1) * 100 / w.cooldown_ticks.max(1)
                })
                .sum();
            (damage, std::cmp::Reverse(t.id))
        })
        .unwrap()
        .id
}

fn techs(world: &World, player: PlayerId) -> usize {
    world
        .players()
        .find(|p| p.id == player)
        .map_or(0, |p| p.techs.len())
}

/// What one run saw: the lowest credit, the thoughts the army spent marching, the techs
/// researched while it marched, and the state at the end.
struct Run {
    lowest: i64,
    marching: u32,
    researched: usize,
    hash: u64,
    brain: Vec<u8>,
}

/// Player one's army of ten breakers and ten soldiers marches on player two's city; only
/// player one thinks.
fn play(seed: u64) -> Run {
    let rules = slow_rules();
    let players = [("balanced", "tougher"), ("balanced", "tougher")];
    let (mut world, mut brains) = common::plain(&rules, seed, &players);
    let city_type = world
        .entity(world.cities(THEM)[0])
        .expect("their city")
        .type_id;
    for (type_id, centre) in [
        (breaker(&rules, city_type), Pos::flat(55_500, 52_500)),
        (soldier(&rules), Pos::flat(55_500, 57_500)),
    ] {
        for n in 0..10 {
            let at = world.offset(centre, i64::from(n % 5) * 1200, i64::from(n / 5) * 1200);
            world.spawn(type_id, ME, at).unwrap();
        }
    }
    let brain: &mut Brain = &mut brains[0];
    let (mut lowest, mut marching, mut researched) = (brain.order_credit(), 0, 0);
    let mut known = techs(&world, ME);
    for _ in 0..12_000 {
        let thinks = brain.thinks_at(world.tick());
        brain.step(&mut world);
        if thinks {
            lowest = lowest.min(brain.order_credit());
            let now = techs(&world, ME);
            if brain
                .armies()
                .any(|(role, a)| role == Role::Attack && a.phase == Phase::Advance)
            {
                marching += 1;
                researched += now.saturating_sub(known);
            }
            known = now;
        }
        world.step();
    }
    Run {
        lowest,
        marching,
        researched,
        hash: world.hash(),
        brain: brain.save().data,
    }
}

#[test]
fn a_marching_army_leaves_the_credit_whole_and_research_goes_on() {
    let first = play(5);
    assert!(
        first.marching > 200,
        "the army marched in only {} thoughts",
        first.marching
    );
    assert!(
        first.lowest >= 0,
        "the order credit fell to {}",
        first.lowest
    );
    // In debt the brain researched one technology in the march's last thoughts; within its
    // budget, three along the way.
    assert!(
        first.researched >= 2,
        "{} technologies researched while the army marched ({} thoughts)",
        first.researched,
        first.marching
    );
    let second = play(5);
    assert_eq!(
        first.hash, second.hash,
        "the world differs between two runs"
    );
    assert_eq!(
        first.brain, second.brain,
        "the brain differs between two runs"
    );
}
