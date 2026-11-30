// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 187: the admin page of `rom serve`, over loopback HTTP.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use rom_net::{
    AdminConfig, AdminSecret, MatchPlan, Operator, Server, ServerConfig, ServerHandle, Status,
};
use serde_json::{Value, json};

const PASSWORD: &str = "a long admin password";
const TOKEN: &str = "the fleet service's token, long enough";

/// Which secrets a test server has.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Secrets {
    None,
    Password,
    Token,
    Both,
}

/// One server at a time: each loads the rules.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

/// A fresh folder under the build's own temporary folder.
fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("rom-admin-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

type Lines = Arc<Mutex<Vec<String>>>;

/// A server in `<folder>/state` with the admin page on (or off), and its log lines.
fn start(name: &str, admin: bool) -> (ServerHandle, PathBuf, Lines) {
    start_with(
        name,
        if admin {
            Secrets::Password
        } else {
            Secrets::None
        },
    )
}

/// A server with these secrets.
fn start_with(name: &str, secrets: Secrets) -> (ServerHandle, PathBuf, Lines) {
    let root = folder(name);
    let (config, lines) = config_in(&root, secrets);
    (Server::start(config).expect("server"), root, lines)
}

/// The configuration [`start`] uses, in `root`.
fn config_in(root: &std::path::Path, secrets: Secrets) -> (ServerConfig, Lines) {
    let state = root.join("state");
    let lines: Lines = Arc::default();
    let kept = Arc::clone(&lines);
    let config = ServerConfig {
        port: 0,
        state_dir: state.clone(),
        plan: MatchPlan {
            seed: 3,
            style: Some("map.many_worlds".into()),
            humans: 2,
            ..MatchPlan::default()
        },
        autosave: None,
        countdown: Duration::ZERO,
        admin: Some(AdminConfig {
            password: matches!(secrets, Secrets::Password | Secrets::Both)
                .then(|| AdminSecret::password(PASSWORD).unwrap()),
            token: matches!(secrets, Secrets::Token | Secrets::Both)
                .then(|| AdminSecret::token(TOKEN).unwrap()),
            ..AdminConfig::new(&state)
        }),
        log: Arc::new(move |line| {
            eprintln!("[server] {line}");
            kept.lock().unwrap().push(line.to_owned());
        }),
        ..ServerConfig::default()
    };
    (config, lines)
}

/// An HTTP answer.
struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("{e}: {}", self.body))
    }
}

/// A browser-like client of one server.
struct Browser {
    addr: SocketAddr,
    cookie: Option<String>,
    origin: Option<String>,
    extra: Vec<(String, String)>,
}

impl Browser {
    fn new(server: &ServerHandle) -> Self {
        let addr = server.addr();
        let addr = SocketAddr::from(([127, 0, 0, 1], addr.port()));
        Self {
            addr,
            cookie: None,
            origin: Some(format!("http://{addr}")),
            extra: Vec::new(),
        }
    }

    fn send(&self, method: &str, path: &str, body: Option<&str>) -> Answer {
        let mut stream = TcpStream::connect(self.addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(120)))
            .unwrap();
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
            self.addr
        );
        if let Some(cookie) = &self.cookie {
            request.push_str(&format!("Cookie: {cookie}\r\n"));
        }
        if let Some(origin) = &self.origin
            && method == "POST"
        {
            request.push_str(&format!("Origin: {origin}\r\n"));
        }
        for (name, value) in &self.extra {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        let body = body.unwrap_or("");
        if method == "POST" {
            request.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                body.len()
            ));
        }
        request.push_str("\r\n");
        request.push_str(body);
        stream.write_all(request.as_bytes()).unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        let mut lines = head.lines();
        let status = lines
            .next()
            .unwrap()
            .split(' ')
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(n, v)| (n.trim().to_owned(), v.trim().to_owned()))
            .collect();
        Answer {
            status,
            headers,
            body: body.to_owned(),
        }
    }

    fn get(&self, route: &str) -> Answer {
        self.send("GET", &format!("/admin/api/{route}"), None)
    }

    fn post(&self, route: &str, body: &Value) -> Answer {
        self.send(
            "POST",
            &format!("/admin/api/{route}"),
            Some(&body.to_string()),
        )
    }

    fn sign_in(&mut self) -> Answer {
        let answer = self.post("login", &json!({ "password": PASSWORD }));
        assert_eq!(answer.status, 200, "{}", answer.body);
        let cookie = answer.header("set-cookie").unwrap().to_owned();
        self.cookie = Some(cookie.split(';').next().unwrap().to_owned());
        answer
    }
}

