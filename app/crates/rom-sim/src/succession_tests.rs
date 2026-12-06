// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 221: the capital passes on, the penalty for losing it, and the `move_capital` order.
use crate::{
    Command, Elimination, EntityId, MOVE_CAPITAL, MapGrid, MatchOptions, Player, PlayerId,
    PlayerStatus, Pos, SimError, World,
};
use rom_rules::{DefId, Rules, build_rules_db};
use std::{collections::BTreeMap, sync::Arc};

const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
/// Where P2's first city (its capital) stands; P1's soldier stands beside it.
const CAPITAL: Pos = Pos::flat(50_500, 50_500);
const SMALL: Pos = Pos::flat(15_500, 15_500);
const LARGE: Pos = Pos::flat(80_500, 80_500);

fn rules() -> Arc<Rules> {
    let db = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    // City areas as the victory tests pin them; buildings do not shoot.
    db.execute_batch(
        "UPDATE et_territory SET border_radius=24000, economic_radius=20000 WHERE is_city=1;
         UPDATE game_constant SET value=24000 WHERE key='city.spacing';
         UPDATE game_constant SET value=0 WHERE key IN ('city.radius_per_building','city.radius_from_buildings_max');
         UPDATE et_weapon SET shots=0 WHERE entity_type_id IN (SELECT id FROM entity_type WHERE class='building');",
    )
    .unwrap();
    Arc::new(Rules::load(&db).unwrap())
}

fn world(elimination: Elimination) -> World {
    let rules = rules();
    let players = (0..=2)
        .map(|n| Player {
            id: PlayerId(n),
            team: n,
            faction: rules.id_of("nation.romans").unwrap(),
            age: rules.id_of("age.ancient").unwrap(),
            resources: BTreeMap::new(),
            techs: BTreeMap::new(),
        })
        .collect();
    let ground = rules.id_of("ter.plain").unwrap();
    World::new(
        rules,
        MapGrid::new(96, 96, vec![ground; 96 * 96]).unwrap(),
        1,
        players,
    )
    .unwrap()
    .with_match_options(MatchOptions {
        elimination,
        ..MatchOptions::default()
    })
    .unwrap()
}

fn spawn(w: &mut World, key: &str, owner: PlayerId, pos: Pos) -> EntityId {
    let id = w
        .place_for_setup(w.rules.id_of(key).unwrap(), owner, pos)
        .unwrap();
    let stance = w
        .rules
        .stances
        .values()
        .find(|s| s.behavior == "hold_fire")
        .unwrap()
        .id;
    w.set_stance(owner, id, stance).unwrap();
    id
}

/// P2's capital, a small city and a large one (two farms in it); P1's soldier at the capital
/// and P1's own capital far away.
fn towns(w: &mut World) -> (EntityId, EntityId, EntityId) {
    let capital = spawn(w, "bld.city", P2, CAPITAL);
    let small = spawn(w, "bld.city", P2, SMALL);
    let large = spawn(w, "bld.city", P2, LARGE);
    spawn(w, "bld.farm", P2, Pos::flat(86_000, 80_500));
    spawn(w, "bld.farm", P2, Pos::flat(80_500, 86_000));
    spawn(w, "unit.spearman", P1, Pos::flat(44_500, 50_500));
    spawn(w, "bld.city", P1, Pos::flat(15_500, 80_500));
    (capital, small, large)
}

fn take(w: &mut World, city: EntityId) {
    w.entities[city.0 as usize].as_mut().unwrap().hp = 0;
    w.remove_dead();
    w.step();
    assert_eq!(w.entity(city).unwrap().owner, P1);
}

fn ticks(w: &mut World, n: u64) {
    for _ in 0..n {
        w.step();
    }
}

fn move_order(w: &World, city: EntityId) -> Command {
    Command {
        player: w.entity(city).unwrap().owner,
        executor: city,
        kind: MOVE_CAPITAL.into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    }
}

fn give(w: &mut World, player: PlayerId, key: &str, amount: i64) {
    let resource = w.rules.id_of(key).unwrap();
    w.players
        .get_mut(&player)
        .unwrap()
        .resources
        .insert(resource, amount);
}

