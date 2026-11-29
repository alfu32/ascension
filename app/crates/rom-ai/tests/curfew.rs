// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 184: a computer player orders no attack while a curfew is in force, and goes back to
//! the attack once it ends. The scenario runs twice to the same hash.

mod common;

use rom_rules::{DefId, EntityClass, Rules};
use rom_sim::{Command, PlayerId, Pos, World};
use std::sync::Arc;

const ME: PlayerId = PlayerId(1);
const THEM: PlayerId = PlayerId(2);

/// The rules with the tougher computer seeing through the fog, so it knows the city at once.
fn seeing() -> Arc<Rules> {
    let mut rules = (*common::rules()).clone();
    rules.ai_difficulties.get_mut("tougher").unwrap().sees_all = true;
    Arc::new(rules)
}

/// A first-age armed unit type that fights for a living.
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

/// Ten units of a type for the first player in a block around `centre`.
fn spawn(world: &mut World, type_id: DefId, centre: Pos) {
    for n in 0..10 {
        let at = world.offset(centre, i64::from(n % 5) * 1200, i64::from(n / 5) * 1200);
        world.spawn(type_id, ME, at).unwrap();
    }
}

/// Whether an order would harm someone (or march to): the kinds the curfew holds back.
fn hostile(world: &World, command: &Command) -> bool {
    match command.kind.as_str() {
        "attack" => command
            .target_entity
            .and_then(|t| world.entity(t))
            .is_some_and(|t| t.owner != PlayerId(0)),
        "attack_ground" | "attack_move" | "patrol" => true,
        _ => false,
    }
}

/// Ten breakers and ten soldiers near the other player's city (as the military test that takes
/// it); the first brain plays, with the curfew on
/// for `curfew` ticks and then off for `after`. Returns the world and the hostile orders it
/// gave during the curfew and after it.
fn run(curfew: u64, after: u64) -> (World, usize, usize) {
    let rules = seeing();
    let players = [("balanced", "tougher"), ("balanced", "tougher")];
    let (mut world, mut brains) = common::plain(&rules, 3, &players);
    let city = world.cities(THEM)[0];
    let city_type = world.entity(city).unwrap().type_id;
    spawn(
        &mut world,
        breaker(&rules, city_type),
        Pos::flat(55_500, 52_500),
    );
    spawn(&mut world, soldier(&rules), Pos::flat(55_500, 57_500));
    world.record_accepted(true);
    world.set_curfew(true);
    let (mut during, mut later) = (0, 0);
    for tick in 0..curfew + after {
        if tick == curfew {
            world.set_curfew(false);
        }
        brains[0].step(&mut world);
        let hostile = world
            .take_accepted()
            .iter()
            .filter(|c| c.player == ME && hostile(&world, c))
            .count();
        if world.curfew() {
            during += hostile;
        } else {
            later += hostile;
        }
        world.step();
        if later > 0 {
            break;
        }
    }
    (world, during, later)
}

#[test]
fn a_computer_player_orders_no_attack_during_the_curfew() {
    let (world, during, later) = run(3_000, 12_000);
    assert_eq!(during, 0, "attacks ordered during the curfew");
    assert!(
        later > 0,
        "the computer player never attacked after the curfew"
    );
    let (again, _, _) = run(3_000, 12_000);
    assert_eq!(again.hash(), world.hash(), "run twice, the same");
}

#[test]
fn nothing_of_the_other_player_is_hurt_during_the_curfew() {
    let (world, during, _) = run(3_000, 0);
    assert_eq!(during, 0);
    let city = world.cities(THEM)[0];
    let city = world.entity(city).unwrap();
    assert_eq!(city.owner, THEM);
    assert_eq!(city.hp, city.max_hp, "the city was hurt during the curfew");
    assert!(
        world
            .entities()
            .filter(|e| e.owner == THEM || e.owner == ME)
            .all(|e| e.hp == e.max_hp || e.build_progress.is_some()),
        "someone was hurt during the curfew"
    );
}
