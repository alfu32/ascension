// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 86: a server and headless clients over loopback sockets, in one process.

use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rom_match::Spec;
use rom_net::client::refused_for;
use rom_net::{
    ClientMessage, ClientOptions, ClientReport, Connection, Credential, DisconnectPolicy, Incoming,
    Limits, MatchPlan, RefuseReason, SeatState, Server, ServerConfig, ServerHandle, ServerMessage,
    Status, hello, run_client,
};

/// One networked match at a time: each holds several worlds.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

/// A fresh folder under the build's own temporary folder.
fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("rom-net-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A small universe (one star system) with `humans` seats.
fn plan(humans: u32, style: &str) -> MatchPlan {
    MatchPlan {
        seed: 3,
        style: Some(style.into()),
        humans,
        ..MatchPlan::default()
    }
}

fn config(name: &str, plan: MatchPlan) -> ServerConfig {
    let tag = name.to_owned();
    ServerConfig {
        port: 0,
        state_dir: folder(name).join("server"),
        plan,
        speed: 400,
        autosave: None,
        countdown: Duration::ZERO,
        log: Arc::new(move |line| eprintln!("[{tag} server] {line}")),
        ..ServerConfig::default()
    }
}

fn client(server: &ServerHandle, name: &str, credential: Credential) -> ClientOptions {
    let tag = name.to_owned();
    ClientOptions {
        name: name.into(),
        bot: Some(Spec::default()),
        snapshot_dir: PathBuf::from(env!("CARGO_TARGET_TMPDIR")),
        log: Some(Arc::new(move |line| eprintln!("[{tag}] {line}"))),
        ..ClientOptions::new(&server.local_url(), credential)
    }
}

/// Runs a headless client on its own thread.
fn spawn(options: ClientOptions) -> std::thread::JoinHandle<ClientReport> {
    std::thread::spawn(move || run_client(options).expect("client"))
}

/// Waits until the server's status satisfies `test`.
fn until(server: &ServerHandle, what: &str, test: impl Fn(&Status) -> bool) -> Status {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let status = server.status();
        if test(&status) {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}: {status:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn seat_state(status: &Status, seat: usize) -> SeatState {
    status.seats[seat].state
}

/// Three computer players on three clients play 6,000 ticks of a Cluster in strict lockstep.
fn three_bots(run: &str) -> (Vec<ClientReport>, Status) {
    let mut config = config(run, plan(3, "map.many_worlds"));
    config.wait_for_clients = true;
    config.speed = 10_000;
    config.on_disconnect = DisconnectPolicy::Idle;
    let server = Server::start(config).unwrap();
    let keys = server.add_keys(3, false).unwrap();
    let clients: Vec<_> = keys
        .into_iter()
        .enumerate()
        .map(|(i, key)| {
            spawn(ClientOptions {
                ticks: Some(6_000),
                ..client(&server, &format!("{run} bot {i}"), Credential::Key(key))
            })
        })
        .collect();
    let mut reports: Vec<ClientReport> = clients.into_iter().map(|c| c.join().unwrap()).collect();
    reports.sort_by_key(|r| r.seat);
    let status = until(&server, "every hash compared", |s| s.hash_checks >= 180);
    server.stop();
    (reports, status)
}

#[test]
fn three_bot_clients_stay_in_step_with_the_leader_and_repeat() {
    let _one = one_at_a_time();
    let (first, status) = three_bots("bots-a");
    assert_eq!(status.desyncs, 0, "{status:?}");
    assert_eq!(
        status.hash_checks, 180,
        "60 checks for each of three clients"
    );
    for report in &first {
        assert_eq!(report.tick, 6_000, "{report:?}");
        assert_eq!(report.hashes.len(), 60);
        assert_eq!(report.snapshots, 0);
        assert_eq!(report.desyncs, 0);
        assert!(
            report.orders > 50,
            "the computer player plays: {}",
            report.orders
        );
        assert_eq!(report.hash, first[0].hash);
        assert_eq!(report.hashes, first[0].hashes);
    }
    let (second, status) = three_bots("bots-b");
    assert_eq!(status.desyncs, 0);
    assert_eq!(
        second[0].hash, first[0].hash,
        "run twice, the same final hash"
    );
    assert_eq!(second[0].hashes, first[0].hashes);
    let orders: Vec<u64> = first.iter().map(|r| r.orders).collect();
    assert_eq!(second.iter().map(|r| r.orders).collect::<Vec<_>>(), orders);
}

#[test]
fn a_key_admits_once_and_failures_are_slowed() {
    let _one = one_at_a_time();
    let mut config = config("keys", plan(2, "map.solar"));
    config.limits = Limits {
        slowdown: Duration::from_millis(600),
        ..Limits::default()
    };
    let server = Server::start(config).unwrap();
    let url = server.local_url();
    let keys = server.add_keys(3, false).unwrap();
    let key = |i: usize| Credential::Key(keys[i].clone());
    let (first, ada) = hello(&url, &key(0), "Ada").unwrap();
    assert_eq!(ada.seat, 0);
    assert_eq!(ada.seat_token.len(), 48);
    let used = hello(&url, &key(0), "Eve").err().unwrap();
    assert!(refused_for(&used, RefuseReason::KeyUsed), "{used}");
    for _ in 0..2 {
        let unknown = hello(&url, &Credential::Key("AAAA-BBBB".into()), "Eve")
            .err()
            .unwrap();
        assert!(refused_for(&unknown, RefuseReason::UnknownKey), "{unknown}");
    }
    // Three failures: even a good key waits now.
    let slowed = hello(&url, &key(1), "Bob").err().unwrap();
    assert!(
        refused_for(&slowed, RefuseReason::TooManyAttempts),
        "{slowed}"
    );
    std::thread::sleep(Duration::from_millis(700));
    let (_second, welcome) = hello(&url, &key(1), "Bob").unwrap();
    assert_eq!(welcome.seat, 1);
    // Both seats are taken: the third key is refused and stays unused.
    let full = hello(&url, &key(2), "Cy").err().unwrap();
    assert!(refused_for(&full, RefuseReason::MatchFull), "{full}");
    let counts = server.key_counts().unwrap();
    assert_eq!((counts.unused, counts.used), (1, 2));
    // The seat token rejoins the seat; the old connection is told and closed.
    let (_again, rejoined) = hello(&url, &Credential::Token(ada.seat_token), "Ada").unwrap();
    assert_eq!(rejoined.seat, 0);
    let bye = wait_for(&first, |m| matches!(m, ServerMessage::Bye { .. }));
    assert!(bye.is_some(), "the replaced connection is told");
    let unknown = hello(&url, &Credential::Token("NOPE".into()), "Eve")
        .err()
        .unwrap();
    assert!(
        refused_for(&unknown, RefuseReason::UnknownToken),
        "{unknown}"
    );
    server.stop();
}

/// Reads messages until one matches.
fn wait_for(
    connection: &Connection,
    test: impl Fn(&ServerMessage) -> bool,
) -> Option<ServerMessage> {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        match connection.recv_timeout(Duration::from_millis(100)) {
            Some(Incoming::Message(message)) if test(&message) => return Some(*message),
            Some(Incoming::Closed(_)) => return None,
            _ => {}
        }
    }
    None
}

#[test]
fn a_version_or_rules_mismatch_is_refused_with_both_named() {
    let _one = one_at_a_time();
    let server = Server::start(config("versions", plan(1, "map.solar"))).unwrap();
    let key = server.add_keys(1, false).unwrap().remove(0);
    let ask = |version: &str, rules: &str| {
        let connection = Connection::open(&server.local_url()).unwrap();
        connection.send(&ClientMessage::Hello {
            protocol: rom_net::PROTOCOL,
            version: version.into(),
            rules: rules.into(),
            name: "Old".into(),
            key: Some(key.clone()),
            seat_token: None,
            seat: None,
            password: None,
        });
        wait_for(&connection, |m| matches!(m, ServerMessage::Refused { .. })).expect("refused")
    };
    let rules = rom_net::protocol::rules();
    let ServerMessage::Refused { reason, detail } = ask("0.0.1", &rules) else {
        unreachable!()
    };
    assert_eq!(reason, RefuseReason::VersionMismatch);
    assert_eq!(
        detail,
        format!("different version: server {}, you 0.0.1", rom_net::VERSION)
    );
    let ServerMessage::Refused { reason, detail } = ask(rom_net::VERSION, "0123456789abcdef")
    else {
        unreachable!()
    };
    assert_eq!(reason, RefuseReason::RulesMismatch);
    assert!(
        detail.contains(&rules) && detail.contains("0123456789abcdef"),
        "{detail}"
    );
    // A mismatch does not use the key.
    assert_eq!(server.key_counts().unwrap().unused, 1);
    server.stop();
}

#[test]
fn pause_then_computer_waits_rejoins_and_takes_over() {
    let _one = one_at_a_time();
    let mut config = config("pause-policy", plan(1, "map.solar"));
    config.wait = Duration::from_millis(1_500);
    let server = Server::start(config).unwrap();
    let key = server.add_keys(1, false).unwrap().remove(0);
    let first = spawn(ClientOptions {
        ticks: Some(300),
        ..client(&server, "Ada", Credential::Key(key))
    })
    .join()
    .unwrap();
    // Gone: the match waits for her.
    let status = until(&server, "waiting", |s| {
        seat_state(s, 0) == SeatState::Waiting
    });
    assert!(
        !status.running && status.waiting_for == ["Ada"],
        "{status:?}"
    );
    let tick = status.tick;
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(server.status().tick, tick, "paused while waiting");
    // Back within the wait: a snapshot, then in step.
    let token = Credential::Token(first.seat_token.clone());
    let second = spawn(ClientOptions {
        ticks: Some(tick + 300),
        ..client(&server, "Ada", token.clone())
    })
    .join()
    .unwrap();
    assert_eq!(second.seat, 0);
    assert_eq!(second.snapshots, 1, "{second:?}");
    assert!(second.hashes.len() >= 2);
    // Gone for longer than the wait: a computer plays the seat and the match goes on.
    until(&server, "waiting again", |s| {
        seat_state(s, 0) == SeatState::Waiting
    });
    let status = until(&server, "a computer", |s| {
        seat_state(s, 0) == SeatState::Computer
    });
    assert!(status.running, "{status:?}");
    let at = status.tick;
    until(&server, "the match going on", |s| s.tick > at + 40);
    // Back again: the computer leaves the seat to her.
    let third = spawn(ClientOptions {
        ticks: Some(server.status().tick + 200),
        ..client(&server, "Ada", token)
    })
    .join()
    .unwrap();
    assert_eq!(third.snapshots, 1);
    let status = server.status();
    assert_eq!(status.desyncs, 0, "{status:?}");
    assert!(status.hash_checks >= 5, "{status:?}");
    server.stop();
}

/// `idle` keeps playing with the seat silent; `computer` takes over at once.
fn other_policy(policy: DisconnectPolicy, expected: SeatState) {
    let mut config = config(&format!("{}-policy", policy.key()), plan(1, "map.solar"));
    config.on_disconnect = policy;
    let server = Server::start(config).unwrap();
    let key = server.add_keys(1, false).unwrap().remove(0);
    let first = spawn(ClientOptions {
        ticks: Some(200),
        ..client(&server, "Ada", Credential::Key(key))
    })
    .join()
    .unwrap();
    let status = until(&server, "the policy", |s| seat_state(s, 0) == expected);
    assert!(status.running, "{status:?}");
    let at = status.tick;
    until(&server, "the match going on", |s| s.tick > at + 40);
    let back = spawn(ClientOptions {
        ticks: Some(server.status().tick + 200),
        ..client(&server, "Ada", Credential::Token(first.seat_token))
    })
    .join()
    .unwrap();
    assert_eq!(back.snapshots, 1);
    let status = server.status();
    assert_eq!(status.desyncs, 0, "{status:?}");
    assert!(status.hash_checks >= 3, "{status:?}");
    server.stop();
}

#[test]
fn idle_and_computer_policies_keep_the_match_going() {
    let _one = one_at_a_time();
    other_policy(DisconnectPolicy::Idle, SeatState::Idle);
    other_policy(DisconnectPolicy::Computer, SeatState::Computer);
}

#[test]
fn a_corrupted_client_is_detected_and_resynced() {
    let _one = one_at_a_time();
    let server = Server::start(config("corrupt", plan(1, "map.solar"))).unwrap();
    let key = server.add_keys(1, false).unwrap().remove(0);
    let report = spawn(ClientOptions {
        ticks: Some(800),
        corrupt_at: Some(250),
        ..client(&server, "Mallory", Credential::Key(key))
    })
    .join()
    .unwrap();
    let status = until(&server, "the last hash", |s| s.hash_checks >= 8);
    assert_eq!(status.desyncs, 1, "detected at the next hash: {status:?}");
    assert_eq!(report.snapshots, 1, "{report:?}");
    assert_eq!(status.snapshots_sent, 1);
    server.stop();
}

#[test]
fn anyone_pauses_anyone_resumes_only_the_host_sets_the_speed() {
    let _one = one_at_a_time();
    let server = Server::start(config("pause", plan(2, "map.solar"))).unwrap();
    let host_key = server.add_keys(1, true).unwrap().remove(0);
    let key = server.add_keys(1, false).unwrap().remove(0);
    // Bob only holds a seat and talks; he does not build the world.
    let (bob, welcome) = hello(&server.local_url(), &Credential::Key(key), "Bob").unwrap();
    assert!(!welcome.host);
    bob.send(&ClientMessage::Ready { ready: true });
    let ada = spawn(ClientOptions {
        ticks: Some(400),
        actions: vec![
            (100, ClientMessage::Pause),
            (200, ClientMessage::Speed { pct: 250 }),
        ],
        ..client(&server, "Ada", Credential::Key(host_key))
    });
    let paused = wait_for(&bob, |m| matches!(m, ServerMessage::Pause { .. })).expect("pause");
    assert_eq!(paused, ServerMessage::Pause { by: "Ada".into() });
    let status = until(&server, "paused", |s| !s.running);
    assert_eq!(status.paused_by.as_deref(), Some("Ada"));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(server.status().tick, status.tick, "everyone stopped");
    bob.send(&ClientMessage::Speed { pct: 300 });
    let denied = wait_for(&bob, |m| matches!(m, ServerMessage::Denied { .. })).expect("denied");
    assert_eq!(
        denied,
        ServerMessage::Denied {
            action: "Speed".into(),
            reason: "only the host sets the speed".into()
        }
    );
    bob.send(&ClientMessage::Resume);
    let report = ada.join().unwrap();
    assert!(report.host);
    for event in ["paused by Ada", "resumed by Bob", "speed 250 % by Ada"] {
        assert!(
            report.events.iter().any(|e| e == event),
            "{event}: {:?}",
            report.events
        );
    }
    assert_eq!(server.status().speed, 250);
    server.stop();
}

#[test]
fn a_stopped_server_resumes_the_match_and_its_seat_tokens() {
    let _one = one_at_a_time();
    let mut config = config("resume", plan(1, "map.solar"));
    let state_dir = config.state_dir.clone();
    config.wait = Duration::from_secs(60);
    let server = Server::start(config.clone()).unwrap();
    let key = server.add_keys(1, false).unwrap().remove(0);
    let first = spawn(ClientOptions {
        ticks: Some(300),
        ..client(&server, "Ada", Credential::Key(key))
    })
    .join()
    .unwrap();
    let stopped_at = until(&server, "waiting", |s| {
        seat_state(s, 0) == SeatState::Waiting
    })
    .tick;
    server.stop();
    assert!(state_dir.join("saves/autosave.rom").exists());
    let resumed = Server::start(ServerConfig {
        resume: true,
        // The plan is ignored: the stored match comes back.
        plan: plan(3, "map.many_worlds"),
        ..config
    })
    .unwrap();
    let status = resumed.status();
    assert_eq!(status.phase, "playing");
    assert_eq!(status.tick, stopped_at);
    assert_eq!(status.seats.len(), 1);
    assert_eq!(
        seat_state(&status, 0),
        SeatState::Waiting,
        "waiting for Ada"
    );
    let back = spawn(ClientOptions {
        ticks: Some(stopped_at + 300),
        ..client(&resumed, "Ada", Credential::Token(first.seat_token))
    })
    .join()
    .unwrap();
    assert_eq!(back.seat, 0);
    assert_eq!(back.snapshots, 1);
    assert_eq!(back.tick, stopped_at + 300);
    let status = until(&resumed, "the hashes", |s| s.hash_checks >= 3);
    assert_eq!(status.desyncs, 0, "{status:?}");
    resumed.stop();
}

#[test]
fn the_status_page_answers_json() {
    let _one = one_at_a_time();
    let server = Server::start(config("status", plan(2, "map.solar"))).unwrap();
    server.add_keys(2, false).unwrap();
    let url = rom_net::ServerUrl::parse(&server.local_url()).unwrap();
    let status = rom_net::server::fetch_status(&url).unwrap();
    assert_eq!(status.game, "ascension");
    assert_eq!(status.version, rom_net::VERSION);
    assert_eq!(status.phase, "lobby");
    assert_eq!(status.seats.len(), 2);
    // Anything else is not found; a stopped server no longer answers.
    use std::io::{Read, Write};
    let mut stream = TcpStream::connect(server.addr()).unwrap();
    write!(stream, "GET /nothing HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut text = String::new();
    stream.read_to_string(&mut text).unwrap();
    assert!(text.starts_with("HTTP/1.1 404"), "{text}");
    let addr = server.addr();
    server.stop();
    assert!(TcpStream::connect(addr).is_err());
}

/// Task 117: the only human is defeated by a computer (a scene of marines beside its city); the
/// leader and the follower reach the end at the same tick, the server goes to the finished phase,
/// stops stepping, ranks the players in `/status` and writes `report.json`.
#[test]
fn the_match_ends_when_no_human_is_left() {
    let _one = one_at_a_time();
    let mut script = String::new();
    for (dx, dy) in [
        (-5, 0),
        (5, 0),
        (0, 5),
        (0, -5),
        (-4, 4),
        (4, 4),
        (-4, -4),
        (4, -4),
    ] {
        for _ in 0..3 {
            script.push_str(&format!("0 place 2 unit.marine @{dx},{dy}\n"));
        }
    }
    let mut config = config(
        "ended",
        MatchPlan {
            ai: vec![Spec::parse("balanced:easiest").unwrap()],
            script,
            // The marines hold the person's capital: defeat under the capital rule.
            elimination: Some("capital".into()),
            ..plan(1, "map.solar")
        },
    );
    config.wait_for_clients = true;
    config.speed = 10_000;
    let state = config.state_dir.clone();
    let server = Server::start(config).unwrap();
    let key = server.add_keys(1, true).unwrap().remove(0);
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let person = spawn(ClientOptions {
        bot: None,
        stop: Some(Arc::clone(&stop)),
        ..client(&server, "ended person", Credential::Key(key))
    });
    let status = until(&server, "the end of the match", |s| s.phase == "finished");
    assert_eq!(status.end_reason.as_deref(), Some("no_human_left"));
    let end = status.end_tick.unwrap();
    assert_eq!(status.ranking.len(), 2, "{:?}", status.ranking);
    // The leader stops at the end: nobody is left to keep playing.
    std::thread::sleep(Duration::from_millis(500));
    let later = server.status();
    assert!(!later.running);
    assert_eq!(later.tick, end);
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(state.join("report.json")).unwrap()).unwrap();
    assert_eq!(report["end"]["tick"], end);
    assert_eq!(report["end"]["reason"], "no_human_left");
    assert_eq!(report["players"].as_array().unwrap().len(), 2);
    let defeated = report["players"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["player"] == 1)
        .unwrap();
    assert_eq!(defeated["standing"], "defeated");
    assert_eq!(defeated["human"], true);
    assert_eq!(defeated["defeated_by"], 2);
    // The follower stands at the leader's end tick and found the same end.
    let deadline = Instant::now() + Duration::from_secs(30);
    while server.status().hash_checks == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(500));
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    let followed = person.join().unwrap();
    assert_eq!(followed.tick, end, "{followed:?}");
    assert_eq!(followed.end_tick, Some(end));
    assert_eq!(server.status().desyncs, 0);
    assert_eq!(server.status().phase, "finished");
    server.stop();
}

/// Task 158: a server whose plan turns the city area off sets up every machine's world with it:
/// the client's hashes (which include the option) agree with the leader's, run twice alike.
#[test]
fn the_city_area_option_reaches_every_machine() {
    let _one = one_at_a_time();
    let run = |name: &str| {
        let mut config = config(
            name,
            MatchPlan {
                city_area: Some("off".into()),
                ..plan(1, "map.solar")
            },
        );
        config.wait_for_clients = true;
        config.speed = 10_000;
        let server = Server::start(config).unwrap();
        let key = server.add_keys(1, false).unwrap().remove(0);
        let report = spawn(ClientOptions {
            ticks: Some(600),
            ..client(&server, name, Credential::Key(key))
        })
        .join()
        .unwrap();
        let status = until(&server, "the hashes", |s| s.hash_checks >= 5);
        server.stop();
        assert_eq!(report.tick, 600, "{report:?}");
        assert_eq!((report.desyncs, report.snapshots), (0, 0), "{report:?}");
        assert_eq!(status.desyncs, 0, "{status:?}");
        report.hash
    };
    assert_eq!(run("city-area-a"), run("city-area-b"));
}

/// Task 159: a server whose plan slows the economy sets up every machine's world with it: the
/// client's hashes (which include the pace) agree with the leader's, run twice alike, and differ
/// from a match at the usual pace.
#[test]
fn the_economy_pace_reaches_every_machine() {
    let _one = one_at_a_time();
    let run = |name: &str, pace: rom_sim::EconomyPace| {
        let mut config = config(
            name,
            MatchPlan {
                pace,
                ..plan(1, "map.solar")
            },
        );
        config.wait_for_clients = true;
        config.speed = 10_000;
        let server = Server::start(config).unwrap();
        let key = server.add_keys(1, false).unwrap().remove(0);
        let report = spawn(ClientOptions {
            ticks: Some(600),
            ..client(&server, name, Credential::Key(key))
        })
        .join()
        .unwrap();
        let status = until(&server, "the hashes", |s| s.hash_checks >= 5);
        server.stop();
        assert_eq!(report.tick, 600, "{report:?}");
        assert_eq!((report.desyncs, report.snapshots), (0, 0), "{report:?}");
        assert_eq!(status.desyncs, 0, "{status:?}");
        report.hash
    };
    let slow = rom_sim::EconomyPace {
        gather_rate: 2,
        research_time: 2000,
    };
    let first = run("pace-a", slow);
    assert_eq!(run("pace-b", slow), first);
    assert_ne!(run("pace-usual", rom_sim::EconomyPace::default()), first);
}

/// Task 184: a server whose plan has a curfew roster switches the curfew by its clock at the
/// start of the match; the switch reaches the client in the journal, which stays in step, and
/// the status page shows the roster and the curfew in force.
#[test]
fn the_curfew_reaches_every_machine() {
    let _one = one_at_a_time();
    // Today and tomorrow, whole days: in force whenever the test runs.
    let days = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    let today = (rom_match::curfew::utc_now().div_euclid(86_400) + 3).rem_euclid(7) as usize;
    let roster = format!(
        "{} 00:00-24:00; {} 00:00-24:00",
        days[today],
        days[(today + 1) % 7]
    );
    let mut config = config(
        "curfew",
        MatchPlan {
            curfew: rom_match::Roster::parse(&roster).unwrap(),
            ..plan(1, "map.solar")
        },
    );
    config.wait_for_clients = true;
    config.speed = 10_000;
    let server = Server::start(config).unwrap();
    let key = server.add_keys(1, false).unwrap().remove(0);
    let report = spawn(ClientOptions {
        ticks: Some(600),
        ..client(&server, "curfew", Credential::Key(key))
    })
    .join()
    .unwrap();
    let status = until(&server, "the hashes", |s| s.hash_checks >= 5);
    server.stop();
    assert_eq!(report.tick, 600, "{report:?}");
    assert_eq!((report.desyncs, report.snapshots), (0, 0), "{report:?}");
    assert_eq!(status.desyncs, 0, "{status:?}");
    assert_eq!(status.curfew, roster);
    assert!(status.curfew_on, "{status:?}");
}

/// Task 195: the plan's teams reach the lobby; a person picks a team there until the host
/// locks the teams, and the status shows every seat's team.
#[test]
fn the_lobby_carries_a_players_team_choice() {
    let _one = one_at_a_time();
    let server = Server::start(config(
        "teams",
        MatchPlan {
            teams: vec![0, 0, 2],
            ai: vec![Spec::default()],
            ..plan(2, "map.solar")
        },
    ))
    .unwrap();
    let host_key = server.add_keys(1, true).unwrap().remove(0);
    let key = server.add_keys(1, false).unwrap().remove(0);
    let (ada, _) = hello(&server.local_url(), &Credential::Key(host_key), "Ada").unwrap();
    let (bob, _) = hello(&server.local_url(), &Credential::Key(key), "Bob").unwrap();
    let teams = |lobby: &rom_net::Lobby| lobby.seats.iter().map(|s| s.team).collect::<Vec<_>>();
    bob.send(&ClientMessage::Team { team: 2 });
    let lobby = wait_for(
        &bob,
        |m| matches!(m, ServerMessage::Lobby(l) if teams(l) == [0, 2, 2]),
    );
    let Some(ServerMessage::Lobby(lobby)) = lobby else {
        panic!("Bob's team never reached the lobby");
    };
    assert_eq!(lobby.settings.teams, [0, 2, 2]);
    assert!(!lobby.teams_locked);
    // Only the host locks; then nobody changes a team, until it is unlocked.
    bob.send(&ClientMessage::LockTeams { locked: true });
    let denied = wait_for(&bob, |m| matches!(m, ServerMessage::Denied { .. }));
    assert_eq!(
        denied,
        Some(ServerMessage::Denied {
            action: "LockTeams".into(),
            reason: "only the host locks the teams".into()
        })
    );
    ada.send(&ClientMessage::LockTeams { locked: true });
    assert!(
        wait_for(
            &bob,
            |m| matches!(m, ServerMessage::Lobby(l) if l.teams_locked)
        )
        .is_some()
    );
    bob.send(&ClientMessage::Team { team: 1 });
    let denied = wait_for(&bob, |m| matches!(m, ServerMessage::Denied { .. }));
    assert_eq!(
        denied,
        Some(ServerMessage::Denied {
            action: "Team".into(),
            reason: "the host locked the teams".into()
        })
    );
    ada.send(&ClientMessage::LockTeams { locked: false });
    ada.send(&ClientMessage::Team { team: 1 });
    let status = until(&server, "Ada's team", |s| {
        s.seats.iter().map(|seat| seat.team).collect::<Vec<_>>() == [1, 2, 2]
    });
    assert!(status.seats[0].host);
    ada.send(&ClientMessage::Team { team: 9 });
    assert!(wait_for(&ada, |m| matches!(m, ServerMessage::Denied { .. })).is_some());
    server.stop();
}

/// Task 238: a drop-in server starts its match with nobody connected; people drop in at any
/// moment, pick a free seat and keep it; the admin frees a seat only after its person has been
/// away long enough; a vacated seat is taken back by its old token while still free; a full
/// match refuses the next person.
#[test]
fn a_drop_in_match_starts_at_once_and_people_take_free_seats() {
    let _one = one_at_a_time();
    let mut config = config(
        "drop-in",
        MatchPlan {
            drop_in: true,
            ..plan(2, "map.solar")
        },
    );
    config.on_disconnect = DisconnectPolicy::Computer;
    config.seat_free_after = 200;
    let state_dir = config.state_dir.clone();
    let server = Server::start(config.clone()).unwrap();
    // No lobby: the match plays with nobody connected.
    let status = until(&server, "600 ticks with nobody", |s| s.tick >= 600);
    assert_eq!(status.phase, "playing");
    assert!(status.running && status.drop_in, "{status:?}");
    assert_eq!(
        (status.connections, status.free_seats),
        (0, 2),
        "{status:?}"
    );
    assert!(
        status
            .seats
            .iter()
            .all(|s| s.state == SeatState::Computer && s.free),
        "{status:?}"
    );
    let keys = server.add_keys(5, false).unwrap();
    let ahead = |n: u64| Some(server.status().tick + n);
    // Ada drops in: two free seats are offered, she picks the second and plays in step.
    let ada = spawn(ClientOptions {
        seat: Some(1),
        ticks: ahead(300),
        ..client(&server, "Ada", Credential::Key(keys[0].clone()))
    })
    .join()
    .unwrap();
    assert_eq!(ada.offered, [0, 1], "{ada:?}");
    assert_eq!(ada.seat, 1);
    assert_eq!(ada.snapshots, 1, "a match under way comes as a snapshot");
    assert!(ada.hashes.len() >= 2, "{ada:?}");
    assert!(
        ada.events.iter().any(|e| e.contains("Ada joins as")),
        "{:?}",
        ada.events
    );
    // She left: the seat stays hers, a computer plays it, and it is not offered.
    let status = until(&server, "Ada's seat held", |s| {
        s.seats[1].state == SeatState::Computer && s.seats[1].away_ticks.is_some()
    });
    assert!(
        !status.seats[1].free && status.free_seats == 1,
        "{status:?}"
    );
    assert_eq!(status.seats[1].name, "Ada");
    // Too soon to free it: refused with the time still to wait.
    let early = server.free_seat(1).unwrap_err();
    assert!(early.contains("may be freed in"), "{early}");
    until(&server, "Ada away long enough", |s| {
        s.seats[1].away_ticks.is_some_and(|t| t >= 200)
    });
    let freed = server.free_seat(1).unwrap();
    assert!(freed.contains("free to take"), "{freed}");
    until(&server, "Ada's seat free", |s| {
        s.seats[1].free && s.free_seats == 2 && s.seats[1].away_ticks.is_none()
    });
    // Bo takes the seat the admin freed; Ada's token no longer holds it.
    let bo = spawn(ClientOptions {
        seat: Some(1),
        ticks: ahead(200),
        ..client(&server, "Bo", Credential::Key(keys[1].clone()))
    })
    .join()
    .unwrap();
    assert_eq!(bo.seat, 1);
    let refused = hello(
        &server.local_url(),
        &Credential::Token(ada.seat_token.clone()),
        "Ada",
    )
    .err()
    .expect("Ada's seat is Bo's now");
    assert!(refused_for(&refused, RefuseReason::SeatTaken), "{refused}");
    // Cy takes the one free seat (no pick) and leaves it at once.
    let leave_at = server.status().tick + 150;
    let cy = spawn(ClientOptions {
        ticks: Some(leave_at + 1_000),
        actions: vec![(leave_at, ClientMessage::Vacate)],
        ..client(&server, "Cy", Credential::Key(keys[2].clone()))
    })
    .join()
    .unwrap();
    assert_eq!(cy.seat, 0);
    assert!(cy.offered.is_empty(), "one free seat: no pick");
    assert!(cy.ended.contains("you left your seat"), "{cy:?}");
    let status = until(&server, "Cy's seat free", |s| s.seats[0].free);
    assert_eq!(status.seats[0].state, SeatState::Computer);
    // While still free, Cy's token takes it back; Cy leaves it again.
    let again_at = server.status().tick + 150;
    let back = spawn(ClientOptions {
        ticks: Some(again_at + 1_000),
        actions: vec![(again_at, ClientMessage::Vacate)],
        ..client(&server, "Cy", Credential::Token(cy.seat_token.clone()))
    })
    .join()
    .unwrap();
    assert_eq!(back.seat, 0, "{back:?}");
    assert!(back.ended.contains("you left your seat"), "{back:?}");
    until(&server, "Cy's seat free again", |s| s.seats[0].free);
    // Di takes it; from then on Cy's token is refused.
    let di = spawn(ClientOptions {
        ticks: ahead(200),
        ..client(&server, "Di", Credential::Key(keys[3].clone()))
    })
    .join()
    .unwrap();
    assert_eq!(di.seat, 0);
    let refused = hello(&server.local_url(), &Credential::Token(cy.seat_token), "Cy")
        .err()
        .expect("Cy's seat is Di's now");
    assert!(refused_for(&refused, RefuseReason::SeatTaken), "{refused}");
    // Every seat taken: the next person is refused, and the key stays unused.
    let full = hello(&server.local_url(), &Credential::Key(keys[4].clone()), "Ed")
        .err()
        .expect("match full");
    assert!(refused_for(&full, RefuseReason::MatchFull), "{full}");
    assert!(full.to_string().contains("match full"), "{full}");
    let status = until(&server, "every hash in", |s| s.hash_checks >= 6);
    assert_eq!(status.free_seats, 0, "{status:?}");
    assert_eq!(status.desyncs, 0, "{status:?}");
    assert!(status.hash_checks >= 6, "{status:?}");
    assert_eq!(server.key_counts().unwrap().unused, 1);
    server.stop();
    // A restart keeps the drop-in match, its seats and their tokens.
    let resumed = Server::start(ServerConfig {
        resume: true,
        plan: plan(3, "map.many_worlds"),
        ..config
    })
    .unwrap();
    let status = resumed.status();
    assert!(status.drop_in && status.phase == "playing", "{status:?}");
    assert_eq!(
        (status.seats[0].name.as_str(), status.seats[1].name.as_str()),
        ("Di", "Bo")
    );
    assert_eq!(status.free_seats, 0);
    resumed.stop();
    assert!(state_dir.join("saves/autosave.rom").exists());
}

/// Task 260: an open world starts with nobody and nothing in its free slots; a person who drops
/// in gets a start, everyone else sees it in step; an away person's side stays idle; a defeated
/// person is ejected and the slot is offered again, fresh; the world goes on with nobody in it.
#[test]
fn an_open_world_wakes_slots_idles_the_away_and_ejects_the_defeated() {
    let _one = one_at_a_time();
    // The computer (player four) is another race than slot one, so its marines, placed around
    // slot one's planned site, cannot walk home; it is allied with slot one until slot one
    // leaves the team.
    let rules = rom_match::load_rules().unwrap();
    let mut factions: Vec<String> = rom_match::default_factions(&rules, 4)
        .into_iter()
        .map(|f| rules.key(f).to_owned())
        .collect();
    factions[3] = factions[1].clone();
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
            script.push_str(&format!("0 place 4 unit.marine @{dx},{dy}\n"));
        }
    }
    let mut config = config(
        "open-world",
        MatchPlan {
            open_world: true,
            ai: vec![Spec::parse("balanced:easiest").unwrap()],
            factions,
            teams: vec![1, 0, 0, 1],
            script,
            ..plan(3, "map.solar")
        },
    );
    config.speed = 2_000;
    let server = Server::start(config).unwrap();
    let status = until(&server, "600 ticks with nobody", |s| s.tick >= 600);
    assert!(
        status.running && status.open_world && status.drop_in,
        "{status:?}"
    );
    assert_eq!(
        (status.connections, status.free_seats, status.active_players),
        (0, 3, 1),
        "{status:?}"
    );
    assert!(
        status.seats[..3]
            .iter()
            .all(|s| s.state == SeatState::Open && s.free),
        "{status:?}"
    );
    let keys = server.add_keys(4, false).unwrap();
    // Bo takes slot two and watches.
    let bo_until = server.status().tick + 12_000;
    let bo = spawn(ClientOptions {
        seat: Some(1),
        bot: None,
        ticks: Some(bo_until),
        ..client(&server, "Bo", Credential::Key(keys[1].clone()))
    });
    until(&server, "Bo in the world", |s| {
        s.seats[1].state == SeatState::Connected && s.active_players == 2
    });
    // Ada drops in on slot one: offered the two free slots, both fresh; she gets a start.
    let ada = spawn(ClientOptions {
        seat: Some(0),
        ticks: Some(server.status().tick + 300),
        ..client(&server, "Ada", Credential::Key(keys[0].clone()))
    })
    .join()
    .unwrap();
    assert_eq!(ada.seat, 0, "{ada:?}");
    assert_eq!(ada.offered, [0, 2], "{ada:?}");
    assert!(
        ada.offered_seats
            .iter()
            .all(|s| s.fresh && !s.home.is_empty())
    );
    assert!(
        ada.events
            .iter()
            .any(|e| e.contains("Ada enters the world as")),
        "{:?}",
        ada.events
    );
    assert!(ada.owned.iter().any(|&(p, n)| p == 1 && n > 0), "{ada:?}");
    // She left: her slot is idle, nothing plays it. (Her client ran behind the server: the
    // leader's tick tells when she went.)
    let status = until(&server, "Ada's slot idle", |s| {
        s.seats[0].state == SeatState::Idle
    });
    let ada_left = status.tick;
    assert!(
        !status.seats[0].free && status.free_seats == 1,
        "{status:?}"
    );
    let bo = bo.join().unwrap();
    assert!(bo.tick >= ada_left + 6_000, "{bo:?}");
    assert_eq!(bo.desyncs, 0, "{bo:?}");
    assert!(
        bo.owned_first.iter().all(|&(p, n)| p == 4 || n == 0),
        "nobody but the computer holds anything before the first person: {bo:?}"
    );
    assert!(bo.owned.iter().any(|&(p, n)| p == 1 && n > 0), "{bo:?}");
    assert!(bo.owned.iter().any(|&(p, n)| p == 2 && n > 0), "{bo:?}");
    let idle: Vec<_> = bo
        .others_orders
        .iter()
        .filter(|&&(tick, player)| player == 1 && tick > ada_left + 20)
        .collect();
    assert!(idle.is_empty(), "orders for the away player: {idle:?}");
    // Ada comes back with her token and leaves her team: the computer's marines around her
    // town turn on it, she is defeated, told so and sent away.
    let back_at = server.status().tick + 50;
    let leave = rom_net::WireCommand {
        player: 1,
        executor: 0,
        kind: "leave_team".into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    };
    let back = spawn(ClientOptions {
        bot: None,
        ticks: Some(back_at + 12_000),
        actions: vec![(
            back_at,
            ClientMessage::Order {
                seq: 1,
                command: leave,
            },
        )],
        ..client(&server, "Ada", Credential::Token(ada.seat_token.clone()))
    })
    .join()
    .unwrap();
    assert_eq!(back.seat, 0, "{back:?}");
    assert!(
        back.ended
            .contains("You were defeated. Your slot is open again."),
        "{back:?}"
    );
    let status = until(&server, "slot one open again", |s| {
        s.seats[0].state == SeatState::Open && s.seats[0].free
    });
    assert_eq!(status.free_seats, 2, "{status:?}");
    // Her token no longer holds it.
    let refused = hello(
        &server.local_url(),
        &Credential::Token(ada.seat_token.clone()),
        "Ada",
    )
    .err()
    .expect("Ada's slot was reset");
    assert!(
        refused_for(&refused, RefuseReason::UnknownToken),
        "{refused}"
    );
    // Cy takes it: fresh, a new start.
    let cy = spawn(ClientOptions {
        seat: Some(0),
        bot: None,
        ticks: Some(server.status().tick + 300),
        ..client(&server, "Cy", Credential::Key(keys[2].clone()))
    })
    .join()
    .unwrap();
    assert_eq!(cy.seat, 0, "{cy:?}");
    assert!(
        cy.offered_seats.iter().any(|s| s.seat == 0 && s.fresh),
        "{cy:?}"
    );
    assert!(
        cy.owned_first.iter().any(|&(p, n)| p == 1 && n == 0),
        "{cy:?}"
    );
    assert!(cy.owned.iter().any(|&(p, n)| p == 1 && n > 0), "{cy:?}");
    // Every person has left: the world goes on.
    let gone = until(&server, "everyone gone", |s| s.connections == 0).tick;
    let status = until(&server, "the world going on", |s| s.tick >= gone + 600);
    assert!(status.running && status.end_tick.is_none(), "{status:?}");
    assert_eq!(status.phase, "playing");
    assert_eq!(status.desyncs, 0, "{status:?}");
    server.stop();
}

