// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 189: an instance's manager. Its page's sign-in (password and console ticket), the
//! live actions passed on to a real game server with the token, the process actions, and the
//! page staying up while the game is down.

mod common;

use std::net::IpAddr;
use std::sync::Arc;

use common::*;
use rom_fleet::game::GameState;
use rom_fleet::layout::Layout;
use rom_fleet::manager::{Manager, ManagerConfig};
use rom_fleet::secret;

#[test]
fn the_page_signs_in_passes_live_actions_on_and_survives_a_game_restart() {
    let _one = one_at_a_time();
    let layout = Layout::new(folder("manager"));
    let port = free_port();
    let token = instance_files(&layout, "alpha", port);
    let handle = Manager::start(ManagerConfig {
        name: "alpha".into(),
        layout: layout.clone(),
        bind: IpAddr::from([127, 0, 0, 1]),
        port: Some(0),
        launcher: Arc::new(InProcess),
        autostart: true,
    })
    .expect("manager");
    let addr = handle.addr();
    let origin = format!("http://{addr}");
    let game = handle.manager().game();
    assert!(
        wait_for(60, || game.state() == GameState::Running),
        "the game came up"
    );

    // The page: task 187's files with the manager's bar, under the instance's path and
    // without it (a proxy that takes the prefix off).
    let page = get(addr, "/s/alpha/admin/");
    assert_eq!(page.status, 200);
    let html = String::from_utf8_lossy(&page.body);
    assert!(html.contains("manager.js") && html.contains("admin.js") && html.contains("curfew.js"));
    assert_eq!(get(addr, "/s/alpha/admin/curfew.js").status, 200);
    assert_eq!(get(addr, "/admin/admin.css").status, 200);
    assert_eq!(get(addr, "/s/alpha/admin/manager.js").status, 200);
    assert_eq!(get(addr, "/s/alpha/admin/art/icons/cities.svg").status, 200);
    let moved = get(addr, "/s/alpha/admin");
    assert_eq!(moved.status, 301);
    assert_eq!(moved.header("location"), Some("/s/alpha/admin/"));

    // Nothing behind the page without a session.
    assert_eq!(get(addr, "/s/alpha/admin/api/status").status, 401);
    assert_eq!(get(addr, "/s/alpha/admin/api/manager/state").status, 401);
    assert_eq!(get(addr, "/s/alpha/admin/api/session").status, 401);

    // The password: a wrong one is refused, a sign-in from another site too.
    let json = |password: &str| format!("{{\"password\":\"{password}\"}}");
    let wrong = request(
        addr,
        "POST",
        "/s/alpha/admin/api/login",
        &[("Origin", &origin)],
        Some(&json("nope")),
    );
    assert_eq!(wrong.status, 401);
    let cross = request(
        addr,
        "POST",
        "/s/alpha/admin/api/login",
        &[("Origin", "https://elsewhere.example")],
        Some(&json(PASSWORD)),
    );
    assert_eq!(cross.status, 403);
    let login = request(
        addr,
        "POST",
        "/s/alpha/admin/api/login",
        &[("Origin", &origin)],
        Some(&json(PASSWORD)),
    );
    assert_eq!(
        login.status,
        200,
        "{}",
        String::from_utf8_lossy(&login.body)
    );
    let set = login.header("set-cookie").unwrap().to_owned();
    assert!(set.contains("HttpOnly") && set.contains("SameSite=Strict"));
    assert!(set.contains("Path=/s/alpha/admin/"));
    let cookie = cookie_of(&login).unwrap();
    let with = [("Cookie", cookie.as_str()), ("Origin", origin.as_str())];

    // Live actions go to the game with its token.
    let status = request(addr, "GET", "/s/alpha/admin/api/status", &with, None);
    assert_eq!(
        status.status,
        200,
        "{}",
        String::from_utf8_lossy(&status.body)
    );
    assert_eq!(status.json()["status"]["phase"], "lobby");
    let keys = request(
        addr,
        "POST",
        "/s/alpha/admin/api/keys",
        &with,
        Some("{\"count\":2}"),
    );
    assert_eq!(keys.status, 200);
    assert_eq!(keys.json()["keys"].as_array().unwrap().len(), 2);
    // A POST with the session but from another site is refused before it reaches the game.
    let forged = request(
        addr,
        "POST",
        "/s/alpha/admin/api/match/pause",
        &[("Cookie", &cookie), ("Origin", "https://elsewhere.example")],
        Some("{}"),
    );
    assert_eq!(forged.status, 403);
    // Nothing the manager answers names a folder or the token.
    let all = String::from_utf8_lossy(&status.body).into_owned();
    assert!(!all.contains(&token));
    assert!(!all.contains(layout.root.to_str().unwrap()));

    // The token rotates without a restart: the game and the manager read the file again.
    secret::write_secret(&layout.admin_token("alpha"), &secret::new_token().unwrap()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let again = request(addr, "GET", "/s/alpha/admin/api/process", &with, None);
    assert_eq!(again.status, 200);

    // A console ticket signs in once.
    let key = secret::read_secret(&layout.manager_key("alpha")).unwrap();
    let ticket = secret::new_ticket(&key, "alpha", rom_fleet::unix_now()).unwrap();
    let target = format!("/s/alpha/admin/login/ticket?t={ticket}");
    let first = get(addr, &target);
    assert_eq!(first.status, 303);
    assert_eq!(first.header("location"), Some("/s/alpha/admin/"));
    let ticket_cookie = cookie_of(&first).unwrap();
    assert_eq!(
        request(
            addr,
            "GET",
            "/s/alpha/admin/api/session",
            &[("Cookie", &ticket_cookie)],
            None
        )
        .status,
        200
    );
    assert_eq!(get(addr, &target).status, 403, "used once");
    let other = secret::new_ticket(&key, "beta", rom_fleet::unix_now()).unwrap();
    assert_eq!(
        get(addr, &format!("/s/alpha/admin/login/ticket?t={other}")).status,
        403,
        "another instance's ticket"
    );

    // The master's key reads the manager's state.
    let master = format!("Bearer {key}");
    let state = request(
        addr,
        "GET",
        "/s/alpha/admin/api/manager/state",
        &[("Authorization", &master)],
        None,
    );
    assert_eq!(state.status, 200);
    assert_eq!(state.json()["game"]["state"], "running");
    assert_eq!(
        request(
            addr,
            "GET",
            "/s/alpha/admin/api/manager/state",
            &[("Authorization", "Bearer wrong")],
            None
        )
        .status,
        401
    );

    // Stopping the game leaves the page up: it shows the state and the last lines.
    let stop = request(
        addr,
        "POST",
        "/s/alpha/admin/api/manager/game/stop",
        &with,
        Some("{}"),
    );
    assert_eq!(stop.status, 200, "{}", String::from_utf8_lossy(&stop.body));
    assert_eq!(stop.json()["game"]["state"], "stopped");
    assert!(!stop.json()["log"].as_array().unwrap().is_empty());
    assert_eq!(get(addr, "/s/alpha/admin/").status, 200);
    let down = request(addr, "GET", "/s/alpha/admin/api/status", &with, None);
    assert_eq!(down.status, 503);
    assert!(down.json()["error"].as_str().unwrap().contains("stopped"));
    let lines = request(addr, "GET", "/s/alpha/admin/api/log", &with, None);
    assert_eq!(lines.status, 200);
    let text = lines.json()["lines"].to_string();
    assert!(text.contains("stopping the game server"));
    assert!(!text.contains(layout.root.to_str().unwrap()), "{text}");
    assert!(read(&layout.env_file("alpha")).contains("ASC_GAME=off"));

    // Started again, the same session still works and the match is back.
    let start = request(
        addr,
        "POST",
        "/s/alpha/admin/api/manager/game/start",
        &with,
        Some("{}"),
    );
    assert_eq!(start.status, 200);
    assert!(wait_for(60, || game.state() == GameState::Running));
    let back = request(addr, "GET", "/s/alpha/admin/api/keys", &with, None);
    assert_eq!(back.status, 200);
    assert_eq!(back.json()["unused"], 2, "{}", back.json());

    // An upgrade to a version that is not built is refused; a fresh match sets the old aside.
    let missing = request(
        addr,
        "POST",
        "/s/alpha/admin/api/manager/upgrade",
        &with,
        Some("{\"version\":\"9.9.9\"}"),
    );
    assert_eq!(missing.status, 409);
    let fresh = request(
        addr,
        "POST",
        "/s/alpha/admin/api/manager/fresh",
        &with,
        Some("{\"confirm\":true,\"options\":{\"humans\":3,\"curfew\":\"sat 00:00-06:00\"}}"),
    );
    assert_eq!(
        fresh.status,
        200,
        "{}",
        String::from_utf8_lossy(&fresh.body)
    );
    let env = read(&layout.env_file("alpha"));
    assert!(env.contains("ASC_MATCH_ARGS=\"--humans 3\""), "{env}");
    assert!(env.contains("ASC_CURFEW=\"sat 00:00-06:00\""), "{env}");
    assert_eq!(
        std::fs::read_dir(layout.instance("alpha").join("matches"))
            .unwrap()
            .count(),
        1
    );
    assert!(wait_for(60, || game.state() == GameState::Running));
    let fresh_keys = request(addr, "GET", "/s/alpha/admin/api/keys", &with, None);
    assert_eq!(
        fresh_keys.json()["unused"],
        0,
        "a new match has no keys yet"
    );

    // Signing out ends the session.
    let out = request(addr, "POST", "/s/alpha/admin/api/logout", &with, Some("{}"));
    assert_eq!(out.status, 200);
    assert_eq!(
        request(addr, "GET", "/s/alpha/admin/api/session", &with, None).status,
        401
    );
    handle.shutdown();
}

#[test]
fn failed_sign_ins_are_slowed_down() {
    let _one = one_at_a_time();
    let layout = Layout::new(folder("manager-throttle"));
    instance_files(&layout, "beta", free_port());
    let handle = Manager::start(ManagerConfig {
        name: "beta".into(),
        layout,
        bind: IpAddr::from([127, 0, 0, 1]),
        port: Some(0),
        launcher: Arc::new(InProcess),
        autostart: false,
    })
    .unwrap();
    let addr = handle.addr();
    let origin = format!("http://{addr}");
    for _ in 0..5 {
        let a = request(
            addr,
            "POST",
            "/s/beta/admin/api/login",
            &[("Origin", &origin)],
            Some("{\"password\":\"wrong\"}"),
        );
        assert_eq!(a.status, 401);
    }
    let right = request(
        addr,
        "POST",
        "/s/beta/admin/api/login",
        &[("Origin", &origin)],
        Some(&format!("{{\"password\":\"{PASSWORD}\"}}")),
    );
    assert_eq!(right.status, 429, "even the right password waits");
    assert!(right.header("retry-after").is_some());
    handle.shutdown();
}
