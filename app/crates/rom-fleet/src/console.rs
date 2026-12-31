// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The console, `/fleet/` (`docs/server-fleet.md` sections 9 and 13): its page (task 190;
//! plain HTML, CSS and script compiled into the binary, in the admin page's look and art) and
//! its API, `/fleet/api/v1/`, behind the login chosen at launch ([`crate::auth`]).
//!
//! - A sign-in opens a session: 32 random bytes from the operating system in the cookie
//!   `rom_fleet` (`HttpOnly`, `SameSite=Strict`, `Path=/fleet/`, `Secure` behind https,
//!   12 h). Failed sign-ins are limited per address.
//! - Every route but the sign-in answers 401 without a session (or ArchiSource's principal).
//! - Every POST and DELETE needs an `Origin` (or `Referer`) equal to the console's own.
//! - Every action is written to the audit with who did it.
//! - No answer carries a folder or file path; secrets appear only once, in the answer of the
//!   action that made them (create, token, password, ticket).

use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::auth::Login;
use crate::http::{self, Reply, Request, Sessions, Throttle};
use crate::master::{CreateRequest, Fleet};
use crate::registry::{Instance, State};
use crate::{FleetError, versions};

/// The console's session cookie.
const COOKIE: &str = "rom_fleet";
/// Its path.
const COOKIE_PATH: &str = "/fleet/";
/// The API's prefix.
const PREFIX: &str = "/fleet/api/v1/";

/// The console page (task 190).
const PAGE: &str = include_str!("../page/console.html");
const PAGE_SCRIPT: &str = include_str!("../page/console.js");
const PAGE_STYLE: &str = include_str!("../page/console.css");

/// One of the console page's files by its address below `/fleet/`: the page, its script and
/// style, and the admin page's style, art and curfew editor (`rom_net`'s, so both pages look
/// and edit alike).
pub fn page_file(sub: &str) -> Option<(&'static str, &'static [u8])> {
    match sub {
        "" | "index.html" => Some(("text/html; charset=utf-8", PAGE.as_bytes())),
        "console.js" => Some(("text/javascript; charset=utf-8", PAGE_SCRIPT.as_bytes())),
        "console.css" => Some(("text/css; charset=utf-8", PAGE_STYLE.as_bytes())),
        "admin.css" => rom_net::server::admin_page_file("admin.css"),
        "curfew.js" => rom_net::server::admin_page_file("curfew.js"),
        _ if sub.starts_with("art/") => rom_net::server::admin_page_file(sub),
        _ => None,
    }
}

/// The console API.
pub struct Console {
    fleet: Arc<Fleet>,
    login: Arc<dyn Login>,
    sessions: Mutex<Sessions>,
    throttle: Mutex<Throttle>,
}

/// The answer of a failed action.
fn failure(error: &FleetError) -> Reply {
    match error {
        FleetError::Invalid(why) => Reply::error("400 Bad Request", why),
        FleetError::NotFound(what) => Reply::error("404 Not Found", &format!("no such {what}")),
        FleetError::Refused(why) => Reply::error("409 Conflict", why),
        FleetError::Command(why) => Reply::error("502 Bad Gateway", why),
        FleetError::Io(e) => Reply::error(
            "500 Internal Server Error",
            &format!("a file operation failed: {}", e.kind()),
        ),
        FleetError::Sql(_) => Reply::error("500 Internal Server Error", "the registry failed"),
        FleetError::Random(_) => Reply::error(
            "500 Internal Server Error",
            "no random bytes from the system",
        ),
    }
}