/// Task 263: an open world admits people without a key and its seat token brings them back;
/// names follow the rules; a third slot from one address is refused; a kicked person keeps the
/// seat; a banned token and address are refused, also after a restart; a password server wants
/// its password and limits wrong ones; a key server still refuses a keyless `Hello`.
#[test]
fn open_admission_limits_names_bans_and_passwords() {
    let _one = one_at_a_time();
    let mut first = config(
        "open-admission",
        MatchPlan {
            open_world: true,
            ..plan(4, "map.solar")
        },
    );
    // Every test connection comes from this machine: the ban's refusals must not turn into
    // "too many attempts".
    first.limits = Limits {
        failures_allowed: 1_000,
        ..Limits::default()
    };
    let again = ServerConfig {
        resume: true,
        ..first.clone()
    };
    let server = Server::start(first).unwrap();
    let url = server.local_url();
    let status = until(&server, "the world under way", |s| s.phase == "playing");
    assert_eq!(
        (status.admission.as_str(), status.slots_per_address),
        ("open", 2),
        "an open world is open by default"
    );
    // No key: a free slot, and a seat token.
    let (ada_link, ada) = hello(&url, &Credential::Open, " Ada ").unwrap();
    assert!(!ada.seat_token.is_empty());
    until(&server, "Ada in the world", |s| {
        s.seats[ada.seat as usize].state == SeatState::Connected
    });
    // Names: taken (case ignored), reserved, empty, too long.
    for (name, reason) in [
        ("ada", RefuseReason::NameTaken),
        ("Admin", RefuseReason::NameNotAllowed),
        ("HOST", RefuseReason::NameNotAllowed),
        ("  ", RefuseReason::NameNotAllowed),
        ("abcdefghijklmnopqrstuvwxy", RefuseReason::NameNotAllowed),
    ] {
        let refused = hello(&url, &Credential::Open, name).err().expect("refused");
        assert!(refused_for(&refused, reason), "{name:?}: {refused}");
    }
    // Ada leaves and comes back with her token: the same slot.
    ada_link.close();
    until(&server, "Ada away", |s| {
        !s.seats[ada.seat as usize].connected
    });
    let (ada_link, back) = hello(&url, &Credential::Token(ada.seat_token.clone()), "Ada").unwrap();
    assert_eq!(back.seat, ada.seat);
    // A second slot from this address, then a third is refused with the reason.
    let (bo_link, bo) = hello(&url, &Credential::Open, "Bo").unwrap();
    assert_ne!(bo.seat, ada.seat);
    let third = hello(&url, &Credential::Open, "Cy")
        .err()
        .expect("a third slot from one address");
    assert!(refused_for(&third, RefuseReason::TooManySlots), "{third}");
    assert!(
        third
            .to_string()
            .contains("too many slots from your address"),
        "{third}"
    );
    // A kick ends Ada's session; the seat stays hers.
    let text = server.kick(ada.seat).unwrap();
    assert!(text.contains("stays theirs"), "{text}");
    let bye = wait_for(&ada_link, |m| matches!(m, ServerMessage::Bye { .. }));
    assert!(
        matches!(&bye, Some(ServerMessage::Bye { reason }) if reason.contains("ended your session")),
        "{bye:?}"
    );
    let status = until(&server, "Ada kicked", |s| {
        !s.seats[ada.seat as usize].connected
    });
    assert!(status.seats[ada.seat as usize].held, "{status:?}");
    assert!(server.kick(ada.seat).is_err(), "not connected");
    // Bo is banned for good: told, sent away, the slot freed; his token and this address are
    // refused from then on (Ada's token too: she plays from the same address).
    let free_before = server.status().free_seats;
    let text = server.ban(bo.seat, None, "griefing").unwrap();
    assert!(text.contains("Bo was banned"), "{text}");
    let bye = wait_for(&bo_link, |m| matches!(m, ServerMessage::Bye { .. }));
    assert!(
        matches!(&bye, Some(ServerMessage::Bye { reason }) if reason.contains("banned") && reason.contains("griefing")),
        "{bye:?}"
    );
    let status = until(&server, "Bo's slot free", |s| {
        !s.seats[bo.seat as usize].held && s.bans == 1
    });
    assert!(status.free_seats > free_before, "{status:?}");
    let bans = server.bans().unwrap();
    assert_eq!(
        (bans.len(), bans[0].name.as_str(), bans[0].reason.as_str()),
        (1, "Bo", "griefing")
    );
    for credential in [
        Credential::Token(bo.seat_token.clone()),
        Credential::Open,
        Credential::Token(ada.seat_token.clone()),
    ] {
        let refused = hello(&url, &credential, "Dee").err().expect("banned");
        assert!(refused_for(&refused, RefuseReason::Banned), "{refused}");
        assert!(refused.to_string().contains("griefing"), "{refused}");
    }
    // The ban survives a restart.
    server.stop();
    let resumed = Server::start(again).unwrap();
    let url = resumed.local_url();
    let status = until(&resumed, "the world resumed", |s| s.phase == "playing");
    assert_eq!((status.admission.as_str(), status.bans), ("open", 1));
    for credential in [Credential::Token(bo.seat_token.clone()), Credential::Open] {
        let refused = hello(&url, &credential, "Dee").err().expect("still banned");
        assert!(refused_for(&refused, RefuseReason::Banned), "{refused}");
    }
    // Lifted, the address comes in again; Bo's token was withdrawn with the ban.
    assert!(resumed.unban(bans[0].id).unwrap());
    let (_ada_again, back) =
        hello(&url, &Credential::Token(ada.seat_token.clone()), "Ada").unwrap();
    assert_eq!(back.seat, ada.seat);
    let refused = hello(&url, &Credential::Token(bo.seat_token.clone()), "Bo")
        .err()
        .expect("withdrawn");
    assert!(
        refused_for(&refused, RefuseReason::UnknownToken),
        "{refused}"
    );
    resumed.stop();

    // A password server (a lobby; nothing is built until it starts).
    let mut locked = config(
        "password-admission",
        MatchPlan {
            admission: Some(rom_net::Admission::Password),
            ..plan(3, "map.solar")
        },
    );
    locked.join_password = Some(rom_net::JoinPassword::new("letmein1").unwrap());
    let state_dir = locked.state_dir.clone();
    let server = Server::start(locked).unwrap();
    let url = server.local_url();
    assert_eq!(server.status().admission, "password");
    let missing = hello(&url, &Credential::Open, "Eve")
        .err()
        .expect("no password");
    assert!(
        refused_for(&missing, RefuseReason::WrongPassword),
        "{missing}"
    );
    let wrong = hello(&url, &Credential::Password("letmein2".into()), "Eve")
        .err()
        .expect("wrong password");
    assert!(refused_for(&wrong, RefuseReason::WrongPassword), "{wrong}");
    let (_fay, fay) = hello(&url, &Credential::Password("letmein1".into()), "Fay").unwrap();
    assert_eq!(fay.seat, 0);
    // Only a salted digest is kept.
    let stored = std::fs::read(state_dir.join("server.db")).unwrap();
    assert!(
        !stored.windows(8).any(|w| w == b"letmein1"),
        "the password is not stored"
    );
    // Five wrong passwords in a minute (the right one cleared the earlier one) block the
    // address, even for the right one.
    for _ in 0..5 {
        let wrong = hello(&url, &Credential::Password("nope-nope".into()), "Eve")
            .err()
            .expect("wrong");
        assert!(refused_for(&wrong, RefuseReason::WrongPassword), "{wrong}");
    }
    let blocked = hello(&url, &Credential::Password("letmein1".into()), "Gus")
        .err()
        .expect("blocked");
    assert!(
        refused_for(&blocked, RefuseReason::TooManyAttempts),
        "{blocked}"
    );
    server.stop();

    // A key server still refuses a keyless Hello.
    let server = Server::start(config("key-admission", plan(1, "map.solar"))).unwrap();
    assert_eq!(server.status().admission, "key");
    let keyless = hello(&server.local_url(), &Credential::Open, "Hal")
        .err()
        .expect("a key is needed");
    assert!(refused_for(&keyless, RefuseReason::BadHello), "{keyless}");
    server.stop();
}

