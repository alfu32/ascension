// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! `rom-fleet manager --instance <name>` (`docs/server-fleet.md` section 2a): one per instance.
//! It runs the instance's `rom serve` as a child process and serves the instance's admin page
//! (task 187's files) at `/s/<name>/admin/`, so the page stays up while the game restarts.
//!
//! - **Sign-in:** a one-time ticket from the master (`login/ticket?t=…`, HMAC keyed with
//!   `manager.key`, 60 s, used once) or the password in `admin.secret` (read on every
//!   sign-in, so a rotation needs no restart), then a session cookie limited to the page's
//!   path. Failed sign-ins are limited per address. The master calls with
//!   `Authorization: Bearer <manager.key>`.
//! - **Live actions** (`api/…`): passed on to the game with its access token (`admin.token`).
//! - **Process actions** (`api/manager/…`): start, stop, restart, upgrade, start after a
//!   crash, a new match in a fresh process. While the game is down the page shows its state
//!   and the last log lines.

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::game::{Game, GameSpec, GameState, Launcher, LogRing, STOP_GRACE};
use crate::http::{self, Reply, Request, Sessions, Throttle};
use crate::layout::{InstanceEnv, Layout, MANAGER_OFFSET, valid_version};
use crate::{FleetError, secret};

/// The manager's session cookie.
const COOKIE: &str = "rom_manager";
/// Sessions kept at once.
const MAX_SESSIONS: usize = 32;
/// How long an upgrade waits for the new version to answer.
const UPGRADE_WAIT: Duration = Duration::from_secs(120);
/// Log lines the page shows while the game is down.
const DOWN_LINES: usize = 50;

const SCRIPT: &str = include_str!("../page/manager.js");
const STYLE: &str = include_str!("../page/manager.css");

/// A manager's settings.
#[derive(Clone)]
pub struct ManagerConfig {
    /// The instance.
    pub name: String,
    /// The fleet's folder.
    pub layout: Layout,
    /// The address to listen on (127.0.0.1).
    pub bind: IpAddr,
    /// The port; `None` for the game's port + 100 from `instance.env` (0 picks one: tests).
    pub port: Option<u16>,
    /// How games are started.
    pub launcher: Arc<dyn Launcher>,
    /// Start the game at once (unless `instance.env` says `ASC_GAME=off`).
    pub autostart: bool,
}

/// Who calls.
enum Caller {
    /// A browser with a session.
    Session,
    /// The master, with the manager's key.
    Master,
}

/// One instance's manager.
pub struct Manager {
    name: String,
    layout: Layout,
    /// `/s/<name>/`.
    base: String,
    game: Game,
    sessions: Mutex<Sessions>,
    throttle: Mutex<Throttle>,
    nonces: Mutex<BTreeMap<String, u64>>,
    busy: Mutex<()>,
}

/// A running manager.
pub struct ManagerHandle {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    manager: Arc<Manager>,
    threads: Vec<JoinHandle<()>>,
}

impl ManagerHandle {
    /// The address it listens on.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The manager.
    pub fn manager(&self) -> &Arc<Manager> {
        &self.manager
    }

