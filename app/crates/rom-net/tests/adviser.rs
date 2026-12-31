// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 261: an open world's away adviser plays only the player who opted in, through orders
//! the leader journals, and a follower fed the journal stays identical.

use rom_match::{ContentRequest, Entry, Input, MapKind, MatchSettings};
use rom_net::{AwayAdviser, AwayAdvisers, AwaySeat};
use rom_rules::EntityClass;
use rom_sim::{PlayerId, World};

/// Opted in to civilian affairs.
const ADVISED: PlayerId = PlayerId(1);
/// Did not opt in.
const IDLE: PlayerId = PlayerId(2);
/// Both take their slot at this tick.
const TAKEN_AT: u64 = 20;
/// Both people leave at this tick.
const LEFT_AT: u64 = 200;
/// How long the run plays.
const TICKS: u64 = 12_000;

fn settings() -> MatchSettings {
    MatchSettings {
        content: ContentRequest {
            seed: 7,
            players: 2,
            style: Some("map.solar".into()),
            ..ContentRequest::default()
        },
        map: MapKind::Universe,
        ai: None,
        humans: vec![ADVISED, IDLE],
        open_world: true,
        ..MatchSettings::default()
    }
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

fn gathered(world: &World, player: PlayerId) -> i64 {
    world.tally(player).map_or(0, |t| t.gathered_total())
}

/// What one run saw.
#[derive(Debug, PartialEq, Eq)]
struct Run {
    hash: u64,
    /// Orders journalled for each player after the people left.
    advised_orders: usize,
    idle_orders: usize,
    /// Construction orders journalled for the advised player.
    constructions: usize,
    buildings: (usize, usize),
    gathered_late: i64,
}

fn run() -> Run {
    let mut leader = settings().build().expect("built").leader();
    let mut follower = settings().build().expect("built").follower();
    let rules = std::sync::Arc::clone(leader.world().rules());
    let mut advisers = AwayAdvisers::new(rules, 7);
    assert_eq!(advisers.pace(), "easiest");
    let civilian = AwayAdviser {
        civilian: true,
        ..AwayAdviser::default()
    };
    let mut advised_orders = 0;
    let mut idle_orders = 0;
    let mut constructions = 0;
    let mut built_before = 0;
    let mut gathered_half = 0;
    loop {
        let tick = leader.world().tick();
        if tick >= TICKS {
            break;
        }
        let inputs = if tick == TAKEN_AT {
            vec![Input::TakeSlot(ADVISED), Input::TakeSlot(IDLE)]
        } else {
            Vec::new()
        };
        if tick > TAKEN_AT {
            let away = tick >= LEFT_AT;
            let seats = [
                AwaySeat {
                    player: ADVISED,
                    choice: civilian,
                    away,
                },
                AwaySeat {
                    player: IDLE,
                    choice: AwayAdviser::default(),
                    away,
                },
            ];
            let advice = advisers.advise(leader.world_mut(), &seats);
            assert!(advice.problems.is_empty(), "{:?}", advice.problems);
            assert!(away || advice.orders == 0, "an order while present");
            assert_eq!(advisers.advising(ADVISED), away);
            assert!(!advisers.advising(IDLE));
        }
        if tick == LEFT_AT {
            built_before = buildings(leader.world(), ADVISED);
        }
        if tick == TICKS / 2 {
            gathered_half = gathered(leader.world(), ADVISED);
        }
        let outcome = leader.lead(inputs);
        assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
        for entry in &outcome.journal.entries {
            if let Entry::Order(command) = entry {
                assert!(
                    tick >= LEFT_AT,
                    "an order before the people left: {command:?}"
                );
                if command.player == ADVISED {
                    advised_orders += 1;
                    constructions += usize::from(command.kind == "construct");
                } else if command.player == IDLE {
                    idle_orders += 1;
                }
            }
        }
        follower.follow(&outcome.journal).expect("in step");
        let now = leader.world().tick();
        if now.is_multiple_of(500) {
            assert_eq!(leader.world().hash(), follower.world().hash(), "tick {now}");
        }
    }
    let world = leader.world();
    assert_eq!(world.hash(), follower.world().hash());
    Run {
        hash: world.hash(),
        advised_orders,
        idle_orders,
        constructions,
        buildings: (built_before, buildings(world, ADVISED)),
        gathered_late: gathered(world, ADVISED) - gathered_half,
    }
}

#[test]
fn the_away_adviser_plays_only_who_opted_in_and_followers_keep_step() {
    let first = run();
    eprintln!("{first:?}");
    assert!(first.advised_orders > 0, "{first:?}");
    assert_eq!(
        first.idle_orders, 0,
        "orders for the player who did not opt in"
    );
    assert!(first.constructions > 0, "no building placed: {first:?}");
    assert!(first.buildings.1 > first.buildings.0, "{first:?}");
    assert!(first.gathered_late > 0, "the gatherers stopped: {first:?}");
    assert_eq!(run(), first, "two runs differ");
}