/// An instance as the console sees it: no path, no secret.
pub fn instance_json(fleet: &Fleet, i: &Instance) -> Value {
    let sample = fleet
        .with_registry(|r| r.latest_sample(&i.name))
        .ok()
        .flatten();
    json!({
        "name": i.name,
        "title": i.title,
        "version": i.version,
        "state": i.state,
        "port": i.port,
        "public": i.public,
        "default": i.is_default,
        "adopted": i.external,
        "memoryMax": i.memory_max,
        "cpuQuota": i.cpu_quota,
        "created": i.created,
        "updated": i.updated,
        "live": fleet.live(&i.name),
        "game": if i.state == State::Running { fleet.game_state(&i.name) } else { None },
        "sample": sample,
        "spark": fleet
            .with_registry(|r| r.spark(
                &i.name,
                crate::unix_now() as i64 - 24 * 3600,
                crate::usage::SPARK_BUCKET,
            ))
            .unwrap_or_default(),
        "routes": (i.state != State::Archived).then(|| json!({
            "play": format!("/s/{}/", i.name),
            "admin": (!i.external).then(|| format!("/s/{}/admin/", i.name)),
        })),
    })
}

impl Console {
    /// The console of a fleet with a login.
    pub fn new(fleet: Arc<Fleet>, login: Arc<dyn Login>) -> Arc<Self> {
        Arc::new(Self {
            fleet,
            login,
            sessions: Mutex::new(Sessions::new(32)),
            throttle: Mutex::new(Throttle::default()),
        })
    }

    /// Answers a request under `/fleet/`.
    pub fn serve(&self, mut stream: TcpStream, request: &Request) {
        let reply = match request.path.strip_prefix(PREFIX) {
            Some(route) => self.api(&mut stream, request, route),
            None if request.method == "GET" => {
                match page_file(request.path.strip_prefix("/fleet/").unwrap_or("")) {
                    Some((kind, bytes)) => Reply::file(kind, bytes),
                    None => Reply::error("404 Not Found", "not found"),
                }
            }
            None => Reply::error("405 Method Not Allowed", "only GET here"),
        };
        reply.write(&mut stream);
    }

    fn who(&self, request: &Request) -> Option<String> {
        if let Some(token) = request.cookie(COOKIE)
            && let Some(who) = self.sessions.lock().ok()?.who(&token)
        {
            return Some(who);
        }
        self.login.principal(request)
    }

    fn audit(&self, who: &str, action: &str, target: &str, outcome: &str) {
        let _ = self
            .fleet
            .with_registry(|r| r.audit(who, action, target, outcome));
    }

    fn api(&self, stream: &mut TcpStream, request: &Request, route: &str) -> Reply {
        let method = request.method.as_str();
        if !matches!(method, "GET" | "POST" | "DELETE") {
            return Reply::error("405 Method Not Allowed", "only GET, POST and DELETE here");
        }
        let writes = method != "GET";
        if writes && !request.same_origin() {
            crate::log(&format!(
                "console: refused a cross-site {method} from {}",
                request.client_ip()
            ));
            return Reply::error("403 Forbidden", "cross-site request refused");
        }
        if route == "login" && method == "POST" {
            return match request.read_json(stream) {
                Ok(body) => self.sign_in(request, &body),
                Err(reply) => reply,
            };
        }
        let who = self.who(request);
        if route == "session" && method == "GET" {
            return match who {
                Some(who) => {
                    Reply::ok(&json!({ "ok": true, "who": who, "auth": self.login.kind() }))
                }
                None => Reply::json(
                    "401 Unauthorized",
                    &json!({
                        "error": "sign in first",
                        "auth": self.login.kind(),
                        "login": self.login.login_page(),
                    }),
                ),
            };
        }
        let Some(who) = who else {
            return Reply::error("401 Unauthorized", "sign in first");
        };
        let body = if method == "POST" {
            match request.read_json(stream) {
                Ok(body) => body,
                Err(reply) => return reply,
            }
        } else {
            Value::Null
        };
        if route == "logout" && method == "POST" {
            if let Some(token) = request.cookie(COOKIE)
                && let Ok(mut s) = self.sessions.lock()
            {
                s.close(&token);
            }
            self.audit(&who, "logout", "", "ok");
            return Reply::ok(&json!({ "ok": true })).with(http::clear_cookie(COOKIE, COOKIE_PATH));
        }
        let parts: Vec<&str> = route.trim_end_matches('/').split('/').collect();
        let (action, target, outcome) = self.route(method, &parts, &body, request);
        // Checking a curfew roster changes nothing.
        if writes && parts != ["curfew"] {
            let text = match &outcome {
                Ok(_) => "ok".to_owned(),
                Err(e) => e.to_string(),
            };
            self.audit(&who, &action, &target, &text);
            crate::log(&format!("console: {who} {action} {target}: {text}"));
        }
        match outcome {
            Ok(reply) => reply,
            Err(e) => failure(&e),
        }
    }

