// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 264: suspension reaches the world only as the leader's entries. Two players fight;
//! player 1 is suspended mid-fight: its income stops, its queue pauses and neither side takes
//! damage from the other from that tick; a save keeps the suspension; lifted, everything goes
//! on. A follower fed the journal stays in step, and the run repeats to the same hashes.

use std::{collections::BTreeMap, sync::Arc};

use rom_match::{ComputerPlayers, Entry, Input, MatchCore};
use rom_rules::{DefId, Rules, build_rules_db};
use rom_sim::{Command, EntityId, MapGrid, Player, PlayerId, PlayerStatus, Pos, World};

const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
/// The tick player 1 is suspended at, and the tick it is lifted at.
const SUSPEND_AT: u64 = 60;
const LIFT_AT: u64 = 900;
const END: u64 = 2_100;

fn rules() -> Arc<Rules> {
    let conn = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    conn.execute_batch(
        "UPDATE et_territory SET economic_radius=90000, border_radius=90000 WHERE is_city=1;",
    )
    .unwrap();
    Arc::new(Rules::load(&conn).unwrap())
}

fn id(w: &World, key: &str) -> DefId {
    w.rules().id_of(key).unwrap()
}

/// The world both the leader and the follower start from, and the entities that matter: the
/// city, the worker, the farm, and two spearmen of each side.
fn world(rules: &Arc<Rules>) -> (World, Vec<EntityId>) {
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
        Arc::clone(rules),
        MapGrid::new(64, 64, terrain).unwrap(),
        23,
        vec![player(0), player(1), player(2)],
    )
    .unwrap()
    .with_elimination(rom_sim::Elimination::Capital)
    .unwrap();
    let resources: Vec<_> = w.rules().resources.keys().copied().collect();
    for resource in resources {
        w.grant(P1, resource, 5_000).unwrap();
        w.grant(P2, resource, 5_000).unwrap();
    }
    let city = w
        .place_for_setup(id(&w, "bld.city"), P1, Pos::flat(12_500, 12_500))
        .unwrap();
    w.place_for_setup(id(&w, "bld.city"), P2, Pos::flat(52_500, 52_500))
        .unwrap();
    let mut spawn = |key: &str, owner, x, y| {
        let def = id(&w, key);
        w.spawn(def, owner, Pos::flat(x, y)).unwrap()
    };
    let farm = spawn("bld.farm", P1, 20_000, 12_000);
    let worker = spawn("unit.citizen", P1, 16_500, 12_000);
    let ours = [
        spawn("unit.spearman", P1, 30_500, 30_500),
        spawn("unit.spearman", P1, 30_500, 32_500),
    ];
    let theirs = [
        spawn("unit.spearman", P2, 32_500, 30_500),
        spawn("unit.spearman", P2, 32_500, 32_500),
    ];
    let mut ids = vec![city, worker, farm];
    ids.extend(ours);
    ids.extend(theirs);
    (w, ids)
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

