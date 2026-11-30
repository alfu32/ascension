// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 189: the master's lifecycle with fake units and a fake host. Create (files, secrets,
//! port), admission refusals, the instance limit, start, stop, a failed unit, archive,
//! restore, purge, rotations, tickets and the default instance; and adopting a running server.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use rom_fleet::FleetError;
use rom_fleet::host::FakeProbe;
use rom_fleet::layout::{InstanceEnv, Layout};
use rom_fleet::master::{CreateRequest, Fleet, FleetConfig};
use rom_fleet::registry::{Registry, State};
use rom_fleet::secret;
use rom_fleet::systemd::FakeUnits;
use rom_net::{MatchPlan, Server, ServerConfig};

fn fleet(name: &str, probe: Arc<Mutex<FakeProbe>>, units: Arc<FakeUnits>) -> (Arc<Fleet>, Layout) {
    let layout = Layout::new(folder(name));
    std::fs::create_dir_all(layout.bin()).unwrap();
    std::fs::write(layout.game_binary(VERSION), b"stand-in").unwrap();
    let mut config = FleetConfig::new(layout.clone());
    config.max_instances = 3;
    config.ready_wait = Duration::ZERO;
    let fleet = Fleet::new(
        config,
        Registry::open(&layout.registry()).unwrap(),
        units,
        probe,
    );
    (fleet, layout)
}

fn create(name: &str) -> CreateRequest {
    CreateRequest {
        name: name.into(),
        title: format!("The {name} server"),
        version: VERSION.into(),
        options: Some(serde_json::json!({"humans": 2, "curfew": "sun 00:00-06:00"})),
        ..CreateRequest::default()
    }
}

fn calls(units: &FakeUnits) -> Vec<String> {
    std::mem::take(&mut *units.calls.lock().unwrap())
}

