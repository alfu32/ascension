// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Cooperative building (task 192): builders raising buildings in an ally's territory, for the
//! ally, paid by their own player.

use crate::{Command, EntityId, MapGrid, OrderId, Player, PlayerId, Pos, SimError, World};
use rom_rules::{DefId, Rules, build_rules_db};
use std::sync::Arc;

/// The neutral player.
const P0: PlayerId = PlayerId(0);
/// The friend whose territory is built in.
const P1: PlayerId = PlayerId(1);
/// An enemy.
const P2: PlayerId = PlayerId(2);
/// The ally who builds: on P1's team.
const P3: PlayerId = PlayerId(3);

const GEOMETRY: &str = "UPDATE et_territory SET border_radius=24000, economic_radius=20000 WHERE is_city=1; UPDATE game_constant SET value=24000 WHERE key='city.spacing'; UPDATE game_constant SET value=0 WHERE key IN ('city.radius_per_building','city.radius_from_buildings_max');";

/// A site in P1's city area, P2's and the neutral player's.
const IN_FRIEND: Pos = Pos::flat(24_000, 16_000);
const IN_ENEMY: Pos = Pos::flat(40_000, 52_000);
const IN_NEUTRAL: Pos = Pos::flat(12_000, 40_000);

fn rules() -> Arc<Rules> {
    let db = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    db.execute_batch(GEOMETRY).unwrap();
    Arc::new(Rules::load(&db).unwrap())
}

/// A 64×64 plain with a city in each corner: P1 north-west, P3 north-east, the neutral player
/// south-west, P2 south-east. P1 and P3 are one team; the ally P3 is in `ally_age`.
fn world_in(cooperative: bool, ally_age: &str) -> World {
    let rules = rules();
    let players = (0..=3)
        .map(|n| Player {
            id: PlayerId(n),
            team: if n == 3 { 1 } else { n },
            faction: rules.id_of("nation.romans").unwrap(),
            age: rules
                .id_of(if n == 3 { ally_age } else { "age.ancient" })
                .unwrap(),
            resources: rules.resources.keys().map(|r| (*r, 10_000)).collect(),
            techs: ["tech.military.1", "tech.commerce.1", "tech.science.1"]
                .into_iter()
                .map(|key| (rules.id_of(key).unwrap(), 1))
                .collect(),
        })
        .collect();
    let plain = rules.id_of("ter.plain").unwrap();
    let map = MapGrid::new(64, 64, vec![plain; 64 * 64]).unwrap();
    let mut w = World::new(rules, map, 7, players).unwrap();
    w.set_cooperative_building(cooperative).unwrap();
    for (owner, x, y) in [
        (P1, 16_500, 16_500),
        (P3, 48_500, 16_500),
        (P0, 16_500, 48_500),
        (P2, 48_500, 48_500),
    ] {
        place(&mut w, "bld.city", owner, Pos::flat(x, y));
    }
    w
}

fn world(cooperative: bool) -> World {
    world_in(cooperative, "age.ancient")
}

fn id(w: &World, key: &str) -> DefId {
    w.rules.id_of(key).unwrap()
}

fn place(w: &mut World, key: &str, owner: PlayerId, pos: Pos) -> EntityId {
    w.place_for_setup(id(w, key), owner, pos).unwrap()
}

fn command(player: PlayerId, executor: EntityId, kind: &str) -> Command {
    Command {
        player,
        executor,
        kind: kind.into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    }
}

/// A new citizen of `player` beside `pos` ordered to construct `key` there.
fn construct(w: &mut World, player: PlayerId, key: &str, pos: Pos) -> Result<OrderId, SimError> {
    let citizen = place(w, "unit.citizen", player, Pos::flat(pos.x, pos.y + 4_000));
    w.submit(Command {
        subject: Some(id(w, key)),
        target_pos: Some(pos),
        ..command(player, citizen, "construct")
    })
}

