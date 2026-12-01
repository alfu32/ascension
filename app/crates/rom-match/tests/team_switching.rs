// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 196: a player switches team in the middle of a match. Player one, played by the test's
//! orders, asks to join the computers' team, a computer accepts, and later player one leaves.
//! A follower fed the leader's journal stays identical, two runs agree, a match saved and
//! loaded in the middle goes on alike, and the setup's option forbids it all.

use rom_match::{
    ContentRequest, Entry, Input, MapKind, MatchCore, MatchSettings, Spec, load_match, save_match,
};
use rom_save::MatchInfo;
use rom_sim::{
    ACCEPT_TEAM, Command, EntityId, LEAVE_TEAM, PlayerId, REQUEST_TEAM, SimError, World,
};

const P1: PlayerId = PlayerId(1);

/// Four players on a flat map: player one is a person (the test), two to four computers; one
/// and two in team 1, three and four in team 2.
fn settings(fixed_teams: bool) -> MatchSettings {
    let spec = Spec::parse("balanced:easiest").unwrap();
    MatchSettings {
        content: ContentRequest {
            seed: 6,
            players: 4,
            ..ContentRequest::default()
        },
        map: MapKind::Flat,
        ai: Some(vec![spec; 3]),
        humans: vec![P1],
        teams: vec![1, 1, 2, 2],
        fixed_teams,
        ..MatchSettings::default()
    }
}

fn team_order(kind: &str, text: Option<String>) -> Command {
    Command {
        player: P1,
        executor: EntityId(0),
        kind: kind.into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text,
        facing: None,
    }
}

/// Player one's orders at `tick`: it asks to join team 2 early and leaves it later.
fn inputs_at(tick: u64) -> Vec<Input> {
    match tick {
        200 => vec![Input::Order(team_order(REQUEST_TEAM, Some("2".into())))],
        2_000 => vec![Input::Order(team_order(LEAVE_TEAM, None))],
        _ => Vec::new(),
    }
}

/// Leads `core` from its tick to `until` with player one's orders, feeding `follower` the
/// journal when there is one; the hashes every 100 ticks, and the accepting computer.
fn play(core: &mut MatchCore, mut follower: Option<&mut MatchCore>, until: u64) -> Run {
    let mut run = Run::default();
    while core.world().tick() < until {
        let tick = core.world().tick();
        let outcome = core.lead(inputs_at(tick));
        assert!(
            outcome.refused.is_empty(),
            "tick {tick}: {:?}",
            outcome.refused
        );
        for entry in &outcome.journal.entries {
            if let Entry::Order(command) = entry
                && command.kind == ACCEPT_TEAM
            {
                run.accepted_by.push(command.player);
            }
        }
        if let Some(follower) = follower.as_deref_mut() {
            follower.follow(&outcome.journal).expect("in step");
        }
        if core.world().tick().is_multiple_of(100) {
            if let Some(follower) = follower.as_deref() {
                assert_eq!(
                    follower.world().hash(),
                    core.world().hash(),
                    "tick {}",
                    core.world().tick()
                );
            }
            run.hashes.push(core.world().hash());
        }
        if core.world().tick() == 1_000 {
            run.team_mid = core.world().team_of(P1);
        }
    }
    run
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Run {
    hashes: Vec<u64>,
    accepted_by: Vec<PlayerId>,
    team_mid: Option<u32>,
}

fn grace(world: &World) -> Option<u64> {
    world.grace_until(P1, PlayerId(3))
}

#[test]
fn a_switch_mid_match_replays_and_survives_a_save() {
    let mut leader = settings(false).build().unwrap().leader();
    let mut follower = settings(false).build().unwrap().follower();
    let first = play(&mut leader, Some(&mut follower), 2_400);
    // A computer of team 2 accepted, at its next thought; player one was in team 2.
    assert_eq!(first.accepted_by.len(), 1, "{first:?}");
    assert!(matches!(first.accepted_by[0], PlayerId(3 | 4)));
    assert_eq!(first.team_mid, Some(2));
    // Then it left: a team of one, its former teammates in a grace time with it.
    let world = leader.world();
    assert_eq!(world.team_of(P1), Some(rom_sim::MAX_TEAMS + 1));
    assert!(grace(world).is_some_and(|until| until == 2_000 + world.team_grace_ticks()));
    assert!(!world.enemies(P1, PlayerId(3)) && !world.allied(P1, PlayerId(3)));
    // Two runs agree.
    let mut again = settings(false).build().unwrap().leader();
    assert_eq!(play(&mut again, None, 2_400), first);
    // Saved in the grace time and loaded, the match goes on as the one that was not.
    let dir = std::env::temp_dir().join(format!("rom-team-switch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("switch.db");
    save_match(
        &path,
        again.world(),
        &MatchInfo::default(),
        again.computers(),
    )
    .unwrap();
    let rules = again.world().rules().clone();
    let (world, _, computers) = load_match(&path, &rules).unwrap();
    assert_eq!(world.hash(), again.world().hash());
    assert_eq!(grace(&world), grace(again.world()));
    let mut loaded = MatchCore::new(world, computers, None);
    let later = play(&mut again, None, 3_600);
    let after_load = play(&mut loaded, None, 3_600);
    assert_eq!(after_load.hashes, later.hashes);
    assert!(
        loaded.world().enemies(P1, PlayerId(3)),
        "enemies once the grace time ran out"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_setup_can_fix_the_teams() {
    let mut core = settings(true).build().unwrap().leader();
    assert!(!core.world().team_switching());
    let refused = core
        .lead(vec![
            Input::Order(team_order(REQUEST_TEAM, Some("2".into()))),
            Input::Order(team_order(LEAVE_TEAM, None)),
        ])
        .refused;
    assert_eq!(refused.len(), 2);
    assert!(
        refused
            .iter()
            .all(|r| r.reason == SimError::TeamsFixed.to_string())
    );
    assert_eq!(core.world().team_of(P1), Some(1));
    assert!(settings(false).build().unwrap().game.world.team_switching());
}