/// Task 261: in an open world a person opts in to the away adviser; while they are away the
/// server plays their domain with ordinary orders a watching follower replays in step, while a
/// person who did not opt in stays idle. The seat lists say which, and the choice outlives a
/// restart.
#[test]
fn the_away_adviser_runs_an_opted_in_domain_on_the_server() {
    let _one = one_at_a_time();
    let mut config = config(
        "away-adviser",
        MatchPlan {
            open_world: true,
            ..plan(3, "map.solar")
        },
    );
    config.speed = 2_000;
    let state_dir = config.state_dir.clone();
    let server = Server::start(config.clone()).unwrap();
    until(&server, "the world under way", |s| s.tick >= 100);
    let keys = server.add_keys(3, false).unwrap();
    // Bo takes slot two and watches.
    // Bo stays 3 000 ticks beyond Ada's leaving (checked below).
    let bo_until = server.status().tick + 9_000;
    let bo = spawn(ClientOptions {
        seat: Some(1),
        bot: None,
        ticks: Some(bo_until),
        ..client(&server, "Bo", Credential::Key(keys[1].clone()))
    });
    until(&server, "Bo in the world", |s| {
        s.seats[1].state == SeatState::Connected
    });
    // Ada takes slot one and opts in to civilian affairs; Cy takes slot three and does not.
    let civilian = rom_net::AwayAdviser {
        civilian: true,
        ..rom_net::AwayAdviser::default()
    };
    let at = server.status().tick + 60;
    let ada = spawn(ClientOptions {
        seat: Some(0),
        bot: None,
        // Long enough for the confirmation to come back behind the turns the server led
        // meanwhile: building the world on joining leaves her client some 1 500 ticks behind
        // the server at speed 2000 %, and the reply comes after them.
        ticks: Some(at + 3_000),
        actions: vec![(at, ClientMessage::AwayAdviser(civilian))],
        ..client(&server, "Ada", Credential::Key(keys[0].clone()))
    })
    .join()
    .unwrap();
    assert_eq!(ada.seat, 0, "{ada:?}");
    assert!(
        ada.events
            .iter()
            .any(|e| e.contains("AwayAdviser") && e.contains("civilian: true")),
        "the server did not confirm the choice: {:?}",
        ada.events
    );
    let ada_left = until(&server, "Ada away", |s| s.seats[0].state == SeatState::Idle).tick;
    let cy = spawn(ClientOptions {
        seat: Some(2),
        bot: None,
        ticks: Some(server.status().tick + 200),
        ..client(&server, "Cy", Credential::Key(keys[2].clone()))
    })
    .join()
    .unwrap();
    assert_eq!(cy.seat, 2, "{cy:?}");
    let status = until(&server, "Cy away", |s| s.seats[2].state == SeatState::Idle);
    let cy_left = status.tick;
    assert_eq!(status.seats[0].away_label, "away · adviser", "{status:?}");
    assert_eq!(status.seats[2].away_label, "away · idle", "{status:?}");
    assert_eq!(status.seats[1].away_label, "", "Bo is present: {status:?}");
    // Bo sees the server's orders for Ada's player, none for Cy's, and stays in step.
    let bo = bo.join().unwrap();
    assert!(bo.tick >= ada_left + 3_000, "{bo:?}");
    assert_eq!(bo.desyncs, 0, "{bo:?}");
    let advised = bo
        .others_orders
        .iter()
        .filter(|&&(tick, player)| player == 1 && tick > ada_left)
        .count();
    assert!(advised > 0, "no orders for Ada's domain while she was away");
    let idle: Vec<_> = bo
        .others_orders
        .iter()
        .filter(|&&(tick, player)| player == 3 && tick > cy_left + 20)
        .collect();
    assert!(
        idle.is_empty(),
        "orders for Cy, who did not opt in: {idle:?}"
    );
    let status = until(&server, "the hashes", |s| s.hash_checks >= 20);
    assert_eq!(status.desyncs, 0, "{status:?}");
    // The choice is kept with the seat in server.db and outlives a restart.
    server.stop();
    let resumed = Server::start(ServerConfig {
        resume: true,
        ..config
    })
    .unwrap();
    let status = resumed.status();
    assert_eq!(status.seats[0].away_label, "away · adviser", "{status:?}");
    assert_eq!(status.seats[2].away_label, "away · idle", "{status:?}");
    // Ada comes back: she is told her choice, and her seat is hers again.
    let back = spawn(ClientOptions {
        bot: None,
        ticks: Some(status.tick + 300),
        ..client(&resumed, "Ada", Credential::Token(ada.seat_token.clone()))
    })
    .join()
    .unwrap();
    assert!(
        back.events
            .iter()
            .any(|e| e.contains("AwayAdviser") && e.contains("civilian: true")),
        "{:?}",
        back.events
    );
    assert!(state_dir.join("server.db").exists());
    resumed.stop();
}