    fn sign_in(&self, request: &Request, body: &Value) -> Reply {
        let ip = request.client_ip();
        if let Some(left) = self.throttle.lock().ok().and_then(|t| t.blocked(ip)) {
            return Throttle::refusal(left);
        }
        match self.login.sign_in(body) {
            Ok(who) => {
                if let Ok(mut t) = self.throttle.lock() {
                    t.succeeded(ip);
                }
                let token = match self.sessions.lock().map(|mut s| s.open(&who)) {
                    Ok(Ok(token)) => token,
                    _ => return Reply::error("500 Internal Server Error", "no session"),
                };
                self.audit(&who, "login", "", "ok");
                crate::log(&format!("console: {who} signed in from {ip}"));
                Reply::ok(&json!({ "ok": true, "who": who })).with(http::session_cookie(
                    COOKIE,
                    &token,
                    COOKIE_PATH,
                    request.secure(),
                ))
            }
            Err(why) => {
                if self.login.kind() == "token" {
                    if let Ok(mut t) = self.throttle.lock() {
                        t.failed(ip);
                    }
                    self.audit(&format!("unknown from {ip}"), "login", "", "refused");
                    crate::log(&format!("console: a failed sign-in from {ip}"));
                    Reply::error("401 Unauthorized", &why)
                } else {
                    Reply::error("400 Bad Request", &why)
                }
            }
        }
    }

