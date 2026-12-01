// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 193: computer-assisted civilian and defense affairs for a person's seat. With civilian
//! affairs on, a seat nobody plays grows its economy and buildings and its orders replay to the
//! same world; with defense on, intruders in the territory are answered and nobody is sent out
//! of it; what the person just ordered or keeps in a control group is left alone; spending stops
//! at the reserve; switching off stops the orders on the next tick.
#![cfg(feature = "assist")]

mod common;

use rom_ai::{Assistant, Duties};
use rom_rules::{DefId, EntityClass, Rules};
use rom_sim::{Command, EntityId, PlayerId, Pos, World};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const ME: PlayerId = PlayerId(1);
const THEM: PlayerId = PlayerId(2);
const MINUTE: u64 = 1200;

const CIVILIAN: Duties = Duties {
    civilian: true,
    research: false,
    cities: false,
    defense: false,
};
const DEFENSE: Duties = Duties {
    civilian: false,
    research: false,
    cities: false,
    defense: true,
};

fn assistant(rules: &Arc<Rules>, duties: Duties) -> Assistant {
    let mut helper = Assistant::new(Arc::clone(rules), ME, "balanced", "moderate", 7).unwrap();
    helper.set_duties(duties);
    helper
}

/// One tick: the assistant thinks and its orders are given, then the world steps. Returns the
/// orders the world took.
fn turn(world: &mut World, helper: &mut Assistant, reserved: &BTreeSet<EntityId>) -> Vec<Command> {
    let tick = world.tick();
    let mut taken = Vec::new();
    for command in helper.think(world, tick, reserved) {
        match world.submit(command.clone()) {
            Ok(_) => {
                helper.accepted();
                taken.push(command);
            }
            Err(error) => helper.rejected(&command, &error, tick),
        }
    }
    world.step();
    taken
}

fn buildings(world: &World, player: PlayerId) -> usize {
    world
        .entities()
        .filter(|e| {
            e.owner == player
                && world.rules().entity_types[&e.type_id].class == EntityClass::Building
        })
        .count()
}

fn units(world: &World, player: PlayerId) -> usize {
    world
        .entities()
        .filter(|e| {
            e.owner == player && world.rules().entity_types[&e.type_id].class == EntityClass::Unit
        })
        .count()
}

/// Plays `ticks` with `duties` on; returns the world, the journal (orders by tick) and the
/// assistant.
fn civilian_match(ticks: u64, duties: Duties) -> (World, BTreeMap<u64, Vec<Command>>, Assistant) {
    let rules = common::rules();
    let (mut world, _) = common::start(&rules, 11, &[("balanced", "moderate")]);
    let mut helper = assistant(&rules, duties);
    let mut journal: BTreeMap<u64, Vec<Command>> = BTreeMap::new();
    for _ in 0..ticks {
        let tick = world.tick();
        let taken = turn(&mut world, &mut helper, &BTreeSet::new());
        if !taken.is_empty() {
            journal.insert(tick, taken);
        }
    }
    (world, journal, helper)
}

/// The journal alone, replayed on a fresh world, ends in the same hash.
fn replays(world: &World, journal: &BTreeMap<u64, Vec<Command>>, ticks: u64) {
    let rules = common::rules();
    let (mut replay, _) = common::start(&rules, 11, &[("balanced", "moderate")]);
    for tick in 0..ticks {
        for command in journal.get(&tick).into_iter().flatten() {
            replay.submit(command.clone()).expect("journalled order");
        }
        replay.step();
    }
    assert_eq!(replay.hash(), world.hash(), "the replay differs");
}

fn techs(world: &World) -> usize {
    world.players().find(|p| p.id == ME).unwrap().techs.len()
}

/// Income of a resource, gathered and delivered by traders, per period.
fn income(world: &World, key: &str) -> i64 {
    let resource = world.rules().id_of(key).unwrap();
    let income = world.income(ME, resource);
    income.effective + income.trade
}

#[test]
fn civilian_affairs_grow_a_seat_and_replay_from_the_journal() {
    let rules = common::rules();
    let (start, _) = common::start(&rules, 11, &[("balanced", "moderate")]);
    let (built, workers) = (buildings(&start, ME), units(&start, ME));
    let ticks = 8 * MINUTE;
    let (world, journal, _) = civilian_match(ticks, CIVILIAN);
    let orders: Vec<&Command> = journal.values().flatten().collect();
    assert!(!orders.is_empty(), "the assistant gave no order");
    eprintln!(
        "{} orders; buildings {built} → {}, units {workers} → {}",
        orders.len(),
        buildings(&world, ME),
        units(&world, ME)
    );
    assert!(
        buildings(&world, ME) >= built + 4,
        "buildings {built} → {}",
        buildings(&world, ME)
    );
    assert!(
        units(&world, ME) >= workers + 4,
        "units {workers} → {}",
        units(&world, ME)
    );
    // Nothing military and no research with only civilian affairs on.
    for command in &orders {
        assert_ne!(command.kind, "research", "{command:?}");
        assert!(
            !matches!(
                command.kind.as_str(),
                "attack" | "attack_move" | "disband" | "raze"
            ),
            "{command:?}"
        );
    }
    // The same match again, and the journal alone replayed on a fresh world, end alike.
    let (twin, twin_journal, _) = civilian_match(ticks, CIVILIAN);
    assert_eq!(world.hash(), twin.hash(), "two runs differ");
    assert_eq!(journal, twin_journal);
    replays(&world, &journal, ticks);
}