/// Task 264: the leader's world in the save made under `name`.
fn saved_world(state_dir: &std::path::Path, name: &str) -> rom_sim::World {
    let rules = Arc::new(rom_match::load_rules().unwrap());
    let path = state_dir.join("saves").join(format!("{name}.rom"));
    rom_match::load_match(&path, &rules)
        .expect("the save loads")
        .0
}

/// Task 264: what a save says of a player: the tick, the total of its stock, the hit points
/// and number of its things, and how many things of `enemy` stand within five tiles of them.
fn saved_domain(
    state_dir: &std::path::Path,
    name: &str,
    player: u32,
    enemy: u32,
) -> (u64, i64, i64, usize, usize) {
    let world = saved_world(state_dir, name);
    let player = rom_sim::PlayerId(player);
    assert!(world.player_status(player).is_some());
    let stock: i64 = world
        .players()
        .find(|p| p.id == player)
        .map_or(0, |p| p.resources.values().sum());
    let owned: Vec<_> = world.entities().filter(|e| e.owner == player).collect();
    let hp = owned.iter().map(|e| e.hp).sum();
    let near = world
        .entities()
        .filter(|e| e.owner == rom_sim::PlayerId(enemy))
        .filter(|e| {
            owned.iter().any(|o| {
                o.pos.body == e.pos.body
                    && o.pos.face == e.pos.face
                    && (o.pos.x - e.pos.x).abs() + (o.pos.y - e.pos.y).abs() < 5_000
            })
        })
        .count();
    (world.tick(), stock, hp, owned.len(), near)
}

