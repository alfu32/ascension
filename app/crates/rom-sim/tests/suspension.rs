// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 264: a suspended player is frozen and protected both ways. Every order it gives is
//! refused; its units' orders are dropped while its production queues wait; nothing it owns
//! gathers, trains or earns; nothing it owns harms another (towers, projectiles in flight) and
//! nothing harms it; it is not defeated while frozen. Lifting the suspension lets everything go
//! on. Each scenario runs twice to the same hash.

use rom_rules::{DefId, Rules, build_rules_db};
use rom_sim::{Command, EntityId, MapGrid, Player, PlayerId, PlayerStatus, Pos, SimError, World};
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
    // Cities reach across the whole test map.
    conn.execute_batch(
        "UPDATE et_territory SET economic_radius=90000, border_radius=90000 WHERE is_city=1;",
    )
    .unwrap();
    Arc::new(Rules::load(&conn).unwrap())
}

/// The neutral player and two players on their own teams, on a 64 × 64 plain, with stores.
fn world(elimination: rom_sim::Elimination) -> World {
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
    .with_elimination(elimination)
    .unwrap();
    let resources: Vec<_> = w.rules().resources.keys().copied().collect();
    for resource in resources {
        w.grant(OWNER, resource, 5_000).unwrap();
        w.grant(ENEMY, resource, 5_000).unwrap();
    }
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

fn aimed(player: PlayerId, executor: EntityId, kind: &str, target: EntityId) -> Command {
    let mut c = order(player, executor, kind);
    c.target_entity = Some(target);
    c
}

fn ticks(w: &mut World, n: u64) {
    for _ in 0..n {
        w.step();
    }
}

fn hp(w: &World, id: EntityId) -> i64 {
    w.entity(id).map_or(0, |e| e.hp)
}

fn stock(w: &World, player: PlayerId) -> BTreeMap<DefId, i64> {
    w.players()
        .find(|p| p.id == player)
        .unwrap()
        .resources
        .clone()
}

/// Builds a scenario twice and checks both runs end alike.
fn twice(run: impl Fn() -> World) -> World {
    let (a, b) = (run(), run());
    assert_eq!(a.hash(), b.hash());
    assert_eq!(a.snapshot(), b.snapshot());
    a
}

#[test]
fn a_suspended_player_neither_harms_nor_is_harmed_until_it_is_lifted() {
    twice(|| {
        let mut w = world(rom_sim::Elimination::Capital);
        let spear = spawn(&mut w, "unit.spearman", OWNER, 20_500, 20_500);
        let foe = spawn(&mut w, "unit.spearman", ENEMY, 21_500, 20_500);
        let beast = spawn(&mut w, "unit.spearman", NEUTRAL, 20_500, 24_500);
        let tower = spawn(&mut w, "bld.tower", ENEMY, 30_000, 20_000);
        let scout = spawn(&mut w, "unit.spearman", OWNER, 33_500, 20_500);
        w.submit(aimed(OWNER, spear, "attack", foe)).unwrap();
        w.submit(aimed(ENEMY, foe, "attack", spear)).unwrap();
        ticks(&mut w, 60);
        assert!(hp(&w, spear) < w.entity(spear).unwrap().max_hp, "no fight");
        assert!(w.suspend(OWNER).unwrap());
        assert!(!w.suspend(OWNER).unwrap(), "suspended once");
        assert!(w.is_suspended(OWNER));
        assert_eq!(w.player_status(OWNER), Some(PlayerStatus::Playing));
        // Its units' orders are dropped at once.
        assert!(w.entity(spear).unwrap().orders().is_empty());
        // Every order it gives is refused, and no one may aim at what it owns.
        let mut walk = order(OWNER, scout, "move");
        walk.target_pos = Some(Pos::flat(40_500, 40_500));
        assert_eq!(w.submit(walk), Err(SimError::Suspended));
        assert_eq!(
            w.submit(aimed(ENEMY, foe, "attack", spear)),
            Err(SimError::SuspendedTarget)
        );
        assert!(!w.may_harm(OWNER, ENEMY) && !w.may_harm(ENEMY, OWNER));
        assert!(!w.may_harm(OWNER, NEUTRAL) && !w.may_harm(NEUTRAL, OWNER));
        // A tower holds its fire and nobody fights, side by side, for a while.
        let frozen = (hp(&w, spear), hp(&w, foe), hp(&w, scout), hp(&w, beast));
        ticks(&mut w, 400);
        assert_eq!(
            (hp(&w, spear), hp(&w, foe), hp(&w, scout), hp(&w, beast)),
            frozen
        );
        assert_eq!(w.entity(tower).unwrap().aim, None, "the tower kept its aim");
        assert_eq!(w.player_status(OWNER), Some(PlayerStatus::Playing));
        // Lifted: the fight and the tower go on by themselves.
        assert!(w.unsuspend(OWNER));
        assert!(!w.unsuspend(OWNER));
        assert!(w.may_harm(ENEMY, OWNER));
        ticks(&mut w, 400);
        assert!(
            hp(&w, spear) < frozen.0 || hp(&w, foe) < frozen.1,
            "no fight after"
        );
        assert!(hp(&w, scout) < frozen.2, "the tower did not fire after");
        w
    });
}

/// A slinger's stone at a spearman of a player suspended while the stone is in the air.
fn stone_in_flight(suspend: bool) -> (World, EntityId) {
    let mut w = world(rom_sim::Elimination::Capital);
    let slinger = spawn(&mut w, "unit.slinger", ENEMY, 20_500, 20_500);
    let foe = spawn(&mut w, "unit.spearman", OWNER, 24_500, 20_500);
    let mut stand = order(OWNER, foe, "stance");
    stand.subject = Some(id(&w, "stance.hold_fire"));
    w.submit(stand).unwrap();
    w.submit(aimed(ENEMY, slinger, "attack", foe)).unwrap();
    let mut guard = 0;
    while w.snapshot().hits.is_empty() {
        w.step();
        guard += 1;
        assert!(guard < 400, "the slinger never threw");
    }
    if suspend {
        w.suspend(OWNER).unwrap();
    }
    ticks(&mut w, 25);
    (w, foe)
}

#[test]
fn a_projectile_in_flight_does_a_suspended_player_no_harm() {
    let (a, foe) = stone_in_flight(true);
    let (b, _) = stone_in_flight(true);
    assert_eq!(a.hash(), b.hash());
    let e = a.entity(foe).unwrap();
    assert_eq!(e.hp, e.max_hp, "the stone hurt a suspended player");
    let (c, foe) = stone_in_flight(false);
    let e = c.entity(foe).unwrap();
    assert!(e.hp < e.max_hp, "the same stone hurts otherwise");
}

#[test]
fn a_suspended_domain_earns_and_trains_nothing_then_goes_on() {
    twice(|| {
        let mut w = world(rom_sim::Elimination::Capital);
        let city = w
            .place_for_setup(id(&w, "bld.city"), OWNER, Pos::flat(12_500, 12_500))
            .unwrap();
        let farm = spawn(&mut w, "bld.farm", OWNER, 20_000, 12_000);
        let worker = spawn(&mut w, "unit.citizen", OWNER, 16_500, 12_000);
        w.submit(aimed(OWNER, worker, "harvest", farm)).unwrap();
        let mut train = order(OWNER, city, "train");
        train.subject = Some(id(&w, "unit.citizen"));
        train.queue = true;
        w.submit(train.clone()).unwrap();
        w.submit(train).unwrap();
        ticks(&mut w, 40);
        let citizens = |w: &World| {
            w.entities()
                .filter(|e| e.owner == OWNER && e.type_id == id(w, "unit.citizen"))
                .count()
        };
        let progress = |w: &World| {
            w.entity(city)
                .unwrap()
                .orders()
                .front()
                .map(|o| (o.kind.clone(), o.progress_ticks))
        };
        assert_eq!(w.entity(worker).unwrap().work_site, Some(farm));
        w.suspend(OWNER).unwrap();
        // The worker leaves its slot; the city keeps its queue, paused.
        assert_eq!(w.entity(worker).unwrap().work_site, None);
        assert_eq!(w.entity(city).unwrap().orders().len(), 2);
        let (before, queue, count) = (stock(&w, OWNER), progress(&w), citizens(&w));
        ticks(&mut w, 1_200);
        assert_eq!(stock(&w, OWNER), before, "a suspended player earned");
        assert_eq!(progress(&w), queue, "the queue went on");
        assert_eq!(citizens(&w), count);
        assert_eq!(w.entity(worker).unwrap().work_site, None, "idle work found");
        w.unsuspend(OWNER);
        ticks(&mut w, 1_200);
        assert!(citizens(&w) > count, "training did not go on");
        let food = id(&w, "res.food");
        assert!(stock(&w, OWNER)[&food] > before[&food], "no income after");
        w
    });
}

#[test]
fn a_suspended_player_is_not_defeated_while_frozen() {
    twice(|| {
        let mut w = world(rom_sim::Elimination::Conquest);
        spawn(&mut w, "unit.spearman", ENEMY, 40_500, 40_500);
        let spear = spawn(&mut w, "unit.spearman", OWNER, 20_500, 20_500);
        w.step();
        w.suspend(OWNER).unwrap();
        // Its last unit leaves (as a power would take it): no defeat while frozen.
        w.despawn(spear).unwrap();
        ticks(&mut w, 100);
        assert_eq!(w.player_status(OWNER), Some(PlayerStatus::Playing));
        w.unsuspend(OWNER);
        ticks(&mut w, 2);
        assert_eq!(w.player_status(OWNER), Some(PlayerStatus::Defeated));
        w
    });
}

#[test]
fn the_suspension_is_hashed_and_kept_by_a_snapshot() {
    let mut w = world(rom_sim::Elimination::Capital);
    spawn(&mut w, "unit.spearman", OWNER, 20_500, 20_500);
    w.step();
    let free = w.hash();
    w.suspend(OWNER).unwrap();
    assert_ne!(w.hash(), free);
    let restored = World::restore(Arc::clone(w.rules()), w.snapshot()).unwrap();
    assert!(restored.is_suspended(OWNER));
    assert_eq!(restored.hash(), w.hash());
    assert_eq!(
        restored.suspended_players().collect::<Vec<_>>(),
        vec![OWNER]
    );
    w.unsuspend(OWNER);
    assert_eq!(w.hash(), free, "nothing else changed");
    assert_eq!(w.suspend(PlayerId(0)), Err(SimError::InvalidPlayer));
    assert_eq!(w.suspend(PlayerId(9)), Err(SimError::InvalidPlayer));
}
