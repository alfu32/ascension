// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 221: a computer player whose capital is struck down moves it to its other city, once;
//! the same match runs alike twice.

mod common;

use rom_ai::Brain;
use rom_rules::{DefId, Rules};
use rom_sim::{MapGrid, MatchOptions, Player, PlayerId, Pos, World};
use std::sync::Arc;

const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);

fn id(rules: &Rules, key: &str) -> DefId {
    rules.id_of(key).unwrap_or_else(|| panic!("{key}"))
}

fn at(x: i32, y: i32) -> Pos {
    Pos::flat(x * 1000 + 500, y * 1000 + 500)
}

/// Player 1's capital in the north of a plain and its second city in the south; grav tanks of
/// player 2 beside the capital strike it. Returns the world, the second city and the first
/// tick a move was under way.
fn run(ticks: u64) -> (World, rom_sim::EntityId, Option<u64>) {
    let rules: Arc<Rules> = common::rules();
    let plain = id(&rules, "ter.plain");
    let players = (0..=2)
        .map(|n| Player {
            id: PlayerId(n),
            team: n,
            faction: id(&rules, "nation.romans"),
            age: id(&rules, "age.ancient"),
            resources: if n == 0 {
                Default::default()
            } else {
                rules.resources.keys().map(|r| (*r, 50_000)).collect()
            },
            techs: Default::default(),
        })
        .collect();
    let mut w = World::new(
        rules.clone(),
        MapGrid::new(96, 112, vec![plain; 96 * 112]).unwrap(),
        5,
        players,
    )
    .unwrap()
    .with_match_options(MatchOptions {
        victories: Default::default(),
        ..MatchOptions::default()
    })
    .unwrap();
    let city = id(&rules, "bld.city");
    let capital = w.place_for_setup(city, P1, at(48, 20)).unwrap();
    let refuge = w.place_for_setup(city, P1, at(48, 90)).unwrap();
    w.place_for_setup(city, P2, at(90, 55)).unwrap();
    for (dx, dy) in [(6, 0), (-6, 0), (0, 6)] {
        w.spawn(id(&rules, "unit.grav_tank"), P2, at(48 + dx, 20 + dy))
            .unwrap();
    }
    let mut brain = Brain::new(rules, P1, "balanced", "moderate", 5).unwrap();
    let mut moved = None;
    for _ in 0..ticks {
        brain.step(&mut w);
        w.step();
        if moved.is_none() && w.capital_move(P1).is_some() {
            moved = Some(w.tick());
            assert_eq!(w.capital_move(P1).unwrap().city, refuge);
            assert_eq!(
                w.capital(P1),
                Some(capital),
                "the old capital stays meanwhile"
            );
        }
    }
    (w, refuge, moved)
}

#[test]
fn a_struck_capital_moves_to_the_other_city() {
    let ticks = 2_400;
    let (first, refuge, moved) = run(ticks);
    let moved = moved.expect("the computer player moved its capital");
    // The move is under way or done: the refuge is the capital once the wait is over, unless
    // the old capital fell first and passed it on anyway.
    if moved + first.capital_move_ticks() <= first.tick() {
        assert_eq!(first.capital(P1), Some(refuge));
    }
    let (second, _, again) = run(ticks);
    assert_eq!(again, Some(moved));
    assert_eq!(first.hash(), second.hash());
}