    /// Stops the game (it saves) and the manager.
    pub fn shutdown(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.manager.game.stop(STOP_GRACE);
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_secs(1));
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

impl Manager {
    /// Starts a manager: its page's listener, the watch over its game, and the game.
    pub fn start(config: ManagerConfig) -> Result<ManagerHandle, FleetError> {
        let env = InstanceEnv::read(&config.layout.env_file(&config.name))?;
        let game_port = env
            .number("ASC_PORT")
            .ok_or_else(|| FleetError::Invalid("instance.env has no ASC_PORT".into()))?;
        let port = config.port.unwrap_or(game_port as u16 + MANAGER_OFFSET);
        let state_dir = config.layout.state_dir(&config.name, &env);
        let home = std::env::var("HOME").unwrap_or_default();
        let log = LogRing::new(vec![
            (state_dir.display().to_string(), "<state>"),
            (config.layout.root.display().to_string(), "<fleet>"),
            (home, "<home>"),
        ]);
        let manager = Arc::new(Self {
            base: format!("/s/{}/", config.name),
            name: config.name.clone(),
            layout: config.layout.clone(),
            game: Game::new(Arc::clone(&config.launcher), log),
            sessions: Mutex::new(Sessions::new(MAX_SESSIONS)),
            throttle: Mutex::new(Throttle::default()),
            nonces: Mutex::new(BTreeMap::new()),
            busy: Mutex::new(()),
        });
        let listener = TcpListener::bind((config.bind, port))?;
        let addr = listener.local_addr()?;
        crate::log(&format!(
            "manager of {}: page at {}admin/ on {addr}",
            config.name, manager.base
        ));
        if config.autostart && env.get("ASC_GAME") != Some("off") {
            match manager.spec() {
                Ok(spec) => {
                    if let Err(e) = manager.game.start(spec) {
                        manager.game.note(&format!("manager: {e}"));
                    }
                }
                Err(e) => manager.game.note(&format!("manager: {e}")),
            }
        }
        let stop = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        {
            let (manager, stop) = (Arc::clone(&manager), Arc::clone(&stop));
            threads.push(
                std::thread::Builder::new()
                    .name("rom-fleet manager watch".into())
                    .spawn(move || {
                        while !stop.load(Ordering::SeqCst) {
                            manager.game.watch(ready);
                            std::thread::sleep(Duration::from_millis(250));
                        }
                    })?,
            );
        }
        {
            let (manager, stop) = (Arc::clone(&manager), Arc::clone(&stop));
            threads.push(
                std::thread::Builder::new()
                    .name("rom-fleet manager accept".into())
                    .spawn(move || {
                        for stream in listener.incoming() {
                            if stop.load(Ordering::SeqCst) {
                                break;
                            }
                            let Ok(stream) = stream else { continue };
                            let manager = Arc::clone(&manager);
                            let _ = std::thread::Builder::new()
                                .name("rom-fleet manager conn".into())
                                .spawn(move || manager.serve(stream));
                        }
                    })?,
            );
        }
        Ok(ManagerHandle {
            addr,
            stop,
            manager,
            threads,
        })
    }

    /// The game.
    pub fn game(&self) -> &Game {
        &self.game
    }

    fn env(&self) -> Result<InstanceEnv, FleetError> {
        InstanceEnv::read(&self.layout.env_file(&self.name))
    }

    fn set_env(&self, key: &str, value: &str) -> Result<(), FleetError> {
        let mut env = self.env()?;
        env.set(key, value)?;
        env.write(&self.layout.env_file(&self.name))
    }

    /// The game's command line from `instance.env`: an argument list, never a shell.
    pub fn spec(&self) -> Result<GameSpec, FleetError> {
        let env = self.env()?;
        let version = env
            .get("ASC_VERSION")
            .filter(|v| valid_version(v))
            .ok_or_else(|| FleetError::Invalid("instance.env has no valid ASC_VERSION".into()))?
            .to_owned();
        let port = env
            .number("ASC_PORT")
            .filter(|p| (1024..=65535).contains(p))
            .ok_or_else(|| FleetError::Invalid("instance.env has no valid ASC_PORT".into()))?
            as u16;
        let state = self.layout.state_dir(&self.name, &env);
        let instance = self.layout.instance(&self.name);
        let mut args: Vec<String> = vec![
            "serve".into(),
            "--resume".into(),
            "--state-dir".into(),
            state.display().to_string(),
            "--bind".into(),
            "127.0.0.1".into(),
            "--port".into(),
            port.to_string(),
            "--path".into(),
            self.base.clone(),
            "--admin-token-file".into(),
            self.layout.admin_token(&self.name).display().to_string(),
            "--admin-presets".into(),
            self.layout.presets().display().to_string(),
            "--admin-archive-dir".into(),
            instance.join("matches").display().to_string(),
        ];
        if let Some(extra) = env.get("ASC_MATCH_ARGS") {
            args.extend(crate::options::split_args(extra)?);
        }
        if let Some(curfew) = env.get("ASC_CURFEW").filter(|c| !c.is_empty()) {
            args.push("--curfew".into());
            args.push(crate::options::check_roster(curfew)?);
        }
        Ok(GameSpec {
            program: self.layout.game_binary(&version),
            args,
            addr: SocketAddr::from(([127, 0, 0, 1], port)),
            path: self.base.clone(),
            version,
        })
    }

