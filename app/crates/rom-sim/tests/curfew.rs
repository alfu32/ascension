// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 184: the curfew. While it is in force no player harms another: attack orders on another
//! player are refused, towers hold their fire, a projectile already in flight lands harmless,
//! and gathering and moving go on; once it ends, attacks work again. The leader switches it with
//! `World::set_curfew`; each scenario runs twice to the same hash.

use rom_rules::{DefId, Rules, build_rules_db};
use rom_sim::{Command, EntityId, MapGrid, Player, PlayerId, Pos, SimError, World};
use std::{collections::BTreeMap, sync::Arc};

const OWNER: PlayerId = PlayerId(1);
const ENEMY: PlayerId = PlayerId(2);
const NEUTRAL: PlayerId = PlayerId(0);

fn rules() -> Arc<Rules> {
    let conn = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    Arc::new(Rules::load(&conn).unwrap())
}

/// The neutral player and two players on their own teams, on a 64 × 64 plain.
fn world() -> World {
    let rules = rules();
    let player = |id: u32| Player {
        id: PlayerId(id),
        team: id,
        age: rules.id_of("age.ancient").unwrap(),
        faction: rules.id_of("nation.romans").unwrap(),
        resources: BTreeMap::new(),
        techs: BTreeMap::new(),
    };
    let terrain = vec![rules.id_of("ter.plain").unwrap(); 64 * 64];
    let mut w = World::new(
        Arc::clone(&rules),
        MapGrid::new(64, 64, terrain).unwrap(),
        17,
        vec![player(0), player(1), player(2)],
    )
    .unwrap()
    .with_elimination(rom_sim::Elimination::Capital)
    .unwrap();
    w.set_curfew_roster("mon-fri 22:00-07:00").unwrap();
    w
}

fn id(w: &World, key: &str) -> DefId {
    w.rules().id_of(key).unwrap()
}

fn spawn(w: &mut World, key: &str, owner: PlayerId, x: i32, y: i32) -> EntityId {
    w.spawn(id(w, key), owner, Pos::flat(x, y)).unwrap()
}