fn stock(w: &World, player: PlayerId, key: &str) -> i64 {
    let resource = w.rules.id_of(key).unwrap();
    w.players[&player]
        .resources
        .get(&resource)
        .copied()
        .unwrap_or(0)
}

fn penalty(w: &World) -> DefId {
    w.rules.id_of("abl.capital_lost").unwrap()
}

/// Under conquest a taken capital passes to the largest city left, the capturer keeps it as an
/// ordinary city, the loser suffers the penalty for its time, and nobody is defeated.
fn conquest_run() -> (u64, World) {
    let mut w = world(Elimination::Conquest);
    let (capital, small, large) = towns(&mut w);
    assert_eq!(w.capital(P2), Some(capital));
    let sizes = w.city_sizes(P2);
    assert_eq!(sizes[&large], 3, "the city and its two farms");
    assert_eq!(sizes[&small], 1);
    assert_eq!(w.successor(P2), Some(large));
    take(&mut w, capital);
    assert_eq!(w.capital(P2), Some(large));
    assert_ne!(w.capital(P1), Some(capital), "not the capturer's capital");
    let end = w.tick() + 6000;
    assert_eq!(
        w.timed_effects(P2).collect::<Vec<_>>(),
        [(penalty(&w), end)]
    );
    assert_eq!(w.timed_effects(P1).count(), 0);
    // Income and research are slower while the penalty lasts.
    let food = w.rules.id_of("res.food").unwrap();
    assert_eq!(w.stat_modified(P2, food, 100), 80);
    assert_eq!(w.stat_modified(P1, food, 100), 100);
    ticks(&mut w, 100);
    assert_eq!(w.player_status(P2), Some(PlayerStatus::Playing));
    // The new capital falls too: the capital passes to the last city.
    let large_taken = {
        spawn(&mut w, "unit.spearman", P1, Pos::flat(74_500, 80_500));
        take(&mut w, large);
        w.capital(P2)
    };
    assert_eq!(large_taken, Some(small));
    assert_eq!(w.player_status(P2), Some(PlayerStatus::Playing));
    ticks(&mut w, 6000);
    assert_eq!(w.timed_effects(P2).count(), 0, "the penalty ran out");
    assert_eq!(w.stat_modified(P2, food, 100), 100);
    (w.hash(), w)
}

#[test]
fn a_taken_capital_passes_to_the_largest_city() {
    let (first, _) = conquest_run();
    let (second, _) = conquest_run();
    assert_eq!(first, second);
}

#[test]
fn a_player_without_a_city_takes_its_next_city_as_capital() {
    let mut w = world(Elimination::Conquest);
    let capital = spawn(&mut w, "bld.city", P2, CAPITAL);
    spawn(&mut w, "unit.spearman", P1, Pos::flat(44_500, 50_500));
    let survivor = spawn(&mut w, "unit.spearman", P2, Pos::flat(10_500, 10_500));
    take(&mut w, capital);
    assert_eq!(w.capital(P2), None);
    assert_eq!(
        w.player_status(P2),
        Some(PlayerStatus::Playing),
        "a unit remains"
    );
    assert!(w.entity(survivor).is_some());
    let new = spawn(&mut w, "bld.city", P2, SMALL);
    w.step();
    assert_eq!(w.capital(P2), Some(new));
}

/// Capital hold and sudden death decide by the old rules: a taken capital stays the capital.
#[test]
fn capital_hold_and_sudden_death_keep_the_taken_capital() {
    let mut w = world(Elimination::Capital);
    let (capital, _, _) = towns(&mut w);
    take(&mut w, capital);
    assert_eq!(w.capital(P2), Some(capital));
    assert!(w.capital_hold(P2).is_some());
    assert_eq!(w.timed_effects(P2).count(), 0);
    let hold = w
        .rules
        .constant("victory.capital_hold_ticks")
        .unwrap()
        .max(0) as u64;
    ticks(&mut w, hold);
    assert_eq!(w.player_status(P2), Some(PlayerStatus::Defeated));

    let mut w = world(Elimination::SuddenDeath);
    let (capital, _, _) = towns(&mut w);
    take(&mut w, capital);
    assert_eq!(w.player_status(P2), Some(PlayerStatus::Defeated));
}