    fn serve(&self, mut stream: TcpStream) {
        let _ = stream.set_read_timeout(Some(http::HEAD_TIMEOUT));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
        let Ok(request) = http::read_request(&mut stream) else {
            return;
        };
        let local = request
            .path
            .strip_prefix(&self.base)
            .or_else(|| request.path.strip_prefix('/'))
            .unwrap_or("")
            .to_owned();
        let reply = if local == "admin" {
            Reply::redirect("301 Moved Permanently", &format!("{}admin/", self.base))
        } else if let Some(sub) = local.strip_prefix("admin/") {
            self.page(&mut stream, &request, sub)
        } else {
            Reply::error("404 Not Found", "not found")
        };
        reply.write(&mut stream);
    }

    fn page(&self, stream: &mut TcpStream, request: &Request, sub: &str) -> Reply {
        if let Some(route) = sub.strip_prefix("api/") {
            return self.api(stream, request, route);
        }
        if request.method != "GET" {
            return Reply::error("405 Method Not Allowed", "only GET here");
        }
        match sub {
            "" | "index.html" => {
                let index = rom_net::server::admin_page_file("")
                    .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
                    .unwrap_or_default();
                // The bar's files go before the page's; the page learns that a manager runs
                // its game (task 190: it says so instead of naming the service manager).
                let index = index
                    .replace(
                        "<script src=\"admin.js\" defer></script>",
                        "<link rel=\"stylesheet\" href=\"manager.css\">\n\
                         <script src=\"manager.js\" defer></script>\n\
                         <script src=\"admin.js\" defer></script>",
                    )
                    .replace(
                        "<div id=\"app\" class=\"asc-manager\">",
                        "<div id=\"app\" class=\"asc-manager\" data-managed=\"fleet\">",
                    );
                Reply::file("text/html; charset=utf-8", index.as_bytes())
            }
            "manager.js" => Reply::file("text/javascript; charset=utf-8", SCRIPT.as_bytes()),
            "manager.css" => Reply::file("text/css; charset=utf-8", STYLE.as_bytes()),
            "login/ticket" => self.ticket_login(request),
            _ => match rom_net::server::admin_page_file(sub) {
                Some((kind, bytes)) => Reply::file(kind, bytes),
                None => Reply::error("404 Not Found", "not found"),
            },
        }
    }

    fn cookie_path(&self) -> String {
        format!("{}admin/", self.base)
    }

    /// A ticket link from the console: checked, used once, then a session and the page.
    fn ticket_login(&self, request: &Request) -> Reply {
        let ip = request.client_ip();
        if let Some(left) = self.throttle.lock().ok().and_then(|t| t.blocked(ip)) {
            return Throttle::refusal(left);
        }
        let now = crate::unix_now();
        let key = secret::read_secret(&self.layout.manager_key(&self.name));
        let checked = match (key, request.query_param("t")) {
            (Some(key), Some(ticket)) => secret::check_ticket(&key, &self.name, ticket, now),
            _ => None,
        };
        let fresh = checked.is_some_and(|(nonce, expiry)| {
            let Ok(mut nonces) = self.nonces.lock() else {
                return false;
            };
            nonces.retain(|_, until| *until >= now);
            nonces.insert(nonce, expiry).is_none()
        });
        if !fresh {
            if let Ok(mut t) = self.throttle.lock() {
                t.failed(ip);
            }
            crate::log(&format!(
                "manager of {}: a bad or used ticket from {ip}",
                self.name
            ));
            return Reply::html(
                "403 Forbidden",
                "<!doctype html><meta charset=\"utf-8\"><title>Link expired</title>\
                 <p>This admin link has expired or was used already. Open the admin page \
                 again from the fleet console.</p>"
                    .into(),
            );
        }
        self.open_session(
            request,
            "console ticket",
            Reply::redirect("303 See Other", &self.cookie_path()),
        )
    }

    fn open_session(&self, request: &Request, who: &str, reply: Reply) -> Reply {
        let token = match self.sessions.lock().map(|mut s| s.open(who)) {
            Ok(Ok(token)) => token,
            _ => return Reply::error("500 Internal Server Error", "no session"),
        };
        if let Ok(mut t) = self.throttle.lock() {
            t.succeeded(request.client_ip());
        }
        crate::log(&format!(
            "manager of {}: signed in ({who}) from {}",
            self.name,
            request.client_ip()
        ));
        reply.with(http::session_cookie(
            COOKIE,
            &token,
            &self.cookie_path(),
            request.secure(),
        ))
    }