fn aimed(player: PlayerId, executor: EntityId, kind: &str, target: EntityId) -> Input {
    let mut c = command(player, executor, kind);
    c.target_entity = Some(target);
    Input::Order(c)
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

fn citizens(w: &World) -> usize {
    w.entities()
        .filter(|e| e.owner == P1 && e.type_id == id(w, "unit.citizen"))
        .count()
}

/// The state of a run worth comparing: hashes at the suspension, the lift and the end.
#[derive(Debug, PartialEq, Eq)]
struct Run {
    hashes: Vec<u64>,
    entries: Vec<(u64, Entry)>,
}

fn run() -> Run {
    let rules = rules();
    let (world, ids) = world(&rules);
    let (city, worker, farm) = (ids[0], ids[1], ids[2]);
    let (ours, theirs) = ([ids[3], ids[4]], [ids[5], ids[6]]);
    let mut leader = MatchCore::new(world, ComputerPlayers::empty(), None);
    let mut follower = MatchCore::follower(self::world(&rules).0, None);
    let mut train = command(P1, city, "train");
    train.subject = Some(id(leader.world(), "unit.citizen"));
    train.queue = true;
    let mut first = vec![
        aimed(P1, worker, "harvest", farm),
        Input::Order(train.clone()),
        Input::Order(train),
    ];
    for (a, b) in ours.iter().zip(theirs.iter()) {
        first.push(aimed(P1, *a, "attack", *b));
        first.push(aimed(P2, *b, "attack", *a));
    }
    let mut run = Run {
        hashes: Vec::new(),
        entries: Vec::new(),
    };
    let mut frozen = None;
    for tick in 0..END {
        let mut inputs = if tick == 0 { first.clone() } else { Vec::new() };
        if tick == SUSPEND_AT {
            inputs.push(Input::Suspend(P1));
            // Asked twice: journalled once.
            inputs.push(Input::Suspend(P1));
        }
        if tick == LIFT_AT {
            inputs.push(Input::Unsuspend(P1));
        }
        let outcome = leader.lead(inputs);
        assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
        for entry in &outcome.journal.entries {
            if matches!(entry, Entry::Suspended { .. } | Entry::Unsuspended { .. }) {
                run.entries.push((outcome.journal.tick, entry.clone()));
            }
        }
        follower.follow(&outcome.journal).expect("in step");
        if tick == SUSPEND_AT {
            // Its orders are refused in words, and so is an attack on what it owns.
            let mut walk = command(P1, ours[0], "move");
            walk.target_pos = Some(Pos::flat(40_500, 40_500));
            let refusal = leader.apply(Input::Order(walk)).unwrap_err();
            assert_eq!(refusal, "this player is suspended");
            let refusal = leader
                .apply(aimed(P2, theirs[0], "attack", ours[0]))
                .unwrap_err();
            assert!(refusal.contains("suspended"), "{refusal}");
        }
        let w = leader.world();
        if tick % 100 == 0 {
            assert_eq!(follower.world().hash(), w.hash(), "tick {tick}");
        }
        if tick == SUSPEND_AT {
            assert!(w.is_suspended(P1) && follower.world().is_suspended(P1));
            // Fighting had begun.
            assert!(
                ours.iter()
                    .chain(&theirs)
                    .any(|u| { w.entity(*u).is_some_and(|e| e.hp < e.max_hp) })
            );
            frozen = Some((
                ids.iter().map(|u| hp(w, *u)).collect::<Vec<_>>(),
                stock(w, P1),
                w.entity(city)
                    .unwrap()
                    .orders()
                    .front()
                    .map(|o| o.progress_ticks),
                citizens(w),
            ));
            run.hashes.push(w.hash());
            save_and_load(&leader);
        }
        if tick > SUSPEND_AT && tick < LIFT_AT && tick % 100 == 0 {
            let (hps, money, queue, count) = frozen.as_ref().unwrap();
            assert_eq!(&ids.iter().map(|u| hp(w, *u)).collect::<Vec<_>>(), hps);
            assert_eq!(&stock(w, P1), money, "income during the suspension");
            assert_eq!(
                &w.entity(city)
                    .unwrap()
                    .orders()
                    .front()
                    .map(|o| o.progress_ticks),
                queue,
                "the queue went on"
            );
            assert_eq!(citizens(w), *count);
            assert_eq!(w.player_status(P1), Some(PlayerStatus::Playing));
        }
        if tick == LIFT_AT {
            assert!(!w.is_suspended(P1) && !follower.world().is_suspended(P1));
            run.hashes.push(w.hash());
        }
    }
    let w = leader.world();
    let (hps, money, _, count) = frozen.unwrap();
    // Everything went on: training, income and the fight.
    assert!(citizens(w) > count, "training did not go on");
    let food = id(w, "res.food");
    assert!(stock(w, P1)[&food] > money[&food], "no income after");
    let fought = ids[3..]
        .iter()
        .zip(&hps[3..])
        .any(|(u, before)| hp(w, *u) < *before);
    assert!(fought, "the fight did not go on");
    assert_eq!(follower.world().hash(), w.hash());
    run.hashes.push(w.hash());
    run
}

/// A save made while player 1 is suspended loads suspended, with the same hash.
fn save_and_load(leader: &MatchCore) {
    let world = leader.world();
    let dir = std::env::temp_dir().join(format!(
        "rom-suspension-{}-{}",
        std::process::id(),
        world.tick()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("suspended.rom");
    rom_match::save_match(
        &path,
        world,
        &rom_save::MatchInfo::default(),
        leader.computers(),
    )
    .expect("saved");
    let (loaded, _, _) = rom_match::load_match(&path, world.rules()).expect("loaded");
    assert!(loaded.is_suspended(P1));
    assert_eq!(loaded.hash(), world.hash());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_suspension_mid_fight_freezes_and_protects_then_everything_goes_on_alike_twice() {
    let first = run();
    assert_eq!(
        first.entries,
        vec![
            (SUSPEND_AT, Entry::Suspended { player: P1 }),
            (LIFT_AT, Entry::Unsuspended { player: P1 }),
        ]
    );
    let second = run();
    assert_eq!(first, second);
}