fn move_run() -> (u64, World) {
    let mut w = world(Elimination::Conquest);
    let (capital, small, large) = towns(&mut w);
    // The soldier is not at war here: it stands aside.
    give(&mut w, P2, "res.wealth", 1000);
    give(&mut w, P2, "res.knowledge", 1000);
    let price = w.capital_move_price(P2);
    let named: Vec<(&str, i64)> = price.iter().map(|(r, n)| (w.rules.key(*r), *n)).collect();
    assert_eq!(named, [("res.wealth", 300), ("res.knowledge", 150)]);
    assert_eq!(
        w.submit(move_order(&w, capital)),
        Err(SimError::AlreadyCapital)
    );
    w.submit(move_order(&w, large)).unwrap();
    assert_eq!(stock(&w, P2, "res.wealth"), 700);
    assert_eq!(stock(&w, P2, "res.knowledge"), 850);
    assert_eq!(
        w.submit(move_order(&w, small)),
        Err(SimError::CapitalMoving)
    );
    let wait = w.capital_move_ticks();
    assert_eq!(wait, 3600);
    ticks(&mut w, wait - 1);
    assert_eq!(
        w.capital(P2),
        Some(capital),
        "the old capital stays meanwhile"
    );
    w.step();
    assert_eq!(w.capital(P2), Some(large));
    assert_eq!(w.capital_move(P2), None);
    assert_eq!(w.timed_effects(P2).count(), 0, "a move is no loss");
    assert_eq!(
        w.submit(move_order(&w, small)),
        Err(SimError::CapitalMoveCooling)
    );
    let cooldown = w.capital_move_cooldown_ticks();
    ticks(&mut w, cooldown);
    w.submit(move_order(&w, small)).unwrap();
    (w.hash(), w)
}

#[test]
fn a_move_charges_waits_moves_and_cools_down() {
    let (first, _) = move_run();
    let (second, _) = move_run();
    assert_eq!(first, second);
}

#[test]
fn a_move_is_cancelled_when_its_city_is_lost() {
    let mut w = world(Elimination::Conquest);
    let (capital, _, large) = towns(&mut w);
    give(&mut w, P2, "res.wealth", 1000);
    give(&mut w, P2, "res.knowledge", 1000);
    w.submit(move_order(&w, large)).unwrap();
    spawn(&mut w, "unit.spearman", P1, Pos::flat(74_500, 80_500));
    take(&mut w, large);
    assert_eq!(w.capital_move(P2), None);
    assert_eq!(w.capital(P2), Some(capital));
}

#[test]
fn the_price_rises_with_the_age() {
    let mut w = world(Elimination::Conquest);
    let modern = w.rules.id_of("age.modern").unwrap();
    w.players.get_mut(&P2).unwrap().age = modern;
    let amounts: Vec<i64> = w.capital_move_price(P2).iter().map(|(_, n)| *n).collect();
    // Task 209's factor for the Modern age is 2.4.
    assert_eq!(amounts, [720, 360]);
}

#[test]
fn a_pending_move_and_the_penalty_survive_a_snapshot() {
    let mut w = world(Elimination::Conquest);
    let (capital, small, large) = towns(&mut w);
    give(&mut w, P2, "res.wealth", 1000);
    give(&mut w, P2, "res.knowledge", 1000);
    take(&mut w, capital);
    w.submit(move_order(&w, small)).unwrap();
    ticks(&mut w, 10);
    let mut copy = World::restore(w.rules().clone(), w.snapshot()).unwrap();
    assert_eq!(copy.hash(), w.hash());
    assert_eq!(copy.capital_move(P2), w.capital_move(P2));
    assert_eq!(copy.capital(P2), Some(large));
    let wait = w.capital_move_ticks();
    ticks(&mut w, wait);
    ticks(&mut copy, wait);
    assert_eq!(copy.capital(P2), Some(small));
    assert_eq!(copy.hash(), w.hash());
}
