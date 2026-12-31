// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 260: an open world's slots wake, fall and wake again the same on every machine.

use rom_match::{ContentRequest, Entry, Input, MapKind, MatchCore, MatchSettings, ScriptSetup};
use rom_sim::{PlayerId, PlayerStatus, World};

/// The slots people may take.
const SLOTS: u32 = 6;
/// A seventh player with no computer brain: its marines stand around slot one's planned site.
const GUARD: PlayerId = PlayerId(7);
/// The longest the run waits for slot one to fall.
const MAX_TICKS: u64 = 12_000;

fn settings() -> MatchSettings {
    let mut script = String::new();
    for (dx, dy) in [
        (-6, 0),
        (6, 0),
        (0, 6),
        (0, -6),
        (-5, 5),
        (5, 5),
        (-5, -5),
        (5, -5),
    ] {
        for _ in 0..3 {
            script.push_str(&format!("0 place {} unit.marine @{dx},{dy}\n", GUARD.0));
        }
    }
    MatchSettings {
        content: ContentRequest {
            seed: 5,
            players: SLOTS + 1,
            style: Some("map.solar".into()),
            ..ContentRequest::default()
        },
        map: MapKind::Universe,
        script: ScriptSetup::scan(&script).expect("script"),
        // No computer players: the guard's marines only fight on their stance.
        ai: None,
        humans: (1..=SLOTS).map(PlayerId).collect(),
        open_world: true,
        ..MatchSettings::default()
    }
}

fn owned(world: &World, player: PlayerId) -> usize {
    world.entities().filter(|e| e.owner == player).count()
}

/// What one run saw.
#[derive(Debug, PartialEq, Eq)]
struct Run {
    hash: u64,
    fell_at: u64,
    taken: Vec<(u64, PlayerId)>,
    resets: Vec<(u64, PlayerId)>,
}

