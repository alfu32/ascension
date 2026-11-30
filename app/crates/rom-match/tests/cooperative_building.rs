// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 192: the cooperative building option travels in the match settings to the world, to a
//! follower and to the report; off by default.

use rom_match::{ContentRequest, MapKind, MatchReport, MatchSettings, PLAYER_ONE};
use rom_save::MatchInfo;

fn settings(cooperative_building: bool) -> MatchSettings {
    MatchSettings {
        content: ContentRequest {
            seed: 5,
            players: 3,
            ..ContentRequest::default()
        },
        map: MapKind::Flat,
        ai: Some(Vec::new()),
        humans: vec![PLAYER_ONE],
        cooperative_building,
        ..MatchSettings::default()
    }
}

/// Leads `ticks` with the computers playing and a follower fed the journal; the leader's and
/// the follower's final hashes, and the report.
fn run(cooperative_building: bool, ticks: u64) -> (u64, u64, String) {
    let mut leader = settings(cooperative_building)
        .build()
        .expect("leader")
        .leader();
    let mut follower = settings(cooperative_building)
        .build()
        .expect("follower")
        .follower();
    for core in [&leader, &follower] {
        assert_eq!(
            core.world().match_options().cooperative_building,
            cooperative_building
        );
    }
    for _ in 0..ticks {
        let outcome = leader.lead(Vec::new());
        follower.follow(&outcome.journal).expect("in step");
    }
    let report = MatchReport::of(leader.world(), &MatchInfo::default());
    assert_eq!(report.cooperative_building, cooperative_building);
    (
        leader.world().hash(),
        follower.world().hash(),
        report.to_text(),
    )
}

#[test]
fn the_option_reaches_the_world_a_follower_and_the_report() {
    assert!(!MatchSettings::default().cooperative_building);
    let (leader, follower, report) = run(true, 600);
    assert_eq!(leader, follower);
    assert!(report.contains(" · cooperative building"), "{report}");
    let (off, off_follower, report) = run(false, 600);
    assert_eq!(off, off_follower);
    assert!(!report.contains("cooperative"), "{report}");
    assert_ne!(off, leader, "the option is part of the hash when on");
}

/// Task 192: a test setup's `team` line puts two players in one team, so that they are allies.
#[test]
fn a_script_puts_two_players_in_one_team() {
    use rom_match::ScriptSetup;
    use rom_sim::PlayerId;
    let script = ScriptSetup::scan("0 team 2 1 # player two joins player one\n").unwrap();
    assert_eq!(script.teams, [(2, 1)]);
    let built = MatchSettings {
        script,
        ..settings(true)
    }
    .build()
    .unwrap();
    let world = &built.game.world;
    assert!(world.allied(PlayerId(1), PlayerId(2)));
    assert!(world.builds_for(PlayerId(1), PlayerId(2)));
    assert!(!world.allied(PlayerId(1), PlayerId(3)));
    assert!(ScriptSetup::scan("0 team two 1").is_err());
}
