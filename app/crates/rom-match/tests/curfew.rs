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

/// Task 188: what a leader run with the operator's roster changes produced.
struct Changed {
    journals: Vec<Journal>,
    switches: Vec<(u64, bool)>,
    /// The leader's world saved at [`SAVE_AT`], its hash then, and its hash at the end.
    save: std::path::PathBuf,
    hash_at_save: u64,
    hash: u64,
    follower_hash: u64,
}

/// The tick the changed run is saved at.
const SAVE_AT: u64 = 300;

/// Leads `ticks` from [`START`] at thirty seconds a tick; at each `(tick, roster)` of
/// `changes` the operator puts that roster in force, and the clock is looked at at once (as
/// `rom serve` does). A follower is fed the journal.
fn run_with_changes(name: &str, roster: &str, changes: &[(u64, &str)], ticks: u64) -> Changed {
    let mut leader = settings(roster).build().expect("leader").leader();
    let mut follower = settings(roster).build().expect("follower").follower();
    let dir = std::env::temp_dir().join(format!("rom-match-curfew-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut run = Changed {
        journals: Vec::new(),
        switches: Vec::new(),
        save: dir.join("changed.rom"),
        hash_at_save: 0,
        hash: 0,
        follower_hash: 0,
    };
    for _ in 0..ticks {
        let tick = leader.world().tick();
        if tick == SAVE_AT {
            rom_match::save_match(
                &run.save,
                leader.world(),
                &MatchInfo::default(),
                leader.computers(),
            )
            .expect("saves");
            run.hash_at_save = leader.world().hash();
        }
        for (_, text) in changes.iter().filter(|(at, _)| *at == tick) {
            leader
                .apply(Input::CurfewRoster((*text).to_owned()))
                .expect("a good roster");
        }
        let now = START + tick as i64 * 30;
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
        assert_eq!(
            follower.world().curfew_roster(),
            leader.world().curfew_roster()
        );
        run.journals.push(outcome.journal);
    }
    run.hash = leader.world().hash();
    run.follower_hash = follower.world().hash();
    run
}

#[test]
fn a_roster_changed_mid_match_agrees_live_from_the_journal_and_after_a_load() {
    // Tuesday 21:50. At tick 10 (21:55) the operator puts "tue 21:00-23:00" in force: the
    // curfew starts at once, not at 22:00 (tick 20), and ends at 23:00 (tick 140). At tick 400
    // the roster is emptied again.
    let changes = [(10, "Tue 21:00-23:00"), (400, "")];
    let first = run_with_changes("a", "tue 22:00-07:00", &changes, 600);
    assert_eq!(first.switches, vec![(10, true), (140, false)]);
    assert_eq!(first.hash, first.follower_hash);
    // The roster entries are in the journal, spelled as the game spells them.
    let rosters: Vec<(u64, String)> = first
        .journals
        .iter()
        .flat_map(|j| {
            j.entries.iter().filter_map(move |e| match e {
                Entry::CurfewRoster(text) => Some((j.tick, text.clone())),
                _ => None,
            })
        })
        .collect();
    assert_eq!(
        rosters,
        vec![(10, "tue 21:00-23:00".to_owned()), (400, String::new())]
    );
    // The new roster goes into the journal before the switch it calls for.
    let tenth = &first.journals[10].entries;
    assert_eq!(
        &tenth[..2],
        &[
            Entry::CurfewRoster("tue 21:00-23:00".into()),
            Entry::Curfew(true)
        ]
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
    assert_eq!(replay.world().curfew_roster(), "");
    // Run twice, the same.
    let second = run_with_changes("b", "tue 22:00-07:00", &changes, 600);
    assert_eq!(
        (second.hash, second.hash_at_save),
        (first.hash, first.hash_at_save)
    );
    // The save at tick 300 holds the changed roster; loaded, it has the leader's hash then,
    // follows the rest of the journal to the leader's end, and a core made from it keeps the
    // roster in force.
    let rules = std::sync::Arc::new(rom_match::load_rules().expect("rules"));
    let (world, _, computers) = rom_match::load_match(&first.save, &rules).expect("loads");
    assert_eq!(world.tick(), SAVE_AT);
    assert_eq!(world.curfew_roster(), "tue 21:00-23:00");
    assert_eq!(world.hash(), first.hash_at_save);
    let leader = rom_match::MatchCore::new(world, computers, None);
    assert_eq!(leader.roster().text(), "tue 21:00-23:00");
    let (world, _, _) = rom_match::load_match(&first.save, &rules).expect("loads again");
    let mut loaded = rom_match::MatchCore::follower(world, None);
    for journal in &first.journals[SAVE_AT as usize..] {
        loaded.follow(journal).expect("the loaded world keeps step");
    }
    assert_eq!(loaded.world().hash(), first.hash);
    // The roster counts in the hash: a world that missed the change is out of step.
    let mut missing = settings("tue 22:00-07:00")
        .build()
        .expect("missing")
        .follower();
    for journal in &first.journals[..=10] {
        let mut journal = journal.clone();
        journal
            .entries
            .retain(|e| !matches!(e, Entry::CurfewRoster(_)));
        missing.follow(&journal).expect("applies");
    }
    let mut kept = settings("tue 22:00-07:00")
        .build()
        .expect("kept")
        .follower();
    for journal in &first.journals[..=10] {
        kept.follow(journal).unwrap();
    }
    assert_ne!(missing.world().hash(), kept.world().hash());
    for run in [first, second] {
        let _ = std::fs::remove_dir_all(run.save.parent().unwrap());
    }
}

#[test]
fn a_bad_roster_is_refused_and_the_same_roster_journals_nothing() {
    let mut leader = settings("tue 22:00-07:00").build().unwrap().leader();
    let error = leader
        .apply(Input::CurfewRoster("funday 10:00-11:00".into()))
        .unwrap_err();
    assert!(error.contains("is not a day"), "{error}");
    assert!(
        leader
            .apply(Input::CurfewRoster("daily 00:00-24:00".into()))
            .unwrap_err()
            .contains("whole week")
    );
    // The same roster, spelled otherwise, changes nothing.
    leader
        .apply(Input::CurfewRoster("TUE 22:00-07:00".into()))
        .unwrap();
    let outcome = leader.lead(Vec::new());
    assert!(outcome.journal.entries.is_empty(), "{outcome:?}");
    assert_eq!(leader.world().curfew_roster(), "tue 22:00-07:00");
    // A follower given a roster that does not read is out of step.
    let mut follower = settings("").build().unwrap().follower();
    let bad = Journal {
        tick: 0,
        entries: vec![Entry::CurfewRoster("funday 10:00-11:00".into())],
    };
    assert!(follower.follow(&bad).is_err());
}