/// Three slots taken at different ticks, slot one falls to the guard and is reset, then taken
/// again; a follower fed the journal stays identical, and a save of the end loads the same.
fn run() -> Run {
    let mut leader = settings().build().expect("built").leader();
    let mut follower = settings().build().expect("built").follower();
    {
        let world = leader.world();
        assert!(world.is_open_world());
        assert_eq!(world.open_world().sites.len(), SLOTS as usize + 1);
        for slot in 1..=SLOTS {
            let p = PlayerId(slot);
            assert!(world.is_dormant(p), "slot {slot}");
            assert_eq!(owned(world, p), 0, "slot {slot} holds nothing");
            assert!(world.tally(p).is_none());
        }
        assert!(owned(world, GUARD) > 0);
    }
    let mut taken = Vec::new();
    let mut resets = Vec::new();
    let mut fell_at = None;
    let mut retaken = None;
    let mut inputs_due: Vec<(u64, Input)> = vec![
        (30, Input::TakeSlot(PlayerId(2))),
        (60, Input::TakeSlot(PlayerId(3))),
        (120, Input::TakeSlot(PlayerId(1))),
    ];
    let mut tick;
    loop {
        tick = leader.world().tick();
        let inputs: Vec<Input> = inputs_due
            .iter()
            .filter(|(at, _)| *at == tick)
            .map(|(_, input)| input.clone())
            .collect();
        inputs_due.retain(|(at, _)| *at != tick);
        let outcome = leader.lead(inputs);
        assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
        for entry in &outcome.journal.entries {
            match entry {
                Entry::SlotTaken { player, .. } => taken.push((tick, *player)),
                Entry::SlotReset(player) => resets.push((tick, *player)),
                _ => {}
            }
        }
        follower.follow(&outcome.journal).expect("in step");
        let now = leader.world().tick();
        if now.is_multiple_of(100) {
            assert_eq!(leader.world().hash(), follower.world().hash(), "tick {now}");
        }
        let world = leader.world();
        if fell_at.is_none() && world.player_status(PlayerId(1)) == Some(PlayerStatus::Defeated) {
            fell_at = Some(now);
            inputs_due.push((now + 10, Input::ResetSlot(PlayerId(1))));
        }
        if let Some(fell) = fell_at
            && now == fell + 11
        {
            // Reset: dormant again, owning nothing, its counters gone; the others go on.
            assert!(world.is_dormant(PlayerId(1)));
            assert_eq!(owned(world, PlayerId(1)), 0);
            assert!(world.tally(PlayerId(1)).is_none());
            assert!(world.history().iter().all(|s| s.player != PlayerId(1)));
            assert_eq!(world.score(PlayerId(1)), 0);
            assert!(owned(world, PlayerId(2)) > 0 && owned(world, PlayerId(3)) > 0);
            assert!(world.match_end().is_none(), "an open world never ends");
            inputs_due.push((now + 100, Input::TakeSlot(PlayerId(1))));
            retaken = Some(now + 100);
        }
        if retaken.is_some_and(|at| now >= at + 200) {
            break;
        }
        assert!(now < MAX_TICKS, "slot one never fell");
    }
    let world = leader.world();
    assert_eq!(
        world.player_status(PlayerId(1)),
        Some(PlayerStatus::Playing)
    );
    assert!(owned(world, PlayerId(1)) > 0, "a fresh start");
    for slot in 4..=SLOTS {
        assert!(world.is_dormant(PlayerId(slot)));
        assert_eq!(owned(world, PlayerId(slot)), 0);
    }
    assert!(world.match_end().is_none());
    // A save of the end loads the same world.
    let dir = std::env::temp_dir().join(format!("rom-open-world-{}-{tick}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("open.rom");
    rom_match::save_match(
        &path,
        world,
        &rom_save::MatchInfo::default(),
        leader.computers(),
    )
    .expect("saved");
    let (loaded, _, _) = rom_match::load_match(&path, world.rules()).expect("loaded");
    assert_eq!(loaded.hash(), world.hash());
    assert_eq!(loaded.open_world(), world.open_world());
    let _ = std::fs::remove_dir_all(dir);
    Run {
        hash: world.hash(),
        fell_at: fell_at.expect("fell"),
        taken,
        resets,
    }
}

#[test]
fn an_open_world_wakes_and_resets_slots_alike_twice() {
    let first = run();
    assert_eq!(
        first.taken.iter().map(|(_, p)| p.0).collect::<Vec<_>>(),
        [2, 3, 1, 1]
    );
    assert_eq!(first.resets.len(), 1);
    let second = run();
    assert_eq!(first, second);
}

/// A dormant slot gives no orders and is refused a reset; a slot with no room is refused.
#[test]
fn dormant_slots_are_closed_to_orders_and_resets() {
    let mut core: MatchCore = settings().build().expect("built").leader();
    let refusal = core.apply(Input::ResetSlot(PlayerId(2))).unwrap_err();
    assert!(refusal.contains("slot"), "{refusal}");
    let order = rom_sim::Command {
        player: PlayerId(2),
        executor: rom_sim::EntityId(1),
        kind: "stop".into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    };
    assert!(core.apply(Input::Order(order)).is_err());
    core.apply(Input::TakeSlot(PlayerId(2))).expect("taken");
    assert!(
        core.apply(Input::TakeSlot(PlayerId(2))).is_err(),
        "taken once"
    );
}

/// Task 262: the slots of a 32-player open world.
const MANY: u32 = 32;

/// A 32-slot open world in which every slot is taken, eight at a time, then plays on: leader and
/// follower stay identical; the final hash and the positions of every slot's first buildings.
fn many_slots() -> (u64, Vec<(PlayerId, rom_sim::Pos)>) {
    let settings = MatchSettings {
        content: ContentRequest {
            seed: 11,
            players: MANY,
            style: Some("map.solar".into()),
            ..ContentRequest::default()
        },
        map: MapKind::Universe,
        ai: None,
        humans: (1..=MANY).map(PlayerId).collect(),
        open_world: true,
        ..MatchSettings::default()
    };
    let mut leader = settings.build().expect("built").leader();
    let mut follower = settings.build().expect("built").follower();
    assert_eq!(leader.world().open_world().sites.len(), MANY as usize);
    let mut taken = 0;
    while leader.world().tick() < 600 {
        let tick = leader.world().tick();
        let inputs: Vec<Input> = if (10..=40).contains(&tick) && tick.is_multiple_of(10) {
            let wave = (tick / 10 - 1) as u32;
            (1..=8)
                .map(|i| Input::TakeSlot(PlayerId(wave * 8 + i)))
                .collect()
        } else {
            Vec::new()
        };
        let outcome = leader.lead(inputs);
        assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
        taken += outcome
            .journal
            .entries
            .iter()
            .filter(|e| matches!(e, Entry::SlotTaken { .. }))
            .count();
        follower.follow(&outcome.journal).expect("in step");
        let now = leader.world().tick();
        if now.is_multiple_of(100) {
            assert_eq!(leader.world().hash(), follower.world().hash(), "tick {now}");
        }
    }
    assert_eq!(taken, MANY as usize);
    let world = leader.world();
    let firsts: Vec<(PlayerId, rom_sim::Pos)> = (1..=MANY)
        .map(PlayerId)
        .map(|p| {
            assert!(!world.is_dormant(p), "{p:?} woke");
            let first = world
                .entities()
                .find(|e| e.owner == p)
                .unwrap_or_else(|| panic!("{p:?} has a town"));
            (p, first.pos)
        })
        .collect();
    // No two newcomers were put on the same spot.
    for (i, a) in firsts.iter().enumerate() {
        for b in &firsts[i + 1..] {
            assert_ne!(a.1, b.1, "{:?} and {:?} share a start", a.0, b.0);
        }
    }
    assert_eq!(world.hash(), follower.world().hash());
    (world.hash(), firsts)
}

#[test]
fn thirty_two_slots_wake_alike_twice() {
    let first = many_slots();
    assert_eq!(many_slots(), first, "two runs differ");
}