fn order(player: PlayerId, executor: EntityId, kind: &str) -> Command {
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

fn attack(player: PlayerId, executor: EntityId, target: EntityId) -> Command {
    let mut c = order(player, executor, "attack");
    c.target_entity = Some(target);
    c
}

fn ticks(w: &mut World, n: u64) {
    for _ in 0..n {
        w.step();
    }
}

fn hurt(w: &World, id: EntityId) -> bool {
    w.entity(id).is_none_or(|e| e.hp < e.max_hp)
}

/// Builds a scenario twice and checks both runs end alike.
fn twice(run: impl Fn() -> World) -> World {
    let (a, b) = (run(), run());
    assert_eq!(a.hash(), b.hash());
    assert_eq!(a.snapshot(), b.snapshot());
    a
}

#[test]
fn an_attack_on_another_player_is_refused_and_works_again_after_the_curfew() {
    twice(|| {
        let mut w = world();
        let spear = spawn(&mut w, "unit.spearman", OWNER, 20_500, 20_500);
        let foe = spawn(&mut w, "unit.spearman", ENEMY, 22_500, 20_500);
        let beast = spawn(&mut w, "unit.spearman", NEUTRAL, 20_500, 23_500);
        w.step();
        w.set_curfew(true);
        assert!(w.curfew());
        assert_eq!(w.submit(attack(OWNER, spear, foe)), Err(SimError::Curfew));
        let mut ground = order(OWNER, spear, "attack_ground");
        ground.target_pos = Some(Pos::flat(22_500, 20_500));
        assert!(w.submit(ground).is_err());
        // The neutral player's beasts may still be hunted.
        assert!(w.submit(attack(OWNER, spear, beast)).is_ok());
        // Neither side picks a fight by itself, standing side by side.
        let mut stop = order(OWNER, spear, "stop");
        stop.queue = false;
        w.submit(stop).unwrap();
        ticks(&mut w, 400);
        assert!(!hurt(&w, spear) && !hurt(&w, foe));
        assert!(w.may_harm(OWNER, NEUTRAL) && !w.may_harm(OWNER, ENEMY));
        // After the curfew the attack is accepted and lands.
        w.set_curfew(false);
        assert!(w.may_harm(OWNER, ENEMY));
        w.submit(attack(OWNER, spear, foe)).unwrap();
        ticks(&mut w, 400);
        assert!(hurt(&w, foe));
        w
    });
}

#[test]
fn a_tower_does_not_fire_during_the_curfew() {
    twice(|| {
        let mut w = world();
        let tower = spawn(&mut w, "bld.tower", ENEMY, 30_000, 30_000);
        let scout = spawn(&mut w, "unit.spearman", OWNER, 34_500, 30_500);
        w.set_curfew(true);
        ticks(&mut w, 300);
        assert!(!hurt(&w, scout), "the tower fired during the curfew");
        assert!(w.entity(tower).unwrap().cooldowns.is_empty());
        w.set_curfew(false);
        ticks(&mut w, 300);
        assert!(hurt(&w, scout), "the tower fires again after it");
        w
    });
}

/// A slinger's stone at a spearman: whether the stone that was in the air when the curfew began
/// hurt it.
fn stone_in_flight(curfew: bool) -> World {
    let mut w = world();
    let slinger = spawn(&mut w, "unit.slinger", OWNER, 20_500, 20_500);
    let foe = spawn(&mut w, "unit.spearman", ENEMY, 24_500, 20_500);
    let mut stand = order(ENEMY, foe, "stance");
    stand.subject = Some(id(&w, "stance.hold_fire"));
    w.submit(stand).unwrap();
    w.submit(attack(OWNER, slinger, foe)).unwrap();
    // Until a stone that strikes true is in the air.
    let mut guard = 0;
    while w.snapshot().hits.is_empty() {
        w.step();
        guard += 1;
        assert!(guard < 400, "the slinger never threw");
    }
    assert!(!hurt(&w, foe));
    if curfew {
        w.set_curfew(true);
    }
    ticks(&mut w, 25);
    w
}

#[test]
fn a_projectile_in_flight_does_no_damage_during_the_curfew() {
    let w = twice(|| stone_in_flight(true));
    let foe = w.entities().find(|e| e.owner == ENEMY).unwrap().id;
    assert!(!hurt(&w, foe), "the stone in flight hurt its target");
    assert!(w.snapshot().hits.is_empty(), "the stone has landed");
    // The same stone, without a curfew, hurts.
    let w = stone_in_flight(false);
    assert!(hurt(&w, foe));
}

#[test]
fn gathering_and_moving_go_on_during_the_curfew() {
    twice(|| {
        let mut w = world();
        let food = id(&w, "res.food");
        let stock = |w: &World| {
            w.players()
                .find(|p| p.id == OWNER)
                .and_then(|p| p.resources.get(&food).copied())
                .unwrap_or(0)
        };
        spawn(&mut w, "bld.city", OWNER, 12_500, 12_500);
        let farm = spawn(&mut w, "bld.farm", OWNER, 20_000, 12_000);
        let worker = spawn(&mut w, "unit.citizen", OWNER, 16_500, 12_000);
        let rider = spawn(&mut w, "unit.spearman", ENEMY, 50_500, 50_500);
        w.set_curfew(true);
        let mut harvest = order(OWNER, worker, "harvest");
        harvest.target_entity = Some(farm);
        w.submit(harvest).unwrap();
        // The enemy walks into the owner's land.
        let mut walk = order(ENEMY, rider, "move");
        walk.target_pos = Some(Pos::flat(14_500, 14_500));
        w.submit(walk).unwrap();
        let before = stock(&w);
        ticks(&mut w, 1200);
        assert!(stock(&w) > before, "no food was gathered");
        let at = w.entity(rider).unwrap().pos;
        assert!(
            at.x < 20_000 && at.y < 20_000,
            "the enemy did not walk: {at:?}"
        );
        assert!(!hurt(&w, worker));
        w
    });
}

#[test]
fn the_curfew_is_hashed_and_kept_by_a_snapshot() {
    let mut w = world();
    assert_eq!(w.curfew_roster(), "mon-fri 22:00-07:00");
    w.step();
    let off = w.hash();
    w.set_curfew(true);
    assert_ne!(w.hash(), off);
    let restored = World::restore(Arc::clone(w.rules()), w.snapshot()).unwrap();
    assert!(restored.curfew());
    assert_eq!(restored.hash(), w.hash());
    assert_eq!(restored.curfew_roster(), w.curfew_roster());
    // The roster is a setup option: set before the first tick only.
    assert_eq!(
        w.set_curfew_roster("sun 00:00-01:00"),
        Err(SimError::InvalidOptions)
    );
}