/// Saves under `name` and waits for the save.
fn save_now(server: &ServerHandle, name: &str) {
    assert!(server.command(rom_net::Operator::Save(Some(name.into()))));
    let file = format!("{name}.rom");
    until(server, "the save", |s| {
        s.last_save.as_deref() == Some(&file)
    });
}

fn is_suspended_in(state_dir: &std::path::Path, name: &str, player: u32) -> bool {
    saved_world(state_dir, name).is_suspended(rom_sim::PlayerId(player))
}

/// Task 264: the admin suspends a connected person for an hour. They stay connected and watch;
/// their orders are refused in words; everyone reads the notice; their domain earns nothing
/// and the enemy's spearmen around their town do it no harm; `--resume` keeps the suspension;
/// lifted, the domain earns again. A short suspension ends by itself.
#[test]
fn a_suspended_player_watches_is_refused_and_protected_until_lifted() {
    let _one = one_at_a_time();
    let mut script = String::new();
    for (dx, dy) in [(-4, 0), (4, 0), (0, 4), (0, -4)] {
        script.push_str(&format!("0 place 4 unit.spearman @{dx},{dy}\n"));
    }
    let mut first = config(
        "suspension",
        MatchPlan {
            open_world: true,
            ai: vec![Spec::parse("balanced:easiest").unwrap()],
            script,
            ..plan(3, "map.solar")
        },
    );
    // Slow while Ada's town is being attacked and trains; faster once she is suspended.
    first.speed = 100;
    first.limits = Limits {
        failures_allowed: 1_000,
        idle_timeout: Duration::from_secs(600),
        ..Limits::default()
    };
    let state_dir = first.state_dir.clone();
    let again = ServerConfig {
        resume: true,
        ..first.clone()
    };
    let server = Server::start(first).unwrap();
    let url = server.local_url();
    until(&server, "the world under way", |s| s.tick >= 40);
    let (ada_link, ada) = hello(&url, &Credential::Open, "Ada").unwrap();
    assert_eq!(ada.seat, 0);
    let (bo_link, bo) = hello(&url, &Credential::Open, "Bo").unwrap();
    let ada_player = ada.seat + 1;
    until(&server, "both in the world", |s| {
        s.seats[0].state == SeatState::Connected
            && s.seats[bo.seat as usize].state == SeatState::Connected
            && s.active_players == 3
    });
    // Ada's town starts training two citizens.
    save_now(&server, "start");
    let start = saved_world(&state_dir, "start");
    let citizen = start.rules().id_of("unit.citizen").unwrap();
    let town = start
        .entities()
        .filter(|e| e.owner == rom_sim::PlayerId(ada_player))
        .max_by_key(|e| e.max_hp)
        .unwrap()
        .id;
    for seq in [1, 2] {
        let train = rom_net::WireCommand {
            player: ada_player,
            executor: town.0,
            kind: "train".into(),
            subject: Some(citizen.0),
            target_entity: None,
            target_pos: None,
            queue: true,
            text: None,
            facing: None,
        };
        assert!(ada_link.send(&ClientMessage::Order {
            seq,
            command: train
        }));
    }
    let trained_from = server.status().tick;
    until(&server, "training under way", |s| {
        s.tick >= trained_from + 10
    });
    // Only a held seat may be suspended.
    let free = (0..3).find(|s| *s != ada.seat && *s != bo.seat).unwrap();
    assert!(server.suspend(free, None, "nobody").is_err());
    let text = server
        .suspend(ada.seat, Some(Duration::from_secs(3_600)), "spamming chat")
        .unwrap();
    assert!(text.contains("Ada was suspended for 1 h"), "{text}");
    assert!(server.suspend(ada.seat, None, "again").is_err());
    let status = until(&server, "Ada suspended", |s| s.seats[0].suspended);
    assert!(server.command(rom_net::Operator::Speed(400)));
    assert_eq!(status.suspensions, 1);
    assert_eq!(status.seats[0].state, SeatState::Connected, "she watches");
    // She is told, with the end and the reason; Bo reads the notice without the reason.
    let told = wait_for(&ada_link, |m| matches!(m, ServerMessage::Suspension { .. }));
    assert!(
        matches!(&told, Some(ServerMessage::Suspension { suspended: true, until: Some(_), reason }) if reason == "spamming chat"),
        "{told:?}"
    );
    let notice = wait_for(
        &bo_link,
        |m| matches!(m, ServerMessage::Notice { text } if text.contains("suspended")),
    );
    assert!(
        matches!(&notice, Some(ServerMessage::Notice { text }) if text == "Ada was suspended by the admin"),
        "{notice:?}"
    );
    // Her orders are refused in words.
    let leave = rom_net::WireCommand {
        player: ada_player,
        executor: 0,
        kind: "leave_team".into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    };
    assert!(ada_link.send(&ClientMessage::Order {
        seq: 7,
        command: leave,
    }));
    let refused = wait_for(&ada_link, |m| matches!(m, ServerMessage::Rejected { .. }));
    assert!(
        matches!(&refused, Some(ServerMessage::Rejected { seq: 7, reason }) if reason.contains("suspended")),
        "{refused:?}"
    );
    // Her domain earns and trains nothing, and takes no harm from the computer's spearmen
    // standing beside her citizens.
    save_now(&server, "suspended-a");
    let a = saved_domain(&state_dir, "suspended-a", ada_player, 4);
    until(&server, "a while suspended", |s| s.tick >= a.0 + 600);
    save_now(&server, "suspended-b");
    let b = saved_domain(&state_dir, "suspended-b", ada_player, 4);
    assert!(is_suspended_in(&state_dir, "suspended-b", ada_player));
    assert!(a.3 > 0, "Ada has a domain: {a:?}");
    assert!(b.4 >= 1, "enemies beside her things: {b:?}");
    assert_eq!(
        (a.1, a.2, a.3),
        (b.1, b.2, b.3),
        "frozen and protected: {a:?} {b:?}"
    );
    // The suspension outlives a restart.
    drop(ada_link);
    drop(bo_link);
    server.stop();
    let resumed = Server::start(again).unwrap();
    let url = resumed.local_url();
    let status = until(&resumed, "the world resumed", |s| s.phase == "playing");
    assert!(resumed.command(rom_net::Operator::Speed(400)));
    assert_eq!(status.suspensions, 1, "{status:?}");
    assert!(status.seats[0].suspended, "{status:?}");
    let (ada_link, back) = hello(&url, &Credential::Token(ada.seat_token.clone()), "Ada").unwrap();
    assert_eq!(back.seat, ada.seat);
    let told = wait_for(&ada_link, |m| matches!(m, ServerMessage::Suspension { .. }));
    assert!(
        matches!(
            &told,
            Some(ServerMessage::Suspension {
                suspended: true,
                ..
            })
        ),
        "{told:?}"
    );
    let (bo_link, _) = hello(&url, &Credential::Token(bo.seat_token.clone()), "Bo").unwrap();
    // Lifted: she is told, everyone reads it, and her domain earns again.
    let lifted = resumed.suspensions().unwrap();
    assert_eq!(
        (
            lifted.len(),
            lifted[0].name.as_str(),
            lifted[0].reason.as_str()
        ),
        (1, "Ada", "spamming chat")
    );
    let text = resumed.unsuspend(Some(lifted[0].id)).unwrap();
    assert!(text.contains("lifted"), "{text}");
    let told = wait_for(&ada_link, |m| matches!(m, ServerMessage::Suspension { .. }));
    assert!(
        matches!(
            &told,
            Some(ServerMessage::Suspension {
                suspended: false,
                ..
            })
        ),
        "{told:?}"
    );
    let notice = wait_for(
        &bo_link,
        |m| matches!(m, ServerMessage::Notice { text } if text.contains("suspended")),
    );
    assert!(
        matches!(&notice, Some(ServerMessage::Notice { text }) if text == "Ada is no longer suspended"),
        "{notice:?}"
    );
    let status = until(&resumed, "Ada free", |s| !s.seats[0].suspended);
    assert_eq!(status.suspensions, 0);
    // Her orders count again: one more citizen, whatever her queue still held.
    assert!(ada_link.send(&ClientMessage::Order {
        seq: 3,
        command: rom_net::WireCommand {
            player: ada_player,
            executor: town.0,
            kind: "train".into(),
            subject: Some(citizen.0),
            target_entity: None,
            target_pos: None,
            queue: true,
            text: None,
            facing: None,
        },
    }));
    save_now(&resumed, "lifted-c");
    let c = saved_domain(&state_dir, "lifted-c", ada_player, 4);
    assert!(!is_suspended_in(&state_dir, "lifted-c", ada_player));
    until(&resumed, "a while free", |s| s.tick >= c.0 + 1_200);
    save_now(&resumed, "lifted-d");
    let d = saved_domain(&state_dir, "lifted-d", ada_player, 4);
    // Counted by what she trained, not by what she holds: the enemies beside her fight again.
    let trained = |name: &str| {
        saved_world(&state_dir, name)
            .tally(rom_sim::PlayerId(ada_player))
            .map_or(0, |t| t.units_trained)
    };
    assert!(
        trained("lifted-d") > trained("lifted-c"),
        "her town trains again: {c:?} {d:?}"
    );
    // A short suspension ends by itself.
    resumed
        .suspend(bo.seat, Some(Duration::from_secs(2)), "cool down")
        .unwrap();
    until(&resumed, "Bo suspended", |s| {
        s.seats[bo.seat as usize].suspended
    });
    let status = until(&resumed, "Bo's suspension over", |s| {
        !s.seats[bo.seat as usize].suspended && s.suspensions == 0
    });
    assert_eq!(status.desyncs, 0, "{status:?}");
    let notice = wait_for(
        &ada_link,
        |m| matches!(m, ServerMessage::Notice { text } if text == "Bo is no longer suspended"),
    );
    assert!(notice.is_some());
    resumed.stop();
}