/// With research ticked the assistant researches the way to the next age and advances when
/// it can pay. One town's five farms limit its food, and wealth comes only from routes between
/// cities (the market is the person's): without new cities it says it wants one.
#[test]
fn research_advances_the_age_and_a_town_without_room_wants_a_city() {
    let ticks = 14 * MINUTE;
    let duties = Duties {
        research: true,
        ..CIVILIAN
    };
    let (world, journal, helper) = civilian_match(ticks, duties);
    assert!(techs(&world) >= 5, "{} technologies", techs(&world));
    assert!(common::age_ordinal(&world, ME) >= 1, "no new age");
    assert!(income(&world, "res.knowledge") > 0, "no knowledge income");
    assert!(helper.wants_city(), "the stuck town did not ask for a city");
    assert_eq!(world.cities(ME).len(), 1, "a city it was not allowed");
    replays(&world, &journal, ticks);
}

/// With new cities allowed it founds a second one and trains traders for the route between
/// them: wealth comes in.
#[test]
fn new_cities_bring_trade_and_wealth() {
    let ticks = 14 * MINUTE;
    let duties = Duties {
        research: true,
        cities: true,
        ..CIVILIAN
    };
    let (world, journal, helper) = civilian_match(ticks, duties);
    assert!(world.cities(ME).len() >= 2, "no second city");
    assert!(income(&world, "res.wealth") > 0, "no wealth income");
    assert!(techs(&world) >= 5, "{} technologies", techs(&world));
    assert!(!helper.wants_city());
    replays(&world, &journal, ticks);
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

fn spawn(world: &mut World, player: PlayerId, type_id: DefId, count: i32, centre: Pos) {
    for n in 0..count {
        let at = world.offset(centre, i64::from(n % 5) * 1200, i64::from(n / 5) * 1200);
        world.spawn(type_id, player, at).unwrap();
    }
}

/// Whether a place is the player's: its territory or near its city.
fn home(world: &World, player: PlayerId, pos: Pos) -> bool {
    let city = world.entity(world.cities(player)[0]).unwrap().pos;
    world.territory_owner_on_body(
        pos.body,
        pos.face,
        pos.x.div_euclid(1000),
        pos.y.div_euclid(1000),
    ) == Some(player)
        || world.distance(city, pos).is_some_and(|d| d <= 16_000)
}

#[test]
fn defense_answers_intruders_and_stays_in_the_territory() {
    let rules = common::rules();
    let players = [("balanced", "moderate"), ("balanced", "moderate")];
    let run = || {
        let (mut world, _) = common::plain(&rules, 3, &players);
        let unit = soldier(&rules);
        spawn(&mut world, ME, unit, 8, Pos::flat(55_500, 52_500));
        // Enemy soldiers at their own city, outside the territory: never attacked.
        spawn(&mut world, THEM, unit, 3, Pos::flat(78_500, 76_500));
        let mut helper = assistant(&rules, DEFENSE);
        let mut given = Vec::new();
        for _ in 0..400 {
            given.extend(turn(&mut world, &mut helper, &BTreeSet::new()));
        }
        assert!(
            !given
                .iter()
                .any(|c| matches!(c.kind.as_str(), "attack" | "attack_move")),
            "an attack with no intruder: {given:?}"
        );
        // Enemy soldiers walk into the city's borders.
        spawn(&mut world, THEM, unit, 4, Pos::flat(44_500, 40_500));
        let intruders = |world: &World| {
            world
                .entities()
                .filter(|e| e.owner == THEM && e.type_id == unit && home(world, ME, e.pos))
                .count()
        };
        let before = intruders(&world);
        let mut strays = 0;
        for tick in 0..2400 {
            given.extend(turn(&mut world, &mut helper, &BTreeSet::new()));
            if tick % 40 == 0 {
                strays = strays.max(
                    world
                        .entities()
                        .filter(|e| e.owner == ME && e.type_id == unit)
                        .filter(|e| !home(&world, ME, e.pos))
                        .count(),
                );
            }
        }
        let answers: Vec<&Command> = given.iter().filter(|c| c.kind == "attack_move").collect();
        assert!(!answers.is_empty(), "the intruders were not answered");
        for command in &given {
            if let Some(at) = command.target_pos {
                assert!(
                    home(&world, ME, at),
                    "sent out of the territory: {command:?}"
                );
            }
        }
        assert_eq!(strays, 0, "own soldiers stood outside the territory");
        let after = intruders(&world);
        assert!(after < before, "no intruder fell: {before} → {after}");
        // The enemies at home were left alone.
        let away = world
            .entities()
            .filter(|e| e.owner == THEM && e.type_id == unit && !home(&world, ME, e.pos))
            .count();
        assert_eq!(away, 3, "enemies outside the territory were attacked");
        (world.hash(), given.len())
    };
    assert_eq!(run(), run());
}

#[test]
fn what_the_person_ordered_or_grouped_is_left_alone() {
    let rules = common::rules();
    let (mut world, _) = common::start(&rules, 11, &[("balanced", "moderate")]);
    let mut builders: Vec<EntityId> = world
        .entities()
        .filter(|e| e.owner == ME && world.rules().entity_types[&e.type_id].builder.is_some())
        .map(|e| e.id)
        .collect();
    builders.sort();
    let ordered = builders[0];
    let grouped: BTreeSet<EntityId> = [builders[1]].into();
    let mut helper = assistant(&rules, CIVILIAN);
    // The person sends a worker for a walk; the assistant hears of it.
    let walk = Command {
        player: ME,
        executor: ordered,
        kind: "move".into(),
        subject: None,
        target_entity: None,
        target_pos: Some(world.entity(ordered).unwrap().pos),
        queue: false,
        text: None,
        facing: None,
    };
    world.submit(walk.clone()).unwrap();
    helper.heard(&walk, world.tick());
    let mut given = Vec::new();
    for _ in 0..MINUTE - 20 {
        given.extend(turn(&mut world, &mut helper, &grouped));
    }
    assert!(!given.is_empty());
    assert!(
        !given.iter().any(|c| c.executor == ordered),
        "the worker the person ordered was taken"
    );
    // After a minute it may be given work again; the grouped one never.
    let tick = world.tick();
    assert!(helper.hands_off(tick, &grouped).contains(&ordered));
    for _ in 0..40 {
        given.extend(turn(&mut world, &mut helper, &grouped));
    }
    let hands_off = helper.hands_off(world.tick(), &grouped);
    assert!(
        !hands_off.contains(&ordered),
        "left alone for more than a minute"
    );
    assert!(hands_off.contains(&builders[1]));
    for _ in 0..2 * MINUTE {
        given.extend(turn(&mut world, &mut helper, &grouped));
    }
    assert!(
        !given.iter().any(|c| grouped.contains(&c.executor)),
        "a worker of a control group was taken"
    );
}

#[test]
fn spending_stops_at_the_reserve() {
    let rules = common::rules();
    let stock = |world: &World| -> BTreeMap<DefId, i64> {
        world
            .players()
            .find(|p| p.id == ME)
            .unwrap()
            .resources
            .clone()
    };
    // Each order is paid when it is given: what the assistant pays never takes a resource
    // below the reserve.
    let (mut world, _) = common::start(&rules, 11, &[("balanced", "moderate")]);
    let mut helper = assistant(&rules, CIVILIAN);
    helper.set_reserve(300);
    let mut paid = 0;
    for _ in 0..4 * MINUTE {
        let tick = world.tick();
        for command in helper.think(&world, tick, &BTreeSet::new()) {
            let before = stock(&world);
            if world.submit(command.clone()).is_ok() {
                for (resource, amount) in stock(&world) {
                    let was = before.get(&resource).copied().unwrap_or(0);
                    if amount < was {
                        paid += 1;
                        assert!(amount >= 300, "{command:?} left {amount} of {resource:?}");
                    }
                }
            }
        }
        world.step();
    }
    assert!(paid > 0, "nothing was bought above the reserve");
    // With everything in reserve, nothing is bought.
    let (mut world, _) = common::start(&rules, 11, &[("balanced", "moderate")]);
    helper = assistant(&rules, CIVILIAN);
    helper.set_reserve(1_000_000);
    let mut given = Vec::new();
    for _ in 0..2 * MINUTE {
        given.extend(turn(&mut world, &mut helper, &BTreeSet::new()));
    }
    let spent: Vec<&Command> = given
        .iter()
        .filter(|c| matches!(c.kind.as_str(), "construct" | "train" | "research"))
        .collect();
    assert!(spent.is_empty(), "it spent the reserve: {spent:?}");
}

#[test]
fn switching_off_stops_the_orders_on_the_next_tick() {
    let rules = common::rules();
    let (mut world, _) = common::start(&rules, 11, &[("balanced", "moderate")]);
    let mut helper = assistant(&rules, CIVILIAN);
    let mut given = 0;
    while given == 0 {
        given += turn(&mut world, &mut helper, &BTreeSet::new()).len();
    }
    helper.set_duties(Duties::default());
    for _ in 0..2 * MINUTE {
        assert!(
            turn(&mut world, &mut helper, &BTreeSet::new()).is_empty(),
            "an order after switching off"
        );
    }
    // Switched on again, it carries on; the pace can change in the match.
    helper.set_pace("tough").unwrap();
    assert_eq!(helper.pace(), "tough");
    assert!(helper.set_pace("nobody").is_err());
    helper.set_duties(CIVILIAN);
    let mut again = 0;
    for _ in 0..MINUTE {
        again += turn(&mut world, &mut helper, &BTreeSet::new()).len();
    }
    assert!(again > 0, "no order after switching on again");
}