/// Every API route, with its method.
const ROUTES: &[(&str, &str)] = &[
    ("GET", "status"),
    ("GET", "metrics"),
    ("GET", "match/options"),
    ("POST", "match/new"),
    ("POST", "match/pause"),
    ("POST", "match/resume"),
    ("POST", "match/save"),
    ("GET", "match/report"),
    ("GET", "presets"),
    ("POST", "presets"),
    ("POST", "presets/delete"),
    ("GET", "keys"),
    ("POST", "keys"),
    ("POST", "keys/withdraw-unused"),
    ("GET", "saves"),
    ("GET", "log"),
    ("POST", "curfew"),
    ("POST", "logout"),
    ("GET", "session"),
];

#[test]
fn without_a_password_the_admin_page_is_not_there() {
    let _alone = one_at_a_time();
    let (server, _, _) = start("off", false);
    let browser = Browser::new(&server);
    for path in ["/admin/", "/admin", "/admin/admin.js", "/admin/api/status"] {
        assert_eq!(browser.send("GET", path, None).status, 404, "{path}");
    }
    assert_eq!(
        browser
            .send("POST", "/admin/api/login", Some(r#"{"password":"x"}"#))
            .status,
        404
    );
    // The status page is as before.
    assert_eq!(browser.send("GET", "/status", None).status, 200);
    server.stop();
}

#[test]
fn the_page_and_its_art_are_served_with_safe_headers() {
    let _alone = one_at_a_time();
    let (server, _, _) = start("page", true);
    let browser = Browser::new(&server);
    let moved = browser.send("GET", "/admin", None);
    assert_eq!(
        (moved.status, moved.header("location")),
        (301, Some("/admin/"))
    );
    let page = browser.send("GET", "/admin/", None);
    assert_eq!(page.status, 200);
    assert!(
        page.header("content-type")
            .unwrap()
            .starts_with("text/html")
    );
    assert!(page.body.contains("admin.js"));
    let policy = page.header("content-security-policy").unwrap();
    assert!(policy.contains("default-src 'none'") && policy.contains("frame-ancestors 'none'"));
    assert_eq!(page.header("x-frame-options"), Some("DENY"));
    assert_eq!(page.header("x-content-type-options"), Some("nosniff"));
    for (path, kind) in [
        ("/admin/admin.js", "text/javascript"),
        ("/admin/admin.css", "text/css"),
        ("/admin/art/chrome/panel_ornate.svg", "image/svg+xml"),
        ("/admin/art/icons/flag.svg", "image/svg+xml"),
        ("/admin/art/maps/map.solar.jpg", "image/jpeg"),
    ] {
        let answer = browser.send("GET", path, None);
        assert_eq!(answer.status, 200, "{path}");
        assert!(
            answer.header("content-type").unwrap().starts_with(kind),
            "{path}"
        );
    }
    for path in [
        "/admin/art/../admin.js",
        "/admin/nothing",
        "/admin/art/x.svg",
    ] {
        assert_eq!(browser.send("GET", path, None).status, 404, "{path}");
    }
    assert_eq!(browser.send("POST", "/admin/", Some("")).status, 405);
    server.stop();
}

#[test]
fn a_wrong_password_is_refused_and_slowed_down() {
    let _alone = one_at_a_time();
    let (server, _, lines) = start("login", true);
    let mut browser = Browser::new(&server);
    for attempt in 0..5 {
        let answer = browser.post(
            "login",
            &json!({ "password": format!("guess number {attempt}") }),
        );
        assert_eq!(answer.status, 401, "attempt {attempt}");
        assert!(answer.header("set-cookie").is_none());
    }
    // The sixth try within the minute is refused even with the right password.
    let blocked = browser.post("login", &json!({ "password": PASSWORD }));
    assert_eq!(blocked.status, 429, "{}", blocked.body);
    assert!(
        blocked
            .header("retry-after")
            .unwrap()
            .parse::<u64>()
            .unwrap()
            >= 1
    );
    assert!(blocked.header("set-cookie").is_none());
    // Another address is not slowed down: nginx tells the server who it is.
    browser.extra = vec![("X-Real-IP".into(), "192.0.2.7".into())];
    let answer = browser.sign_in();
    let cookie = answer.header("set-cookie").unwrap();
    for part in [
        "HttpOnly",
        "SameSite=Strict",
        "Path=/admin/",
        "Max-Age=43200",
    ] {
        assert!(cookie.contains(part), "{cookie}");
    }
    assert!(!cookie.contains("Secure"), "{cookie}");
    // Over https (behind nginx) the cookie is Secure.
    let mut secure = Browser::new(&server);
    secure.extra = vec![
        ("X-Real-IP".into(), "192.0.2.8".into()),
        ("X-Forwarded-Proto".into(), "https".into()),
    ];
    secure.origin = Some(format!("https://{}", secure.addr));
    assert!(
        secure
            .sign_in()
            .header("set-cookie")
            .unwrap()
            .contains("; Secure")
    );
    // The failures are logged, without what was typed.
    let lines = lines.lock().unwrap().join("\n");
    assert!(lines.contains("wrong password from 127.0.0.1"), "{lines}");
    assert!(
        !lines.contains("guess number") && !lines.contains(PASSWORD),
        "{lines}"
    );
    server.stop();
}

#[test]
fn every_route_needs_the_session_and_every_post_the_same_origin() {
    let _alone = one_at_a_time();
    let (server, root, _) = start("session", true);
    let mut browser = Browser::new(&server);
    for (method, route) in ROUTES {
        let path = format!("/admin/api/{route}");
        let answer = browser.send(method, &path, (*method == "POST").then_some("{}"));
        assert_eq!(answer.status, 401, "{method} {route}");
    }
    // A cookie that is not a session's.
    browser.cookie = Some("rom_admin=0123456789abcdef".into());
    assert_eq!(browser.get("status").status, 401);
    browser.sign_in();
    // With the session, the status answers, and names no folder.
    let status = browser.get("status");
    assert_eq!(status.status, 200, "{}", status.body);
    let value = status.json();
    assert_eq!(value["status"]["phase"], "lobby");
    assert_eq!(value["status"]["seats"].as_array().unwrap().len(), 2);
    assert!(value["process"]["uptimeSeconds"].is_u64());
    assert!(!status.body.contains(root.to_str().unwrap()));
    assert_eq!(browser.get("session").status, 200);
    // A POST from another site, or without any origin, is refused.
    browser.origin = Some("https://elsewhere.example".into());
    assert_eq!(browser.post("match/pause", &json!({})).status, 403);
    browser.origin = None;
    assert_eq!(browser.post("match/pause", &json!({})).status, 403);
    browser.origin = Some(format!("http://{}", browser.addr));
    assert_eq!(browser.post("match/pause", &json!({})).status, 200);
    // Bodies are bounded.
    let big = format!("{{\"text\":\"{}\"}}", "x".repeat(70 * 1024));
    assert_eq!(
        browser.send("POST", "/admin/api/curfew", Some(&big)).status,
        413
    );
    // Signing out ends the session.
    let out = browser.post("logout", &json!({}));
    assert!(out.header("set-cookie").unwrap().contains("Max-Age=0"));
    assert_eq!(browser.get("status").status, 401);
    server.stop();
}

#[test]
fn keys_are_issued_once_and_unused_ones_withdrawn() {
    let _alone = one_at_a_time();
    let (server, _, _) = start("keys", true);
    let mut browser = Browser::new(&server);
    browser.sign_in();
    assert_eq!(
        browser.get("keys").json(),
        json!({ "unused": 0, "used": 0 })
    );
    assert_eq!(browser.post("keys", &json!({ "count": 9 })).status, 400);
    let issued = browser.post("keys", &json!({ "count": 3 })).json();
    let keys: Vec<&str> = issued["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_str().unwrap())
        .collect();
    assert_eq!(keys.len(), 3);
    assert!(
        keys.iter()
            .all(|k| k.len() == 35 && k.matches('-').count() == 3)
    );
    assert_eq!(issued["counts"], json!({ "unused": 3, "used": 0 }));
    assert_eq!(browser.get("keys").json()["unused"], 3);
    // Keys are shown once: neither the status nor the log carries them.
    let log = browser.get("log").body;
    assert!(keys.iter().all(|k| !log.contains(k)), "{log}");
    assert!(log.contains("issued 3 join key(s)"), "{log}");
    assert!(keys.iter().all(|k| !browser.get("status").body.contains(k)));
    assert_eq!(
        browser
            .post("keys/withdraw-unused", &json!({ "confirm": false }))
            .status,
        400
    );
    let withdrawn = browser
        .post("keys/withdraw-unused", &json!({ "confirm": true }))
        .json();
    assert_eq!(withdrawn["withdrawn"], 3);
    assert_eq!(withdrawn["counts"], json!({ "unused": 0, "used": 0 }));
    server.stop();
}

#[test]
fn presets_round_trip_starting_from_the_slow_games() {
    let _alone = one_at_a_time();
    let (server, root, _) = start("presets", true);
    let mut browser = Browser::new(&server);
    browser.sign_in();
    let names = |value: &Value| -> Vec<String> {
        value["presets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let defaults = browser.get("presets").json();
    assert_eq!(
        names(&defaults),
        [
            "All day - about 8 h",
            "Long evening - about 3.5 h",
            "Three days - about 3 days",
            "Week - about 6 days",
            "Weekend - about 15 h"
        ]
    );
    assert_eq!(defaults["presets"][4]["options"]["gather_rate"], 10);
    let options = json!({
        "style": "map.solar", "seed": 42, "humans": 1,
        "computers": [{ "profile": "balanced", "difficulty": "easiest" }],
        "gather_rate": 25, "research_speed": 50, "curfew": "Mon-Fri 22:00-07:00",
    });
    let saved = browser.post(
        "presets",
        &json!({ "name": "Friday night", "options": options }),
    );
    assert_eq!(saved.status, 200, "{}", saved.body);
    let saved = saved.json();
    assert_eq!(names(&saved).len(), 6);
    let mine = saved["presets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Friday night")
        .unwrap();
    assert_eq!(mine["options"]["seed"], 42);
    assert_eq!(mine["options"]["curfew"], "mon-fri 22:00-07:00");
    assert_eq!(mine["options"]["takeover"]["difficulty"], "moderate");
    assert!(root.join("ascension-presets.json").is_file());
    assert_eq!(browser.get("presets").json(), saved);
    // Checked like a new match.
    for bad in [
        json!({ "gather_rate": 3 }),
        json!({ "style": "map.nowhere" }),
        json!({ "humans": 8, "computers": [{ "profile": "balanced", "difficulty": "easiest" }] }),
        json!({ "factions": ["nation.nobody"] }),
        json!({ "curfew": "funday 10:00-11:00" }),
        json!({ "home_size": "128" }),
    ] {
        let answer = browser.post("presets", &json!({ "name": "Bad", "options": bad }));
        assert_eq!(answer.status, 400, "{bad}: {}", answer.body);
    }
    assert_eq!(
        browser
            .post("presets", &json!({ "name": "../x", "options": {} }))
            .status,
        400
    );
    let left = browser.post("presets/delete", &json!({ "name": "Friday night" }));
    assert_eq!(names(&left.json()).len(), 5);
    assert_eq!(
        browser
            .post("presets/delete", &json!({ "name": "Friday night" }))
            .status,
        404
    );
    server.stop();
}

#[test]
fn the_curfew_check_answers_row_by_row() {
    let _alone = one_at_a_time();
    let (server, _, _) = start("curfew", true);
    let mut browser = Browser::new(&server);
    browser.sign_in();
    let week = [true, true, true, true, true, false, false];
    let checked = browser
        .post(
            "curfew",
            &json!({ "rows": [
                { "days": week, "from": "22:00", "to": "07:00" },
                { "days": [false, false, false, false, false, false, false], "from": "08:00", "to": "10:00" },
                { "days": week, "from": "10:00", "to": "10:00" },
                { "days": [true, false, false, false, false, false, false], "from": "08:00", "to": "10:00" },
            ] }),
        )
        .json();
    assert_eq!(checked["errors"][0], Value::Null);
    assert!(
        checked["errors"][1]
            .as_str()
            .unwrap()
            .contains("at least one day")
    );
    assert!(
        checked["errors"][2]
            .as_str()
            .unwrap()
            .contains("both 10:00")
    );
    assert_eq!(checked["errors"][3], Value::Null);
    assert_eq!(checked["roster"], "");
    let good = browser
        .post(
            "curfew",
            &json!({ "rows": [
                { "days": week, "from": "22:00", "to": "07:00" },
                { "days": [true, false, false, false, false, false, false], "from": "08:00", "to": "10:00" },
            ] }),
        )
        .json();
    assert_eq!(good["errors"], json!([null, null]));
    assert_eq!(good["roster"], "mon-fri 22:00-07:00; mon 08:00-10:00");
    assert_eq!(good["strip"].as_str().unwrap().len(), 7 * 24 * 4);
    let loaded = browser
        .post("curfew", &json!({ "text": "sat,sun 00:00-10:00" }))
        .json();
    assert_eq!(
        loaded["rows"],
        json!([{ "days": [false, false, false, false, false, true, true], "from": "00:00", "to": "10:00" }])
    );
    let wrong = browser
        .post("curfew", &json!({ "text": "mon 25:00-07:00" }))
        .json();
    assert!(wrong["error"].as_str().unwrap().contains("is not a time"));
    server.stop();
}

#[test]
fn a_new_match_sets_the_old_one_aside_and_starts_with_the_options_given() {
    let _alone = one_at_a_time();
    let (server, root, _) = start("new-match", true);
    let mut browser = Browser::new(&server);
    browser.sign_in();
    browser.post("keys", &json!({ "count": 2 }));
    let before = browser.get("match/options").json();
    assert_eq!(before["running"], Value::Null);
    assert_eq!(before["current"]["seed"], 3);
    assert_eq!(before["current"]["humans"], 2);
    assert!(before["choices"]["factions"].as_array().unwrap().len() > 2);
    let options = json!({
        "style": "map.solar", "seed": 11, "humans": 1, "speed": 150,
        "computers": [{ "profile": "balanced", "difficulty": "easiest" },
                      { "profile": "balanced", "difficulty": "tough" }],
        "factions": ["", before["choices"]["factions"][1]["key"]],
        "on_disconnect": "idle", "wait_seconds": 300,
        "curfew": "sat,sun 00:00-10:00", "gather_rate": 10, "research_speed": 10,
    });
    let refused = browser.post("match/new", &json!({ "name": "Test", "options": options }));
    assert_eq!(refused.status, 400, "confirm is needed");
    let answer = browser.post(
        "match/new",
        &json!({ "confirm": true, "name": "Test match", "options": options }),
    );
    assert_eq!(answer.status, 200, "{}", answer.body);
    let kept = answer.json()["kept"].as_str().unwrap().to_owned();
    assert!(!answer.body.contains(root.to_str().unwrap()));
    // The old folder is kept under a dated name, with its server database.
    let archive = root.join("ascension-matches");
    assert!(archive.join(&kept).join("server.db").is_file());
    // The new match: three seats, the options as given, no keys yet.
    let status = browser.get("status").json();
    assert_eq!(status["status"]["phase"], "lobby");
    assert_eq!(status["status"]["seats"].as_array().unwrap().len(), 3);
    assert_eq!(status["status"]["speed"], 150);
    assert_eq!(status["status"]["on_disconnect"], "idle");
    assert_eq!(status["status"]["curfew"], "sat,sun 00:00-10:00");
    assert_eq!(
        status["status"]["seats"][1]["faction"],
        before["choices"]["factions"][1]["key"]
    );
    assert_eq!(status["match"]["name"], "Test match");
    assert_eq!(
        browser.get("keys").json(),
        json!({ "unused": 0, "used": 0 })
    );
    let after = browser.get("match/options").json();
    assert_eq!(after["running"]["name"], "Test match");
    assert_eq!(after["running"]["options"]["seed"], 11);
    assert_eq!(after["running"]["options"]["gather_rate"], 10);
    assert_eq!(after["archived"], json!([{ "name": kept }]));
    let saves = browser.get("saves").json();
    assert_eq!(saves["archived"], json!([{ "name": kept }]));
    // A player joins the new match with a new key.
    let key = browser.post("keys", &json!({ "count": 1 })).json()["keys"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let (_conn, welcome) =
        rom_net::hello(&server.local_url(), &rom_net::Credential::Key(key), "Ada")
            .expect("joins the new match");
    assert_eq!(welcome.seat, 0);
    // A bad set of options changes nothing.
    let bad = browser.post(
        "match/new",
        &json!({ "confirm": true, "options": { "research_speed": 3 } }),
    );
    assert_eq!(bad.status, 400);
    assert_eq!(system_folders(&archive), 1);
    server.stop();
}

fn system_folders(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |d| d.count())
}

/// Waits until the server's status satisfies `test`.
fn until(server: &ServerHandle, what: &str, test: impl Fn(&Status) -> bool) -> Status {
    let deadline = std::time::Instant::now() + Duration::from_secs(300);
    loop {
        let status = server.status();
        if test(&status) {
            return status;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for {what}: {status:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_match_in_play_is_saved_before_it_is_set_aside_and_a_restart_keeps_its_settings() {
    let _alone = one_at_a_time();
    let root = folder("in-play");
    let (mut config, _) = config_in(&root, Secrets::Password);
    config.plan = MatchPlan {
        seed: 3,
        style: Some("map.solar".into()),
        home_size: Some(64),
        humans: 1,
        ..MatchPlan::default()
    };
    config.speed = 400;
    let server = Server::start(config.clone()).expect("server");
    let mut browser = Browser::new(&server);
    browser.sign_in();
    server.command(Operator::Start);
    until(&server, "play", |s| s.phase == "playing" && s.tick >= 40);
    // Pause and resume reach the match.
    assert_eq!(browser.post("match/pause", &json!({})).status, 200);
    until(&server, "the pause", |s| s.paused_by.is_some());
    assert_eq!(browser.post("match/resume", &json!({})).status, 200);
    until(&server, "the resume", |s| s.paused_by.is_none());
    let saved = browser.post("match/save", &json!({})).json();
    let name = saved["name"].as_str().unwrap().to_owned();
    assert!(
        name.starts_with("manual-") && name.ends_with(".rom"),
        "{name}"
    );
    until(&server, "the save", |s| {
        s.last_save.as_deref() == Some(name.as_str())
    });
    let saves = browser.get("saves").json();
    assert_eq!(saves["saves"][0]["name"], name.as_str());
    let options = json!({
        "style": "map.solar", "seed": 5, "humans": 1, "computers": [], "home_size": 64,
        "on_disconnect": "idle", "wait_seconds": 30, "autosave_minutes": 0,
    });
    let answer = browser.post(
        "match/new",
        &json!({ "confirm": true, "name": "Second", "options": options }),
    );
    assert_eq!(answer.status, 200, "{}", answer.body);
    let kept = answer.json()["kept"].as_str().unwrap().to_owned();
    let old = root.join("ascension-matches").join(&kept);
    assert!(
        old.join("saves/autosave.rom").is_file(),
        "saved before set aside"
    );
    assert!(old.join("saves").join(&name).is_file());
    let status = server.status();
    assert_eq!((status.phase.as_str(), status.tick), ("lobby", 0));
    assert_eq!(status.on_disconnect, "idle");
    assert!(
        browser.get("saves").json()["saves"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    server.stop();
    // A restart (`--resume`) takes back the settings the match was set up with.
    let resumed = Server::start(ServerConfig {
        resume: true,
        ..config
    })
    .expect("resumed");
    let status = resumed.status();
    assert_eq!(status.on_disconnect, "idle");
    assert_eq!(status.seats.len(), 1);
    let mut browser = Browser::new(&resumed);
    browser.sign_in();
    assert_eq!(
        browser.get("match/options").json()["running"]["name"],
        "Second"
    );
    resumed.stop();
}

#[test]
fn a_local_service_calls_the_api_with_its_token() {
    let _alone = one_at_a_time();
    let (server, _, lines) = start_with("token", Secrets::Both);
    let mut service = Browser::new(&server);
    // A service sends no Origin and has no cookie.
    service.origin = None;
    service.extra = vec![("Authorization".into(), format!("Bearer {TOKEN}"))];
    assert_eq!(service.get("session").status, 200);
    let status = service.get("status");
    assert_eq!(status.status, 200, "{}", status.body);
    assert_eq!(status.json()["status"]["phase"], "lobby");
    assert_eq!(service.post("match/pause", &json!({})).status, 200);
    let keys = service.post("keys", &json!({ "count": 1 }));
    assert_eq!(keys.status, 200, "{}", keys.body);
    // A wrong token is refused, even with a good session cookie beside it.
    let mut browser = Browser::new(&server);
    browser.sign_in();
    assert_eq!(browser.get("status").status, 200);
    browser.extra = vec![("Authorization".into(), "Bearer not the token at all".into())];
    assert_eq!(browser.get("status").status, 401);
    service.extra = vec![("Authorization".into(), format!("Bearer {TOKEN}x"))];
    assert_eq!(service.post("match/pause", &json!({})).status, 401);
    let lines = lines.lock().unwrap().join("\n");
    assert!(lines.contains("wrong token from"), "{lines}");
    assert!(!lines.contains(TOKEN), "{lines}");
    server.stop();
}

#[test]
fn with_a_token_and_no_password_only_the_api_answers() {
    let _alone = one_at_a_time();
    let (server, _, _) = start_with("token-only", Secrets::Token);
    let mut service = Browser::new(&server);
    for path in ["/admin/", "/admin/admin.js", "/admin/art/chrome/panel.svg"] {
        assert_eq!(service.send("GET", path, None).status, 404, "{path}");
    }
    let login = service.post("login", &json!({ "password": PASSWORD }));
    assert_eq!(login.status, 404);
    assert_eq!(service.get("status").status, 401);
    service.extra = vec![("Authorization".into(), format!("Bearer {TOKEN}"))];
    assert_eq!(service.get("status").status, 200);
    assert_eq!(service.get("match/options").status, 200);
    server.stop();
}

#[test]
fn the_page_works_under_a_path_prefix() {
    let _alone = one_at_a_time();
    let root = folder("prefix");
    let (mut config, _) = config_in(&root, Secrets::Password);
    config.path = "/s/x/".into();
    let server = Server::start(config).expect("server");
    let browser = Browser::new(&server);
    let moved = browser.send("GET", "/s/x/admin", None);
    assert_eq!(moved.header("location"), Some("/s/x/admin/"));
    let page = browser.send("GET", "/s/x/admin/", None);
    assert_eq!(page.status, 200);
    // Every address in the page and its script is relative to where it was loaded.
    let script = browser.send("GET", "/s/x/admin/admin.js", None);
    assert_eq!(script.status, 200);
    for text in [&page.body, &script.body] {
        assert!(!text.contains("\"/admin") && !text.contains("`/admin"));
        assert!(!text.contains("\"/api") && !text.contains("`/api"));
    }
    assert!(script.body.contains("fetch(`api/${path}`"));
    assert_eq!(
        browser
            .send("GET", "/s/x/admin/art/chrome/panel.svg", None)
            .status,
        200
    );
    assert_eq!(browser.send("GET", "/admin/", None).status, 404);
    let mut browser = browser;
    let answer = browser.send(
        "POST",
        "/s/x/admin/api/login",
        Some(&json!({ "password": PASSWORD }).to_string()),
    );
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert!(
        answer
            .header("set-cookie")
            .unwrap()
            .contains("Path=/s/x/admin/")
    );
    browser.cookie = Some(
        answer
            .header("set-cookie")
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .into(),
    );
    assert_eq!(
        browser.send("GET", "/s/x/admin/api/status", None).status,
        200
    );
    server.stop();
}