    /// One route: the audit's action and target, and the answer.
    fn route(
        &self,
        method: &str,
        parts: &[&str],
        body: &Value,
        request: &Request,
    ) -> (String, String, Result<Reply, FleetError>) {
        let fleet = &self.fleet;
        let text = |key: &str| {
            body.get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        };
        let flag = |key: &str| body.get(key).and_then(Value::as_bool).unwrap_or(false);
        let ok = || Ok(Reply::ok(&json!({ "ok": true })));
        match (method, parts) {
            ("GET", ["instances"]) => {
                let list = fleet.instances().map(|all| {
                    let items: Vec<Value> = all.iter().map(|i| instance_json(fleet, i)).collect();
                    Reply::ok(&json!({ "instances": items }))
                });
                ("list".into(), String::new(), list)
            }
            ("POST", ["instances"]) => {
                let request = CreateRequest {
                    name: text("name"),
                    title: text("title"),
                    version: text("version"),
                    options: body.get("options").cloned(),
                    preset: body
                        .get("preset")
                        .and_then(Value::as_str)
                        .filter(|p| !p.is_empty())
                        .map(str::to_owned),
                    memory_max: body.get("memory_max").and_then(Value::as_u64),
                    cpu_quota: body
                        .get("cpu_quota")
                        .and_then(Value::as_u64)
                        .map(|c| c.min(10_000) as u32),
                    public: flag("public"),
                };
                let name = request.name.clone();
                let made = fleet.create(&request).map(|created| {
                    if let Ok(i) = fleet.instance(&name) {
                        fleet.read_game_state(&i, Duration::from_secs(2));
                    }
                    Reply::json(
                        "201 Created",
                        &json!({
                            "name": name,
                            "ready": created.ready,
                            "password": created.password,
                            "token": created.token,
                            "note": "the password and the token are shown this once",
                        }),
                    )
                });
                ("create".into(), name, made)
            }
            ("GET", ["instances", name]) => {
                let since = crate::unix_now() as i64 - 24 * 3600;
                let detail = fleet.instance(name).and_then(|i| {
                    let samples = fleet.with_registry(|r| r.samples(name, since))?;
                    let mut value = instance_json(fleet, &i);
                    value["samples"] = json!(samples);
                    value["unit"] = json!({ "active": fleet.units().status(name).active });
                    Ok(Reply::ok(&value))
                });
                ("details".into(), (*name).into(), detail)
            }
            ("GET", ["instances", name, "log"]) => {
                let lines = request
                    .query_param("lines")
                    .and_then(|n| n.parse::<usize>().ok())
                    .unwrap_or(200);
                let log = fleet
                    .journal(name, lines)
                    .map(|lines| Reply::ok(&json!({ "lines": lines })));
                ("log".into(), (*name).into(), log)
            }
            ("POST", ["instances", name, action]) => {
                let target = (*name).to_owned();
                let outcome = match *action {
                    "start" => fleet
                        .start(name)
                        .map(|ready| Reply::ok(&json!({ "ok": true, "ready": ready }))),
                    "stop" => fleet.stop(name).and_then(|()| ok()),
                    "restart" => fleet
                        .restart(name)
                        .map(|ready| Reply::ok(&json!({ "ok": true, "ready": ready }))),
                    "upgrade" => fleet
                        .upgrade(name, &text("version"), flag("force"))
                        .and_then(|()| ok()),
                    "archive" => fleet.archive(name).and_then(|()| ok()),
                    "restore" => fleet
                        .restore(name)
                        .map(|ready| Reply::ok(&json!({ "ok": true, "ready": ready }))),
                    "purge" => fleet.purge(name, &text("confirm")).and_then(|()| ok()),
                    "token" => fleet.rotate_token(name).map(|token| {
                        Reply::ok(&json!({ "token": token, "note": "shown this once" }))
                    }),
                    "password" => fleet.rotate_password(name).map(|password| {
                        Reply::ok(&json!({ "password": password, "note": "shown this once" }))
                    }),
                    "ticket" => fleet.ticket(name).map(|link| {
                        Reply::ok(&json!({
                            "link": link,
                            "expiresIn": crate::secret::TICKET_SECONDS,
                        }))
                    }),
                    "default" => fleet
                        .set_default(
                            name,
                            body.get("default").and_then(Value::as_bool) != Some(false),
                        )
                        .and_then(|()| ok()),
                    "listing" => fleet
                        .set_listing(
                            name,
                            body.get("title").and_then(Value::as_str),
                            body.get("public").and_then(Value::as_bool),
                        )
                        .and_then(|()| ok()),
                    _ => Err(FleetError::NotFound((*action).into())),
                };
                if matches!(
                    *action,
                    "start" | "restart" | "restore" | "upgrade" | "stop"
                ) && let Ok(i) = fleet.instance(name)
                {
                    fleet.read_game_state(&i, Duration::from_secs(2));
                }
                ((*action).into(), target, outcome)
            }
            ("POST", ["instances", name, "game", action @ ("start" | "stop")]) => {
                let outcome = fleet
                    .game_action(name, action)
                    .map(|state| Reply::ok(&json!({ "ok": true, "manager": state })));
                (format!("game/{action}"), (*name).into(), outcome)
            }
            ("GET", ["host"]) => (
                "host".into(),
                String::new(),
                Ok(Reply::ok(&crate::usage::host_view(
                    fleet,
                    request.query_param("history") != Some("none"),
                ))),
            ),
            ("GET", ["choices"]) => (
                "choices".into(),
                String::new(),
                fleet
                    .choices(request.query_param("version"))
                    .map(|c| Reply::ok(&c)),
            ),
            ("POST", ["curfew"]) => (
                "curfew".into(),
                String::new(),
                rom_net::server::check_curfew(body)
                    .map(|c| Reply::ok(&c))
                    .map_err(FleetError::Invalid),
            ),
            ("GET", ["versions"]) => {
                let list = fleet.instances().map(|all| {
                    let mut value = versions::list(&fleet.config.layout, &all);
                    value["build"] = fleet.builds.view();
                    Reply::ok(&value)
                });
                ("versions".into(), String::new(), list)
            }
            ("POST", ["versions", "build"]) => {
                let tag = text("tag");
                let started = fleet
                    .builds
                    .start(&tag)
                    .map(|()| Reply::json("202 Accepted", &json!({ "ok": true, "building": tag })));
                ("build".into(), tag, started)
            }
            ("DELETE", ["versions", version]) => {
                let removed = fleet
                    .instances()
                    .and_then(|all| versions::remove(&fleet.config.layout, version, &all))
                    .and_then(|()| ok());
                ("remove version".into(), (*version).into(), removed)
            }
            ("GET", ["presets"]) => (
                "presets".into(),
                String::new(),
                Ok(Reply::ok(&json!({ "presets": fleet.presets() }))),
            ),
            ("POST", ["presets"]) => {
                let name = text("name");
                let delete = flag("delete");
                let options = body.get("options").filter(|o| !o.is_null());
                let saved = if !delete && options.is_none() {
                    Err(FleetError::Invalid("a preset needs options".into()))
                } else {
                    fleet
                        .save_preset(&name, if delete { None } else { options })
                        .map(|items| Reply::ok(&json!({ "presets": items })))
                };
                (
                    if delete {
                        "delete preset"
                    } else {
                        "save preset"
                    }
                    .into(),
                    name,
                    saved,
                )
            }
            ("GET", ["audit"]) => {
                let lines = fleet
                    .with_registry(|r| r.audit_lines(500))
                    .map(|lines| Reply::ok(&json!({ "audit": lines })));
                ("audit".into(), String::new(), lines)
            }
            _ => (
                format!("{method} {}", parts.join("/")),
                String::new(),
                Err(FleetError::NotFound("route".into())),
            ),
        }
    }
}

