// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 189: the master's front door end to end. Fake units start and stop real managers in
//! this process (each running a real game server in-process); the console API is used as the
//! console page will use it: refused without a sign-in, then create, a ticket to the
//! instance's page through the router, a player joining through `/s/<name>/`, the default
//! instance, stop and start, the game alone stopped while the page stays up, the public
//! listing, usage figures, versions, the log and the audit.

mod common;

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr, TcpListener};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use rom_fleet::auth::TokenLogin;
use rom_fleet::console::{self, Console};
use rom_fleet::host::FakeProbe;
use rom_fleet::layout::Layout;
use rom_fleet::manager::{Manager, ManagerConfig, ManagerHandle};
use rom_fleet::master::{Fleet, FleetConfig};
use rom_fleet::registry::Registry;
use rom_fleet::systemd::FakeUnits;
use rom_net::Credential;

const LOGIN: &str = "the fleet's login token, at least 32 characters";

/// Two game ports whose manager ports (100 above) are free too.
fn port_pair() -> u16 {
    loop {
        let p = free_port();
        if p > 65_000 {
            continue;
        }
        let all_free = [p, p + 1, p + 100, p + 101]
            .iter()
            .all(|q| TcpListener::bind(("127.0.0.1", *q)).is_ok());
        if all_free {
            return p;
        }
    }
}

type Managers = Arc<Mutex<BTreeMap<String, ManagerHandle>>>;