fn stock(w: &World, player: PlayerId) -> Vec<(DefId, i64)> {
    let mut stock: Vec<_> = w
        .players()
        .find(|p| p.id == player)
        .unwrap()
        .resources
        .iter()
        .map(|(r, n)| (*r, *n))
        .collect();
    stock.sort_unstable();
    stock
}

/// The building of type `key` standing at `pos`.
fn at_site(w: &World, key: &str, pos: Pos) -> EntityId {
    w.entities()
        .find(|e| e.type_id == id(w, key) && e.pos == pos)
        .unwrap()
        .id
}

#[test]
fn an_ally_builds_in_a_friends_territory_for_the_friend_and_pays() {
    let mut w = world(true);
    assert_eq!(w.territory_owner(24, 16), Some(P1));
    let farm = id(&w, "bld.farm");
    // The preview the interface shows agrees with the order; the computers' own check does not
    // look at an ally's land (task 192: computers do not use it).
    assert_eq!(
        w.check_placement_facing(P3, farm, IN_FRIEND, 0),
        Ok(IN_FRIEND)
    );
    assert_eq!(
        w.check_placement(P3, farm, IN_FRIEND),
        Err(SimError::NotInCityRadius)
    );
    assert_eq!(w.construction_owner(P3, farm, IN_FRIEND, 0), P1);
    let price = w.price(P1, farm);
    let (ally_before, friend_before) = (stock(&w, P3), stock(&w, P1));
    construct(&mut w, P3, "bld.farm", IN_FRIEND).unwrap();
    // The builder's player paid the price; the friend paid nothing.
    let ally_after = stock(&w, P3);
    for (resource, amount) in &price {
        let before = ally_before.iter().find(|(r, _)| r == resource).unwrap().1;
        let after = ally_after.iter().find(|(r, _)| r == resource).unwrap().1;
        assert_eq!(before - after, *amount);
    }
    assert_ne!(ally_before, ally_after);
    assert_eq!(stock(&w, P1), friend_before);
    w.step();
    let site = at_site(&w, "bld.farm", IN_FRIEND);
    let e = w.entity(site).unwrap();
    assert_eq!(e.owner, P1, "the site is the friend's");
    assert!(e.build_progress.is_some());
    let city = w.cities(P1)[0];
    assert_eq!(e.city_id, Some(city), "in the friend's city");
    // Both players' builders work on it.
    let friend = place(&mut w, "unit.citizen", P1, Pos::flat(24_000, 21_000));
    let second = place(&mut w, "unit.citizen", P3, Pos::flat(23_000, 21_000));
    for (player, builder) in [(P1, friend), (P3, second)] {
        w.submit(Command {
            target_entity: Some(site),
            ..command(player, builder, "repair")
        })
        .unwrap();
    }
    let mut ticks = 0;
    while w.entity(site).unwrap().build_progress.is_some() {
        w.step();
        ticks += 1;
        assert!(ticks < 3_000, "the farm is finished");
    }
    let e = w.entity(site).unwrap();
    assert_eq!((e.owner, e.city_id), (P1, Some(city)));
    // Three builders were faster than one.
    let mut alone = world(true);
    construct(&mut alone, P3, "bld.farm", IN_FRIEND).unwrap();
    for _ in 0..=ticks {
        alone.step();
    }
    let lone = at_site(&alone, "bld.farm", IN_FRIEND);
    assert!(alone.entity(lone).unwrap().build_progress.is_some());
    // The finished farm counts for the friend.
    assert!(w.owned_types(P1).contains(&farm));
    assert!(!w.owned_types(P3).contains(&farm));
    assert_eq!(w.tally(P1).unwrap().buildings_completed, 1);
    assert_eq!(w.tally(P3).map_or(0, |t| t.buildings_completed), 0);
}