#[cfg(unix)]
fn mode(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn instances_are_made_started_stopped_archived_and_purged() {
    let probe = Arc::new(Mutex::new(FakeProbe::default()));
    let units = Arc::new(FakeUnits::default());
    let (fleet, layout) = fleet("lifecycle", Arc::clone(&probe), Arc::clone(&units));

    // Create: a port from 7401, the files with mode 0600, only the token's digest kept.
    let alpha = fleet.create(&create("alpha")).unwrap();
    assert!(!alpha.ready, "nothing answers in this test");
    let i = fleet.instance("alpha").unwrap();
    assert_eq!(i.port, Some(7401));
    assert_eq!(i.state, State::Running);
    assert_eq!(i.token_hash, secret::digest_hex(&alpha.token));
    assert_ne!(i.token_hash, alpha.token);
    assert_eq!(
        calls(&units),
        [
            format!("limits {} 100 alpha", 2_u64 << 30),
            "enable_now alpha".into()
        ]
    );
    #[cfg(unix)]
    for file in [
        layout.env_file("alpha"),
        layout.admin_secret("alpha"),
        layout.admin_token("alpha"),
        layout.manager_key("alpha"),
    ] {
        assert_eq!(mode(&file), 0o600, "{}", file.display());
    }
    assert_eq!(
        secret::read_secret(&layout.admin_secret("alpha")).as_deref(),
        Some(alpha.password.as_str())
    );
    let env = InstanceEnv::read(&layout.env_file("alpha")).unwrap();
    assert_eq!(env.get("ASC_PORT"), Some("7401"));
    assert_eq!(env.get("ASC_MATCH_ARGS"), Some("--humans 2"));
    assert_eq!(env.get("ASC_CURFEW"), Some("sun 00:00-06:00"));
    assert!(!read(&layout.registry()).contains(&alpha.token));
    assert!(fleet.routes().read().unwrap().routes.contains_key("alpha"));

    // Bad requests.
    let mut bad = create("Bad Name");
    assert!(matches!(fleet.create(&bad), Err(FleetError::Invalid(_))));
    bad = create("beta");
    bad.version = "9.9.9".into();
    assert!(
        fleet
            .create(&bad)
            .unwrap_err()
            .to_string()
            .contains("not built")
    );
    bad = create("beta");
    bad.options = Some(serde_json::json!({"style": "$(reboot)"}));
    assert!(matches!(fleet.create(&bad), Err(FleetError::Invalid(_))));
    assert!(
        fleet
            .create(&create("alpha"))
            .unwrap_err()
            .to_string()
            .contains("taken")
    );

    // Admission: memory held by the others' unused limits, then the disk.
    probe.lock().unwrap().mem_available = 3 << 30;
    let refused = fleet.create(&create("beta")).unwrap_err().to_string();
    assert!(refused.contains("not enough memory"), "{refused}");
    probe.lock().unwrap().mem_available = 12 << 30;
    probe.lock().unwrap().disk_used = 36 << 30;
    let refused = fleet.create(&create("beta")).unwrap_err().to_string();
    assert!(refused.contains("90 % full"), "{refused}");
    probe.lock().unwrap().disk_used = 1 << 30;
    calls(&units);

    // Ports are allocated in turn; the instance limit holds.
    fleet.create(&create("beta")).unwrap();
    fleet.create(&create("gamma")).unwrap();
    assert_eq!(fleet.instance("beta").unwrap().port, Some(7402));
    assert_eq!(fleet.instance("gamma").unwrap().port, Some(7403));
    let refused = fleet.create(&create("delta")).unwrap_err().to_string();
    assert!(refused.contains("at most 3"), "{refused}");

    // Stop, start, and a unit that failed.
    calls(&units);
    fleet.stop("alpha").unwrap();
    assert_eq!(fleet.instance("alpha").unwrap().state, State::Stopped);
    assert_eq!(
        fleet.routes().read().unwrap().routes["alpha"]
            .down
            .as_deref(),
        Some("stopped")
    );
    assert!(fleet.start("alpha").is_ok());
    assert_eq!(
        fleet.start("alpha").unwrap_err().to_string(),
        "already running"
    );
    assert_eq!(
        calls(&units)
            .into_iter()
            .filter(|c| !c.starts_with("limits"))
            .collect::<Vec<_>>(),
        ["stop alpha", "enable_now alpha"]
    );
    units.fail("beta");
    fleet.reconcile();
    assert_eq!(fleet.instance("beta").unwrap().state, State::Failed);
    assert_eq!(
        fleet.routes().read().unwrap().routes["beta"]
            .down
            .as_deref(),
        Some("failed")
    );

    // The default instance, the ticket, the rotations.
    fleet.set_default("gamma", true).unwrap();
    fleet.set_default("alpha", true).unwrap();
    assert_eq!(
        fleet.routes().read().unwrap().default.as_deref(),
        Some("alpha")
    );
    let link = fleet.ticket("alpha").unwrap();
    assert!(link.starts_with("/s/alpha/admin/login/ticket?t="));
    let token = fleet.rotate_token("alpha").unwrap();
    assert_eq!(
        fleet.instance("alpha").unwrap().token_hash,
        secret::digest_hex(&token)
    );
    assert_eq!(
        secret::read_secret(&layout.admin_token("alpha")).as_deref(),
        Some(token.as_str())
    );
    let password = fleet.rotate_password("alpha").unwrap();
    assert_ne!(password, alpha.password);

    // Archive: stopped, disabled, moved, port freed, name kept.
    calls(&units);
    fleet.archive("alpha").unwrap();
    assert_eq!(calls(&units), ["disable_now alpha"]);
    let archived = fleet.instance("alpha").unwrap();
    assert_eq!(archived.state, State::Archived);
    assert_eq!(archived.port, None);
    assert!(!layout.instance("alpha").exists());
    assert!(
        layout
            .archive()
            .join(archived.archived_as.unwrap())
            .is_dir()
    );
    assert!(!fleet.routes().read().unwrap().routes.contains_key("alpha"));
    assert_eq!(fleet.routes().read().unwrap().default, None);
    fleet.create(&create("delta")).unwrap();
    assert_eq!(
        fleet.instance("delta").unwrap().port,
        Some(7401),
        "the port came free"
    );
    assert!(
        fleet.create(&create("alpha")).is_err(),
        "the name stays taken"
    );
    assert!(fleet.stop("alpha").is_err());

    // Restore on a new port, then archive again and purge with a confirmation.
    fleet.archive("gamma").unwrap();
    assert!(fleet.restore("alpha").is_ok());
    let back = fleet.instance("alpha").unwrap();
    assert_eq!(back.state, State::Running);
    assert_eq!(back.port, Some(7403));
    assert_eq!(
        InstanceEnv::read(&layout.env_file("alpha"))
            .unwrap()
            .get("ASC_PORT"),
        Some("7403")
    );
    assert!(matches!(
        fleet.purge("gamma", "yes"),
        Err(FleetError::Invalid(_))
    ));
    assert!(fleet.purge("alpha", "alpha").is_err(), "not archived");
    fleet.purge("gamma", "gamma").unwrap();
    assert!(fleet.instance("gamma").is_err());
    assert_eq!(std::fs::read_dir(layout.archive()).unwrap().count(), 0);
}

#[test]
fn a_running_server_is_adopted_without_copying_and_moves_in() {
    let _one = one_at_a_time();
    let probe = Arc::new(Mutex::new(FakeProbe::default()));
    let units = Arc::new(FakeUnits::default());
    let (fleet, layout) = fleet("adopt", probe, Arc::clone(&units));
    // Today's server: --path /, its own state folder.
    let state = layout.root.join("ascension-server");
    let port = free_port();
    let server = Server::start(ServerConfig {
        port,
        state_dir: state.clone(),
        plan: MatchPlan {
            seed: 4,
            humans: 2,
            ..MatchPlan::default()
        },
        autosave: None,
        countdown: Duration::ZERO,
        ..ServerConfig::default()
    })
    .unwrap();
    let before: Vec<_> = std::fs::read_dir(&state)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    let password = fleet
        .adopt("main", &state, port, VERSION, false, "Main")
        .unwrap();
    assert_eq!(password.len(), 64);
    let main = fleet.instance("main").unwrap();
    assert!(main.external && main.strip && main.is_default);
    assert_eq!(main.port, Some(port));
    // Nothing copied: the state folder is the same and the instance folder has no state.
    let after: Vec<_> = std::fs::read_dir(&state)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(before, after);
    assert!(!layout.instance("main").join("state").exists());
    let env = InstanceEnv::read(&layout.env_file("main")).unwrap();
    assert_eq!(
        env.get("ASC_STATE_DIR"),
        Some(std::fs::canonicalize(&state).unwrap().to_str().unwrap())
    );
    // The router reaches it as the default instance and under /s/main/.
    let table = fleet.routes().read().unwrap().clone();
    assert_eq!(table.default.as_deref(), Some("main"));
    assert!(table.routes["main"].strip && table.routes["main"].manager.is_none());
    assert!(fleet.game_status(&main, Duration::from_secs(5)).is_some());
    // Adopting a port where nothing answers, or a taken name, is refused.
    assert!(
        fleet
            .adopt("other", &state, free_port(), VERSION, false, "")
            .is_err()
    );
    assert!(
        fleet
            .adopt("main", &state, port, VERSION, false, "")
            .is_err()
    );
    // Its own service still runs: no lifecycle yet, and "start" refuses to move it in.
    assert!(fleet.stop("main").is_err());
    let refused = fleet.start("main").unwrap_err().to_string();
    assert!(refused.contains("own service"), "{refused}");
    // Once it is stopped, "start" moves it in under its manager on the same folder and port.
    server.stop();
    calls(&units);
    assert!(
        !fleet.start("main").unwrap(),
        "nothing answers in this test"
    );
    assert_eq!(
        calls(&units).last().map(String::as_str),
        Some("enable_now main")
    );
    let main = fleet.instance("main").unwrap();
    assert!(!main.external && !main.strip && main.is_default);
    assert_eq!(main.port, Some(port));
}