#[test]
fn the_console_api_drives_instances_through_the_router() {
    let _one = one_at_a_time();
    let layout = Layout::new(folder("console"));
    std::fs::create_dir_all(layout.bin()).unwrap();
    std::fs::write(layout.game_binary(VERSION), b"stand-in").unwrap();
    // The fake units start and stop managers in this process, as systemd would the units.
    let managers: Managers = Arc::default();
    let hook = {
        let (managers, layout) = (Arc::clone(&managers), layout.clone());
        Arc::new(move |action: &str, name: &str| {
            let stop = matches!(action, "stop" | "disable_now" | "restart");
            let start = matches!(action, "enable_now" | "start" | "restart");
            if stop && let Some(handle) = managers.lock().unwrap().remove(name) {
                handle.shutdown();
            }
            if start && !managers.lock().unwrap().contains_key(name) {
                let handle = Manager::start(ManagerConfig {
                    name: name.into(),
                    layout: layout.clone(),
                    bind: IpAddr::from([127, 0, 0, 1]),
                    port: None,
                    launcher: Arc::new(InProcess),
                    autostart: true,
                })
                .expect("manager");
                managers.lock().unwrap().insert(name.into(), handle);
            }
        })
    };
    let units = Arc::new(FakeUnits::with_hook(hook));
    let mut config = FleetConfig::new(layout.clone());
    let base = port_pair();
    config.ports = (base, base + 1);
    config.ready_wait = Duration::from_secs(60);
    let fleet = Fleet::new(
        config,
        Registry::open(&layout.registry()).unwrap(),
        units,
        Arc::new(Mutex::new(FakeProbe::default())),
    );
    let console = Console::new(
        Arc::clone(&fleet),
        Arc::new(TokenLogin::from_text(LOGIN).unwrap()),
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let front: SocketAddr = listener.local_addr().unwrap();
    let handler = console::front(Arc::clone(&fleet), console);
    std::thread::spawn(move || {
        rom_fleet::http::accept_loop(listener, Arc::new(AtomicBool::new(false)), 64, handler)
    });
    let origin = format!("http://{front}");
    let api = |p: &str| format!("/fleet/api/v1/{p}");

    // Nothing without a sign-in; a POST from elsewhere is refused before anything.
    assert_eq!(get(front, &api("instances")).status, 401);
    assert_eq!(get(front, &api("host")).status, 401);
    assert_eq!(get(front, &api("audit")).status, 401);
    let create_body =
        r#"{"name":"alpha","title":"Alpha","version":"0.0.1","options":{"humans":2}}"#;
    assert_eq!(
        request(front, "POST", &api("instances"), &[], Some(create_body)).status,
        403
    );
    assert_eq!(
        request(
            front,
            "POST",
            &api("instances"),
            &[("Origin", &origin)],
            Some(create_body)
        )
        .status,
        401
    );
    assert_eq!(fleet.instances().unwrap().len(), 0);

    // Sign-in with the login token.
    let wrong = request(
        front,
        "POST",
        &api("login"),
        &[("Origin", &origin)],
        Some(r#"{"token":"not it"}"#),
    );
    assert_eq!(wrong.status, 401);
    let login = request(
        front,
        "POST",
        &api("login"),
        &[("Origin", &origin)],
        Some(&format!(r#"{{"token":"{LOGIN}"}}"#)),
    );
    assert_eq!(login.status, 200);
    let set = login.header("set-cookie").unwrap();
    assert!(
        set.contains("Path=/fleet/") && set.contains("HttpOnly") && set.contains("SameSite=Strict")
    );
    let cookie = cookie_of(&login).unwrap();
    let with = [("Cookie", cookie.as_str()), ("Origin", origin.as_str())];
    assert_eq!(
        request(front, "GET", &api("session"), &with, None).json()["who"],
        "owner"
    );

    // Create: the secrets once, the game up behind its manager.
    let made = request(front, "POST", &api("instances"), &with, Some(create_body));
    assert_eq!(made.status, 201, "{}", String::from_utf8_lossy(&made.body));
    let made = made.json();
    assert_eq!(made["ready"], true);
    let token = made["token"].as_str().unwrap().to_owned();
    assert_eq!(token.len(), 64);
    let list = request(front, "GET", &api("instances"), &with, None);
    let text = String::from_utf8_lossy(&list.body).into_owned();
    assert!(!text.contains(&token), "the token is shown once only");
    assert!(!text.contains(layout.root.to_str().unwrap()), "no paths");
    assert_eq!(list.json()["instances"][0]["state"], "running");
    assert_eq!(list.json()["instances"][0]["routes"]["play"], "/s/alpha/");

    // The game through the router.
    let status = get(front, "/s/alpha/status");
    assert_eq!(status.status, 200);
    assert_eq!(status.json()["phase"], "lobby");

    // "Open admin": a ticket link signs the browser in on the instance's page.
    let ticket = request(
        front,
        "POST",
        &api("instances/alpha/ticket"),
        &with,
        Some("{}"),
    );
    assert_eq!(ticket.status, 200);
    let link = ticket.json()["link"].as_str().unwrap().to_owned();
    let opened = get(front, &link);
    assert_eq!(
        opened.status,
        303,
        "{}",
        String::from_utf8_lossy(&opened.body)
    );
    let page_cookie = cookie_of(&opened).unwrap();
    assert_eq!(get(front, &link).status, 403, "a ticket works once");
    let page = [
        ("Cookie", page_cookie.as_str()),
        ("Origin", origin.as_str()),
    ];
    let keys = request(
        front,
        "POST",
        "/s/alpha/admin/api/keys",
        &page,
        Some(r#"{"count":2}"#),
    );
    assert_eq!(keys.status, 200, "{}", String::from_utf8_lossy(&keys.body));
    let keys: Vec<String> = keys.json()["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_str().unwrap().to_owned())
        .collect();
    let (connection, welcome) = rom_net::hello(
        &format!("http://{front}/s/alpha/"),
        &Credential::Key(keys[0].clone()),
        "Ada",
    )
    .expect("a player joins through /s/alpha/");
    assert_eq!(welcome.seat, 0);
    drop(connection);

    // The default instance answers the old /ws and /status.
    assert_eq!(get(front, "/status").status, 404);
    let default = request(
        front,
        "POST",
        &api("instances/alpha/default"),
        &with,
        Some("{}"),
    );
    assert_eq!(default.status, 200);
    assert_eq!(get(front, "/status").status, 200);
    let (connection, _) = rom_net::hello(
        &format!("http://{front}/"),
        &Credential::Key(keys[1].clone()),
        "Ben",
    )
    .expect("a player joins the default instance on /ws");
    drop(connection);

    // The game alone stops and starts while the page stays up.
    let game_stop = request(
        front,
        "POST",
        &api("instances/alpha/game/stop"),
        &with,
        Some("{}"),
    );
    assert_eq!(
        game_stop.status,
        200,
        "{}",
        String::from_utf8_lossy(&game_stop.body)
    );
    assert_eq!(game_stop.json()["manager"]["game"]["state"], "stopped");
    assert_eq!(
        get(front, "/s/alpha/admin/").status,
        200,
        "the page stays up"
    );
    let down = request(
        front,
        "GET",
        "/s/alpha/admin/api/manager/state",
        &page,
        None,
    );
    assert_eq!(down.json()["game"]["state"], "stopped");
    assert!(!down.json()["log"].as_array().unwrap().is_empty());
    let game_start = request(
        front,
        "POST",
        &api("instances/alpha/game/start"),
        &with,
        Some("{}"),
    );
    assert_eq!(game_start.status, 200);
    assert!(wait_for(60, || get(front, "/s/alpha/status").status == 200));

    // Stop and start the instance: 503 meanwhile.
    assert_eq!(
        request(
            front,
            "POST",
            &api("instances/alpha/stop"),
            &with,
            Some("{}")
        )
        .status,
        200
    );
    let stopped = get(front, "/s/alpha/status");
    assert_eq!(stopped.status, 503);
    assert_eq!(get(front, "/s/alpha/admin/").status, 503);
    assert_eq!(get(front, "/ws").status, 503);
    let started = request(
        front,
        "POST",
        &api("instances/alpha/start"),
        &with,
        Some("{}"),
    );
    assert_eq!(started.status, 200);
    assert_eq!(started.json()["ready"], true);
    assert_eq!(get(front, "/s/alpha/status").status, 200);

    // The public listing.
    assert_eq!(
        get(front, "/s/").json()["servers"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let listed = request(
        front,
        "POST",
        &api("instances/alpha/listing"),
        &with,
        Some(r#"{"public":true,"title":"Alpha games"}"#),
    );
    assert_eq!(listed.status, 200);
    rom_fleet::usage::Sampler::default().round(&fleet);
    let servers = get(front, "/s/").json();
    assert_eq!(servers["servers"][0]["name"], "alpha");
    assert_eq!(servers["servers"][0]["title"], "Alpha games");
    assert_eq!(servers["servers"][0]["phase"], "lobby");
    assert_eq!(servers["servers"][0]["version"], VERSION);

    // Usage, versions, the log, the audit.
    let host = request(front, "GET", &api("host"), &with, None).json();
    assert_eq!(host["instances"]["instances"], 1);
    let details = request(front, "GET", &api("instances/alpha"), &with, None).json();
    assert_eq!(details["samples"].as_array().unwrap().len(), 1);
    let versions = request(front, "GET", &api("versions"), &with, None).json();
    assert_eq!(versions["versions"][0]["version"], VERSION);
    assert_eq!(versions["versions"][0]["instances"][0], "alpha");
    let used = request(
        front,
        "DELETE",
        &api(&format!("versions/{VERSION}")),
        &with,
        None,
    );
    assert_eq!(used.status, 409);
    let bad_tag = request(
        front,
        "POST",
        &api("versions/build"),
        &with,
        Some(r#"{"tag":"1.0; id"}"#),
    );
    assert_eq!(bad_tag.status, 400);
    let log = request(
        front,
        "GET",
        &api("instances/alpha/log?lines=2"),
        &with,
        None,
    )
    .json();
    assert_eq!(log["lines"].as_array().unwrap().len(), 2);
    let audit = request(front, "GET", &api("audit"), &with, None).json();
    let actions: Vec<&str> = audit["audit"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["action"].as_str().unwrap())
        .collect();
    for action in [
        "login",
        "create",
        "ticket",
        "default",
        "game/stop",
        "stop",
        "start",
        "listing",
        "build",
    ] {
        assert!(actions.contains(&action), "{action} in {actions:?}");
    }
    assert!(
        audit["audit"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["who"] == "owner")
    );

    // Signing out ends the session.
    assert_eq!(
        request(front, "POST", &api("logout"), &with, Some("{}")).status,
        200
    );
    assert_eq!(get(front, &api("instances")).status, 401);
    assert_eq!(
        request(front, "GET", &api("instances"), &with, None).status,
        401
    );
    for (_, handle) in std::mem::take(&mut *managers.lock().unwrap()) {
        handle.shutdown();
    }
}

/// ArchiSource as a fake: `session=good` is a principal with the permission, `session=other`
/// one without.
struct FakeMe;

impl rom_fleet::auth::MeClient for FakeMe {
    fn me(&self, cookie: &str) -> Option<serde_json::Value> {
        if cookie.contains("session=good") {
            Some(serde_json::json!({"username": "ada", "permissions": ["ascension.fleet"]}))
        } else if cookie.contains("session=other") {
            Some(serde_json::json!({"username": "eve", "permissions": ["site.edit"]}))
        } else {
            None
        }
    }
}

#[test]
fn archisource_sign_in_takes_its_session_with_the_permission() {
    let layout = Layout::new(folder("console-archisource"));
    let fleet = Fleet::new(
        FleetConfig::new(layout.clone()),
        Registry::open(&layout.registry()).unwrap(),
        Arc::new(FakeUnits::default()),
        Arc::new(Mutex::new(FakeProbe::default())),
    );
    let console = Console::new(
        Arc::clone(&fleet),
        Arc::new(rom_fleet::auth::ArchiSourceLogin::new(Box::new(FakeMe))),
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let front: SocketAddr = listener.local_addr().unwrap();
    let handler = console::front(Arc::clone(&fleet), console);
    std::thread::spawn(move || {
        rom_fleet::http::accept_loop(listener, Arc::new(AtomicBool::new(false)), 16, handler)
    });
    let origin = format!("http://{front}");
    let list = "/fleet/api/v1/instances";
    assert_eq!(get(front, list).status, 401);
    let other = request(front, "GET", list, &[("Cookie", "session=other")], None);
    assert_eq!(other.status, 401, "no ascension.fleet permission");
    let good = request(front, "GET", list, &[("Cookie", "session=good")], None);
    assert_eq!(good.status, 200);
    let session = request(
        front,
        "GET",
        "/fleet/api/v1/session",
        &[("Cookie", "session=good")],
        None,
    );
    assert_eq!(session.json()["who"], "ada");
    assert_eq!(session.json()["auth"], "archisource");
    // A token sign-in does not exist under this login.
    let login = request(
        front,
        "POST",
        "/fleet/api/v1/login",
        &[("Origin", &origin)],
        Some(r#"{"token":"anything"}"#),
    );
    assert_eq!(login.status, 400);
    // Writes still need the console's own origin.
    let preset = r#"{"name":"Quick","options":{"humans":2}}"#;
    assert_eq!(
        request(
            front,
            "POST",
            "/fleet/api/v1/presets",
            &[("Cookie", "session=good")],
            Some(preset)
        )
        .status,
        403
    );
    let saved = request(
        front,
        "POST",
        "/fleet/api/v1/presets",
        &[("Cookie", "session=good"), ("Origin", &origin)],
        Some(preset),
    );
    assert_eq!(saved.status, 200);
    assert_eq!(saved.json()["presets"][0]["name"], "Quick");
    let audit = request(
        front,
        "GET",
        "/fleet/api/v1/audit",
        &[("Cookie", "session=good")],
        None,
    );
    assert_eq!(audit.json()["audit"][0]["who"], "ada");
    assert_eq!(audit.json()["audit"][0]["action"], "save preset");
}
