// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 189: the router in front of real game servers. HTTP and WebSocket to a server that
//! keeps its `--path` prefix and to one behind a route that takes it off, the admin page to an
//! instance's manager, the forwarded headers, the body limit, the default instance on `/ws`
//! and `/status`, a stopped instance's 503, and the idle WebSocket timeout.

mod common;

use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use common::*;
use rom_fleet::game::GameState;
use rom_fleet::layout::Layout;
use rom_fleet::manager::{Manager, ManagerConfig};
use rom_fleet::router::{self, Limits, Route, Routes, Table};
use rom_net::{AdminConfig, AdminSecret, Credential, MatchPlan, Server, ServerConfig};

/// A router on a free port.
fn start_router(routes: &Routes, limits: Limits) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let routes = Arc::clone(routes);
    let handler: rom_fleet::http::Handler =
        Arc::new(move |stream, request| router::proxy(stream, &request, &routes, &limits));
    std::thread::spawn(move || {
        rom_fleet::http::accept_loop(listener, Arc::new(AtomicBool::new(false)), 64, handler)
    });
    addr
}

#[test]
fn the_router_carries_http_and_websocket_to_real_servers() {
    let _one = one_at_a_time();
    // "alpha": run by its manager, the game at --path /s/alpha/, the path passed on as it is.
    let layout = Layout::new(folder("router"));
    let alpha_port = free_port();
    instance_files(&layout, "alpha", alpha_port);
    let manager = Manager::start(ManagerConfig {
        name: "alpha".into(),
        layout: layout.clone(),
        bind: IpAddr::from([127, 0, 0, 1]),
        port: Some(0),
        launcher: Arc::new(InProcess),
        autostart: true,
    })
    .unwrap();
    let game = manager.manager().game();
    assert!(wait_for(60, || game.state() == GameState::Running));
    // "beta": a plain rom serve at --path /s/beta/ behind a route that takes the prefix off.
    let beta_state = layout.root.join("beta-state");
    let mut admin = AdminConfig::new(&beta_state);
    admin.token = Some(AdminSecret::token("beta's token, long enough").unwrap());
    let beta = Server::start(ServerConfig {
        port: 0,
        path: "/s/beta/".into(),
        state_dir: beta_state,
        plan: MatchPlan {
            seed: 5,
            humans: 2,
            ..MatchPlan::default()
        },
        autosave: None,
        countdown: Duration::ZERO,
        admin: Some(admin),
        ..ServerConfig::default()
    })
    .unwrap();

    let mut table = Table::default();
    table.routes.insert(
        "alpha".into(),
        Route {
            game: SocketAddr::from(([127, 0, 0, 1], alpha_port)),
            manager: Some(manager.addr()),
            strip: false,
            down: None,
        },
    );
    table.routes.insert(
        "beta".into(),
        Route {
            game: beta.addr(),
            manager: None,
            strip: true,
            down: None,
        },
    );
    let routes: Routes = Arc::new(RwLock::new(table));
    let router = start_router(
        &routes,
        Limits {
            idle: Duration::from_secs(1),
            ..Limits::default()
        },
    );

    // HTTP, both kinds of route.
    for name in ["alpha", "beta"] {
        let status = get(router, &format!("/s/{name}/status"));
        assert_eq!(status.status, 200, "{name}");
        assert_eq!(status.json()["phase"], "lobby");
    }
    assert_eq!(
        get(router, "/s/beta/admin/").status,
        503,
        "no manager for beta"
    );
    assert_eq!(get(router, "/s/nobody/status").status, 404);
    assert_eq!(get(router, "/s/alpha").status, 301);

    // The admin page through the router, signed in over "https" as nginx would say: the
    // forwarded protocol reaches the manager, whose cookie is then Secure.
    let page = get(router, "/s/alpha/admin/");
    assert_eq!(page.status, 200);
    let host = router.to_string();
    let login = request(
        router,
        "POST",
        "/s/alpha/admin/api/login",
        &[
            ("Origin", &format!("https://{host}")),
            ("X-Forwarded-Proto", "https"),
            ("X-Real-IP", "203.0.113.9"),
        ],
        Some(&format!("{{\"password\":\"{PASSWORD}\"}}")),
    );
    assert_eq!(
        login.status,
        200,
        "{}",
        String::from_utf8_lossy(&login.body)
    );
    assert!(login.header("set-cookie").unwrap().contains("Secure"));
    let cookie = cookie_of(&login).unwrap();
    let https = format!("https://{host}");
    let with = [
        ("Cookie", cookie.as_str()),
        ("Origin", https.as_str()),
        ("X-Forwarded-Proto", "https"),
    ];
    let keys = request(
        router,
        "POST",
        "/s/alpha/admin/api/keys",
        &with,
        Some("{\"count\":1}"),
    );
    assert_eq!(keys.status, 200, "{}", String::from_utf8_lossy(&keys.body));
    let alpha_key = keys.json()["keys"][0].as_str().unwrap().to_owned();

    // Bodies over 64 KiB stop at the router.
    let big = format!("{{\"password\":\"{}\"}}", "x".repeat(70 * 1024));
    let refused = request(
        router,
        "POST",
        "/s/alpha/admin/api/login",
        &[("Origin", &format!("http://{host}"))],
        Some(&big),
    );
    assert_eq!(refused.status, 413);

    // WebSocket: a player joins each server through the router.
    let (connection, welcome) = rom_net::hello(
        &format!("http://{router}/s/alpha/"),
        &Credential::Key(alpha_key),
        "Ada",
    )
    .expect("join alpha through the router");
    assert_eq!(welcome.seat, 0);
    drop(connection);
    let beta_key = beta.add_keys(2, false).unwrap();
    let (connection, _) = rom_net::hello(
        &format!("http://{router}/s/beta/"),
        &Credential::Key(beta_key[0].clone()),
        "Ben",
    )
    .expect("join beta through a stripping route");
    drop(connection);

    // The default instance answers the old links.
    assert_eq!(get(router, "/status").status, 404);
    routes.write().unwrap().default = Some("beta".into());
    let old = get(router, "/status");
    assert_eq!(old.status, 200);
    assert_eq!(old.json()["phase"], "lobby");
    let (connection, _) = rom_net::hello(
        &format!("http://{router}/"),
        &Credential::Key(beta_key[1].clone()),
        "Cy",
    )
    .expect("join the default instance on /ws");
    drop(connection);

    // A WebSocket with no traffic is dropped after the idle time.
    let raw = TcpStream::connect(router).unwrap();
    let (mut ws, _) =
        tungstenite::client::client(format!("ws://{router}/s/beta/ws"), raw.try_clone().unwrap())
            .expect("handshake");
    raw.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let opened = Instant::now();
    let read = ws.read();
    assert!(read.is_err() || matches!(read, Ok(tungstenite::Message::Close(_))));
    let quiet = opened.elapsed();
    assert!(
        quiet >= Duration::from_millis(900) && quiet < Duration::from_secs(8),
        "{quiet:?}"
    );
    drop(raw);

    // A stopped instance answers 503 with a short page, on its paths and the old ones.
    if let Some(route) = routes.write().unwrap().routes.get_mut("beta") {
        route.down = Some("stopped".into());
    }
    let stopped = get(router, "/s/beta/status");
    assert_eq!(stopped.status, 503);
    assert!(String::from_utf8_lossy(&stopped.body).contains("beta is stopped"));
    assert_eq!(get(router, "/ws").status, 503);
    beta.stop();
    manager.shutdown();
}