#[test]
fn an_enemys_or_the_neutral_players_territory_is_refused() {
    let mut w = world(true);
    assert_eq!(w.territory_owner(40, 52), Some(P2));
    assert_eq!(w.territory_owner(12, 40), Some(P0));
    let before = stock(&w, P3);
    assert_eq!(
        construct(&mut w, P3, "bld.farm", IN_ENEMY),
        Err(SimError::NotInCityRadius)
    );
    assert_eq!(
        construct(&mut w, P3, "bld.farm", IN_NEUTRAL),
        Err(SimError::NotInCityRadius)
    );
    assert_eq!(
        construct(&mut w, P1, "bld.farm", IN_NEUTRAL),
        Err(SimError::NotInCityRadius)
    );
    assert_eq!(stock(&w, P3), before, "nothing paid");
    let farm = id(&w, "bld.farm");
    for (player, pos) in [(P3, IN_ENEMY), (P3, IN_NEUTRAL), (P2, IN_FRIEND)] {
        assert_eq!(w.construction_owner(player, farm, pos, 0), player);
    }
}

#[test]
fn a_building_the_friend_cannot_have_is_refused() {
    // The ally is a whole age ahead: it may raise a granary at home, not for its friend, who
    // has the research but not the age.
    let mut w = world_in(true, "age.classical");
    construct(&mut w, P3, "bld.granary", Pos::flat(56_000, 24_000)).unwrap();
    assert_eq!(
        construct(&mut w, P3, "bld.granary", IN_FRIEND),
        Err(SimError::Locked)
    );
    // The friend's limit per city holds too: one market per city.
    place(&mut w, "bld.market", P1, Pos::flat(12_000, 22_000));
    assert_eq!(
        construct(&mut w, P3, "bld.market", IN_FRIEND),
        Err(SimError::LimitReached)
    );
    // So do the ordinary rules: not on top of the friend's city.
    assert_eq!(
        construct(&mut w, P3, "bld.farm", Pos::flat(16_000, 16_000)),
        Err(SimError::PlacementOverlap)
    );
}

#[test]
fn with_the_option_off_nothing_changes() {
    let mut w = world(false);
    assert_eq!(
        construct(&mut w, P3, "bld.farm", IN_FRIEND),
        Err(SimError::NotInCityRadius)
    );
    construct(&mut w, P1, "bld.farm", IN_FRIEND).unwrap();
    w.step();
    assert_eq!(
        w.entity(at_site(&w, "bld.farm", IN_FRIEND)).unwrap().owner,
        P1
    );
    let farm = id(&w, "bld.farm");
    assert_eq!(w.construction_owner(P3, farm, IN_FRIEND, 0), P3);
    assert!(!w.builds_for(P3, P1));
    // An ally's site is still no work for another player's builders.
    let site = at_site(&w, "bld.farm", IN_FRIEND);
    let helper = place(&mut w, "unit.citizen", P3, Pos::flat(24_000, 21_000));
    w.submit(Command {
        target_entity: Some(site),
        ..command(P3, helper, "repair")
    })
    .unwrap();
    for _ in 0..3 {
        w.step();
    }
    assert!(w.entity(helper).unwrap().orders().is_empty());
    // The option is hashed only when on; the playthrough hashes cover the default.
    assert_ne!(world(true).hash(), world(false).hash());
}

/// A match with the option on, where an ally builds in its friend's city and both work on it,
/// repeats exactly; the option is set before the first tick only.
#[test]
fn cooperative_building_repeats() {
    fn run() -> u64 {
        let mut w = world(true);
        construct(&mut w, P3, "bld.farm", IN_FRIEND).unwrap();
        construct(&mut w, P1, "bld.farm", Pos::flat(10_000, 24_000)).unwrap();
        w.step();
        let site = at_site(&w, "bld.farm", IN_FRIEND);
        let friend = place(&mut w, "unit.citizen", P1, Pos::flat(24_000, 21_000));
        w.submit(Command {
            target_entity: Some(site),
            ..command(P1, friend, "repair")
        })
        .unwrap();
        for _ in 0..1_500 {
            w.step();
        }
        assert_eq!(
            w.set_cooperative_building(false),
            Err(SimError::InvalidOptions)
        );
        assert!(w.entity(site).unwrap().build_progress.is_none());
        w.check_type_index();
        w.hash()
    }
    assert_eq!(run(), run());
}