    fn caller(&self, request: &Request) -> Result<Option<Caller>, Reply> {
        if let Some(given) = request.bearer() {
            let ip = request.client_ip();
            if let Some(left) = self.throttle.lock().ok().and_then(|t| t.blocked(ip)) {
                return Err(Throttle::refusal(left));
            }
            let right = secret::read_secret(&self.layout.manager_key(&self.name))
                .is_some_and(|key| secret::matches(given, &key));
            if right {
                return Ok(Some(Caller::Master));
            }
            if let Ok(mut t) = self.throttle.lock() {
                t.failed(ip);
            }
            crate::log(&format!("manager of {}: a wrong key from {ip}", self.name));
            return Err(Reply::error("401 Unauthorized", "wrong key"));
        }
        Ok(request
            .cookie(COOKIE)
            .and_then(|token| self.sessions.lock().ok()?.who(&token))
            .map(|_| Caller::Session))
    }

    fn api(&self, stream: &mut TcpStream, request: &Request, route: &str) -> Reply {
        let method = request.method.as_str();
        if method != "GET" && method != "POST" {
            return Reply::error("405 Method Not Allowed", "only GET and POST here");
        }
        let post = method == "POST";
        if route == "login" && post {
            if !request.same_origin() {
                return Reply::error("403 Forbidden", "cross-site request refused");
            }
            return match request.read_json(stream) {
                Ok(body) => self.password_login(request, &body),
                Err(reply) => reply,
            };
        }
        let caller = match self.caller(request) {
            Ok(caller) => caller,
            Err(reply) => return reply,
        };
        if route == "session" && !post {
            return match caller {
                Some(_) => Reply::ok(&json!({ "ok": true })),
                None => Reply::error("401 Unauthorized", "sign in first"),
            };
        }
        let Some(caller) = caller else {
            return Reply::error("401 Unauthorized", "sign in first");
        };
        if post && matches!(caller, Caller::Session) && !request.same_origin() {
            crate::log(&format!(
                "manager of {}: refused a cross-site request from {}",
                self.name,
                request.client_ip()
            ));
            return Reply::error("403 Forbidden", "cross-site request refused");
        }
        let body = if post {
            match request.read_body(stream, http::BODY_LIMIT) {
                Ok(body) => body,
                Err(reply) => return reply,
            }
        } else {
            Vec::new()
        };
        if route == "logout" && post {
            if let Some(token) = request.cookie(COOKIE)
                && let Ok(mut s) = self.sessions.lock()
            {
                s.close(&token);
            }
            return Reply::ok(&json!({ "ok": true }))
                .with(http::clear_cookie(COOKIE, &self.cookie_path()));
        }
        if let Some(action) = route.strip_prefix("manager/") {
            let body: Value = if body.iter().all(u8::is_ascii_whitespace) {
                json!({})
            } else {
                match serde_json::from_slice(&body) {
                    Ok(v @ Value::Object(_)) => v,
                    _ => return Reply::error("400 Bad Request", "the body must be a JSON object"),
                }
            };
            return self.process_action(method, action, &body);
        }
        self.forward(method, route, post.then_some(body.as_slice()))
    }

    fn password_login(&self, request: &Request, body: &Value) -> Reply {
        let ip = request.client_ip();
        if let Some(left) = self.throttle.lock().ok().and_then(|t| t.blocked(ip)) {
            return Throttle::refusal(left);
        }
        let given = body.get("password").and_then(Value::as_str).unwrap_or("");
        let right = secret::read_secret(&self.layout.admin_secret(&self.name))
            .is_some_and(|secret| given.len() <= 1024 && secret::matches(given, &secret));
        if !right {
            if let Ok(mut t) = self.throttle.lock() {
                t.failed(ip);
            }
            crate::log(&format!(
                "manager of {}: a failed sign-in from {ip}",
                self.name
            ));
            return Reply::error("401 Unauthorized", "wrong password");
        }
        self.open_session(request, "password", Reply::ok(&json!({ "ok": true })))
    }