/// `GET /s/`: the public, running instances for the launcher's server list; those anyone may
/// join without a key (task 263) first, open worlds first among them.
pub fn public_listing(fleet: &Fleet) -> Reply {
    let mut items: Vec<Value> = fleet
        .instances()
        .unwrap_or_default()
        .iter()
        .filter(|i| i.public && i.state == State::Running)
        .map(|i| {
            let live = fleet.live(&i.name).unwrap_or_default();
            json!({
                "name": i.name,
                "title": i.title,
                "version": i.version,
                "players": live.players,
                "phase": if live.phase.is_empty() { None } else { Some(live.phase) },
                "drop_in": live.drop_in,
                "free_seats": live.free_seats,
                "open_world": live.open_world,
                "active_players": live.active_players,
                "admission": if live.admission.is_empty() { "key".to_owned() } else { live.admission },
                "path": format!("/s/{}/", i.name),
            })
        })
        .collect();
    items.sort_by_key(|item| {
        (
            item["admission"] == "key",
            item["open_world"] != Value::Bool(true),
        )
    });
    Reply::ok(&json!({ "servers": items }))
}

/// The master's front door: `/fleet/` to the console, `/s/` to the listing, the rest to the
/// router.
pub fn front(fleet: Arc<Fleet>, console: Arc<Console>) -> http::Handler {
    Arc::new(move |stream: TcpStream, request: Request| {
        fleet.follow_registry();
        if request.path == "/fleet" {
            let mut stream = stream;
            Reply::redirect("301 Moved Permanently", "/fleet/").write(&mut stream);
        } else if request.path.starts_with("/fleet/") {
            console.serve(stream, &request);
        } else if request.path == "/s/" || request.path == "/s" {
            let mut stream = stream;
            let reply = if request.method == "GET" {
                public_listing(&fleet)
            } else {
                Reply::error("405 Method Not Allowed", "only GET here")
            };
            reply.write(&mut stream);
        } else {
            crate::router::proxy(stream, &request, fleet.routes(), &fleet.config.limits);
        }
    })
}

/// How long the master's sampler waits between rounds (tests shorten it).
pub const SAMPLE_EVERY: Duration = Duration::from_secs(10);
