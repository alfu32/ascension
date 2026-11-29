// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 184: the curfew roster travels in the match settings to the world and the report; the
//! leader switches the curfew by its clock (given here as UTC instants) and journals it; a
//! follower and a replay of the journal agree with the leader, and the run repeats.

use rom_match::{
    ContentRequest, Entry, Input, Journal, MapKind, MatchReport, MatchSettings, PLAYER_ONE, Roster,
};
use rom_save::MatchInfo;

/// Tuesday 2026-11-24 21:50 UTC: ten minutes before the roster's curfew.
const START: i64 = 1_795_392_000 + 24 * 3600 + 21 * 3600 + 50 * 60;

fn settings(roster: &str) -> MatchSettings {
    MatchSettings {
        content: ContentRequest {
            seed: 5,
            players: 3,
            ..ContentRequest::default()
        },
        map: MapKind::Flat,
        ai: Some(Vec::new()),
        humans: vec![PLAYER_ONE],
        curfew: Roster::parse(roster).unwrap(),
        ..MatchSettings::default()
    }
}

/// What a leader's run produced.
struct Run {
    journals: Vec<Journal>,
    /// The ticks the curfew switched at, and how.
    switches: Vec<(u64, bool)>,
    hash: u64,
    follower_hash: u64,
    report: String,
}

/// Leads `ticks` with the computers playing and a follower fed the journal. The host's clock
/// runs `seconds_per_tick` UTC seconds a tick from [`START`].
fn run(roster: &str, ticks: u64, seconds_per_tick: i64) -> Run {
    let mut leader = settings(roster).build().expect("leader").leader();
    let mut follower = settings(roster).build().expect("follower").follower();
    assert_eq!(leader.world().curfew_roster(), roster);
    assert_eq!(follower.world().curfew_roster(), roster);
    let mut run = Run {
        journals: Vec::new(),
        switches: Vec::new(),
        hash: 0,
        follower_hash: 0,
        report: String::new(),
    };
    for _ in 0..ticks {
        let now = START + leader.world().tick() as i64 * seconds_per_tick;
        let inputs: Vec<Input> = leader.curfew_due(now).into_iter().collect();
        let outcome = leader.lead(inputs);
        assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
        for entry in &outcome.journal.entries {
            if let Entry::Curfew(on) = entry {
                run.switches.push((outcome.journal.tick, *on));
            }
        }
        follower.follow(&outcome.journal).expect("in step");
        assert_eq!(follower.world().curfew(), leader.world().curfew());
        run.journals.push(outcome.journal);
    }
    run.hash = leader.world().hash();
    run.follower_hash = follower.world().hash();
    run.report = MatchReport::of(leader.world(), &MatchInfo::default()).to_text();
    run
}

#[test]
fn the_leader_switches_the_curfew_by_its_clock_and_a_replay_agrees() {
    // Thirty seconds a tick: on at 22:00 (tick 20), off at 07:00 the next day (tick 1100).
    let first = run("tue 22:00-07:00", 1_300, 30);
    assert_eq!(first.switches, vec![(20, true), (1_100, false)]);
    assert_eq!(first.hash, first.follower_hash);
    assert!(
        first.report.contains("curfew: tue 22:00-07:00 UTC"),
        "{}",
        first.report
    );
    // A replay of the journal from the setup reaches the live run's hash.
    let mut replay = settings("tue 22:00-07:00")
        .build()
        .expect("replay")
        .follower();
    for journal in &first.journals {
        replay.follow(journal).expect("the replay keeps step");
    }
    assert_eq!(replay.world().hash(), first.hash);
    // Run twice, the same.
    let second = run("tue 22:00-07:00", 1_300, 30);
    assert_eq!(second.hash, first.hash);
    assert_eq!(second.switches, first.switches);
    // A follower that misses the switch is out of step: the curfew counts in the hash.
    let mut missing = settings("tue 22:00-07:00")
        .build()
        .expect("missing")
        .follower();
    for journal in &first.journals[..=20] {
        let mut journal = journal.clone();
        journal.entries.retain(|e| !matches!(e, Entry::Curfew(_)));
        missing.follow(&journal).expect("applies");
    }
    let mut leader_at = settings("tue 22:00-07:00")
        .build()
        .expect("again")
        .follower();
    for journal in &first.journals[..=20] {
        leader_at.follow(journal).unwrap();
    }
    assert_ne!(missing.world().hash(), leader_at.world().hash());
}

#[test]
fn a_match_without_a_roster_never_switches() {
    let none = run("", 300, 600);
    assert!(none.switches.is_empty());
    assert!(!none.report.contains("curfew"), "{}", none.report);
    assert_eq!(MatchSettings::default().curfew, Roster::default());
}

#[test]
fn a_leader_out_of_step_with_its_clock_switches_at_once() {
    let mut leader = settings("tue 22:00-07:00").build().unwrap().leader();
    // Midnight, inside the curfew: the first look switches it on.
    let night = START + 2 * 3600 + 10 * 60;
    assert_eq!(leader.curfew_due(night), Some(Input::Curfew(true)));
    leader.apply(Input::Curfew(true)).unwrap();
    assert!(leader.world().curfew());
    assert_eq!(leader.curfew_due(night), None);
    // Switching to the state in force journals nothing.
    leader.apply(Input::Curfew(true)).unwrap();
    let outcome = leader.lead(Vec::new());
    assert_eq!(outcome.journal.entries.first(), Some(&Entry::Curfew(true)));
    assert_eq!(
        outcome
            .journal
            .entries
            .iter()
            .filter(|e| matches!(e, Entry::Curfew(_)))
            .count(),
        1
    );
}