    /// Passes a live action on to the game with its token.
    fn forward(&self, method: &str, route: &str, body: Option<&[u8]>) -> Reply {
        let state = self.game.state();
        let down = |what: &str| {
            Reply::json(
                "503 Service Unavailable",
                &json!({
                    "error": format!("the game server is {what}"),
                    "game": self.game.view(),
                }),
            )
        };
        if state != GameState::Running {
            if route == "log" && method == "GET" {
                return Reply::ok(&json!({ "lines": self.game.log.last(500) }));
            }
            return down(&format!("{state:?}").to_lowercase());
        }
        let (Some(spec), Some(token)) = (
            self.game.spec(),
            secret::read_secret(&self.layout.admin_token(&self.name)),
        ) else {
            return down("not reachable");
        };
        let auth = format!("Bearer {token}");
        let target = format!("{}admin/api/{route}", spec.path);
        match http::call(
            spec.addr,
            method,
            &target,
            &[("Authorization", &auth)],
            body,
            Duration::from_secs(200),
        ) {
            Ok(answer) => Reply {
                status: status_text(answer.status),
                kind: "application/json",
                body: answer.body,
                headers: Vec::new(),
                cache: false,
            },
            Err(_) => down("not answering"),
        }
    }

    /// What the page and the master read of the manager.
    pub fn state_json(&self) -> Value {
        let view = self.game.view();
        let down = view.state != GameState::Running;
        json!({
            "instance": self.name,
            "game": view,
            "versions": self.versions(),
            "log": if down { self.game.log.last(DOWN_LINES) } else { Vec::new() },
        })
    }

    fn versions(&self) -> Vec<String> {
        crate::versions::built(&self.layout)
    }

    fn process_action(&self, method: &str, action: &str, body: &Value) -> Reply {
        if method == "GET" {
            return match action {
                "state" => Reply::ok(&self.state_json()),
                _ => Reply::error("404 Not Found", "not found"),
            };
        }
        let Ok(_busy) = self.busy.try_lock() else {
            return Reply::error("409 Conflict", "another action is under way");
        };
        let outcome = match action {
            "game/start" => self.start_game(),
            "game/stop" => self.stop_game(),
            "game/restart" => self.stop_game().and_then(|_| self.start_game()),
            "upgrade" => self.upgrade(body),
            "fresh" => self.fresh(body),
            _ => return Reply::error("404 Not Found", "not found"),
        };
        crate::log(&format!(
            "manager of {}: {action}: {}",
            self.name,
            outcome
                .as_ref()
                .map_or_else(|e| e.to_string(), |_| "ok".into())
        ));
        match outcome {
            Ok(()) => Reply::ok(&self.state_json()),
            Err(FleetError::Refused(why)) => Reply::json(
                "409 Conflict",
                &json!({ "error": why, "state": self.state_json() }),
            ),
            Err(FleetError::Invalid(why)) => Reply::error("400 Bad Request", &why),
            Err(e) => Reply::json(
                "500 Internal Server Error",
                &json!({ "error": e.to_string(), "state": self.state_json() }),
            ),
        }
    }

    fn start_game(&self) -> Result<(), FleetError> {
        let spec = self.spec()?;
        self.game.clear_crashes();
        self.game.start(spec).map_err(FleetError::Refused)?;
        self.set_env("ASC_GAME", "on")
    }

    fn stop_game(&self) -> Result<(), FleetError> {
        self.game.stop(STOP_GRACE);
        self.set_env("ASC_GAME", "off")
    }

    /// Waits for the game to answer; false when it crashed or did not answer in time.
    fn wait_ready(&self, wait: Duration) -> bool {
        let until = Instant::now() + wait;
        let restarts = self.game.view().restarts;
        while Instant::now() < until {
            let view = self.game.view();
            match view.state {
                GameState::Running => return true,
                GameState::Crashed | GameState::Stopped => return false,
                _ if view.restarts != restarts => return false,
                _ => std::thread::sleep(Duration::from_millis(200)),
            }
        }
        false
    }

