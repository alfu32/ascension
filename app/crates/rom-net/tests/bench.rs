// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 262: the clients of `rom bench-net` drop into an open world one by one, their computer
//! players' orders travel over their own connections, and every connection's hashes match the
//! leader's in strict lockstep.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rom_match::Spec;
use rom_net::bench::Pool;
use rom_net::{Limits, MatchPlan, Server, ServerConfig};

#[test]
fn bench_clients_drop_in_play_and_keep_step() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("rom-net-bench");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let server = Server::start(ServerConfig {
        port: 0,
        state_dir: dir.join("server"),
        plan: MatchPlan {
            seed: 5,
            style: Some("map.solar".into()),
            humans: 3,
            open_world: true,
            ..MatchPlan::default()
        },
        speed: 10_000,
        wait_for_clients: true,
        autosave: None,
        countdown: Duration::ZERO,
        limits: Limits {
            slots_per_address: 0,
            ..Limits::default()
        },
        log: Arc::new(|line| eprintln!("[bench server] {line}")),
        ..ServerConfig::default()
    })
    .unwrap();
    let mut pool = Pool::new(&server.local_url(), Spec::default(), dir.join("client"));
    for i in 0..2 {
        let joined = pool.join(&format!("bench {i}"), false).expect("joined");
        assert_eq!(joined.seat, i);
    }
    let start = pool.tick();
    pool.run_until(
        start + 600,
        Duration::from_secs(1),
        Duration::from_secs(60),
        |_| {},
    )
    .expect("played");
    let late = pool.join("bench 2", true).expect("joined late");
    assert_eq!(late.seat, 2);
    assert!(late.snapshot_bytes > 0);
    assert_eq!(
        late.snapshot.as_ref().map(|s| s.len() as u64),
        Some(late.snapshot_bytes)
    );
    let before = pool.traffic();
    let end = pool.tick() + 600;
    pool.run_until(end, Duration::from_secs(1), Duration::from_secs(60), |_| {})
        .expect("played on");
    let after = pool.traffic();
    let status = server.status();
    assert_eq!(status.desyncs, 0, "{status:?}");
    assert_eq!(pool.desyncs, 0);
    assert!(status.hash_checks >= 3 * 6, "{}", status.hash_checks);
    assert!(after.orders > before.orders, "the computer players play");
    assert!(after.received > before.received);
    assert_eq!(status.active_players, 3);
    assert!(status.perf.ticks >= 1_200, "{:?}", status.perf);
    assert!(status.perf.lead_micros > 0);
    assert!(status.perf.snapshot_bytes > 0);
    assert!(pool.slowest_turn() + 2 >= status.tick);
    pool.close();
    server.stop();
}