    /// A new version: only in the lobby or after the end, unless forced. When the match does
    /// not come up on the new version, the old one is started again and the upgrade refused.
    fn upgrade(&self, body: &Value) -> Result<(), FleetError> {
        let version = body.get("version").and_then(Value::as_str).unwrap_or("");
        let force = body.get("force").and_then(Value::as_bool).unwrap_or(false);
        if !valid_version(version) {
            return Err(FleetError::Invalid("version must look like 0.166.0".into()));
        }
        if !self.layout.game_binary(version).is_file() {
            return Err(FleetError::Refused(format!(
                "version {version} is not built on this host"
            )));
        }
        let env = self.env()?;
        let old = env.get("ASC_VERSION").unwrap_or("").to_owned();
        if old == version {
            return Err(FleetError::Refused(format!("already on {version}")));
        }
        if self.game.state() == GameState::Running && !force {
            let spec = self.game.spec();
            let status = spec.map(|s| {
                http::call(
                    s.addr,
                    "GET",
                    &format!("{}status", s.path),
                    &[],
                    None,
                    Duration::from_secs(5),
                )
                .map(|a| a.json())
                .unwrap_or(Value::Null)
            });
            let between = status.is_some_and(|s| {
                s.get("phase").and_then(Value::as_str) == Some("lobby")
                    || s.get("end_tick").is_some_and(|t| !t.is_null())
            });
            if !between {
                return Err(FleetError::Refused(
                    "a match is being played: upgrade in the lobby or after the end, or \
                     choose \"upgrade and restart\""
                        .into(),
                ));
            }
        }
        self.game.stop(STOP_GRACE);
        self.set_env("ASC_VERSION", version)?;
        self.start_game()?;
        if self.wait_ready(UPGRADE_WAIT) {
            return Ok(());
        }
        let lines = self.game.log.last(5).join(" | ");
        self.game.stop(STOP_GRACE);
        self.set_env("ASC_VERSION", &old)?;
        self.start_game()?;
        Err(FleetError::Refused(format!(
            "the match did not start on {version}, so it stays on {old}. Last lines: {lines}"
        )))
    }

    /// A new match in a fresh process: the game stops, its state folder is set aside under
    /// `matches/<UTC date>`, and the game starts again with the given options (or the last
    /// ones).
    fn fresh(&self, body: &Value) -> Result<(), FleetError> {
        if body.get("confirm").and_then(Value::as_bool) != Some(true) {
            return Err(FleetError::Invalid("confirm the new match".into()));
        }
        let args = match body.get("options") {
            Some(options) if !options.is_null() => Some(crate::options::match_args(options)?),
            _ => None,
        };
        self.game.stop(STOP_GRACE);
        if let Some(args) = args {
            let mut env = self.env()?;
            env.set("ASC_MATCH_ARGS", &args.args.join(" "))?;
            if args.curfew.is_empty() {
                env.remove("ASC_CURFEW");
            } else {
                env.set("ASC_CURFEW", &args.curfew)?;
            }
            env.write(&self.layout.env_file(&self.name))?;
        }
        let env = self.env()?;
        let state = self.layout.state_dir(&self.name, &env);
        if state.exists() {
            let kept = self.layout.instance(&self.name).join("matches");
            std::fs::create_dir_all(&kept)?;
            let stamp = crate::utc_stamp(crate::unix_now());
            let mut target: PathBuf = kept.join(&stamp);
            let mut n = 1;
            while target.exists() {
                n += 1;
                target = kept.join(format!("{stamp}-{n}"));
            }
            std::fs::rename(&state, &target)?;
            self.game.note(&format!(
                "manager: the last match is kept as matches/{stamp}"
            ));
        }
        self.start_game()
    }
}

/// Whether a game answers `GET <path>status`.
fn ready(spec: &GameSpec) -> bool {
    http::call(
        spec.addr,
        "GET",
        &format!("{}status", spec.path),
        &[],
        None,
        Duration::from_secs(2),
    )
    .is_ok_and(|a| a.status == 200)
}

/// The status line of a code passed on from the game.
pub fn status_text(code: u16) -> &'static str {
    match code {
        200 => "200 OK",
        201 => "201 Created",
        204 => "204 No Content",
        301 => "301 Moved Permanently",
        302 => "302 Found",
        303 => "303 See Other",
        304 => "304 Not Modified",
        400 => "400 Bad Request",
        401 => "401 Unauthorized",
        403 => "403 Forbidden",
        404 => "404 Not Found",
        405 => "405 Method Not Allowed",
        409 => "409 Conflict",
        411 => "411 Length Required",
        413 => "413 Content Too Large",
        429 => "429 Too Many Requests",
        503 => "503 Service Unavailable",
        504 => "504 Gateway Timeout",
        _ => "502 Bad Gateway",
    }
}
