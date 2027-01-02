// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The admin page (task 187): `rom serve` publishes its operator's page at `<path>admin/`,
//! behind a password set at launch, with its API under `<path>admin/api/`. The page (HTML,
//! CSS, script and the game's own vector art) is compiled into the binary. A local service (the
//! fleet companion) may call the API with `Authorization: Bearer <token>` instead; with a token
//! and no password only the API answers.
//!
//! Security: the password and the token are kept only as SHA-256 digests (re-read when their
//! file changes) and compared in constant time; a session is a random token from the operating
//! system in an `HttpOnly`, `SameSite=Strict` cookie limited to the admin path (`Secure` behind
//! https), valid 12 hours; failed sign-ins and wrong tokens are limited per client address;
//! every POST needs the session and a same-origin `Origin`, or the token; request bodies are
//! bounded; answers and log lines never carry a filesystem path, a key (except new keys, shown
//! once to whoever made them), the password or the token.
//!
//! The page talks to the match the way `GET /status` does: it reads the published status and
//! sends events to the hub, so it never blocks the match's ticks.
//!
//! Task 188 (the fleet's instance hooks): `GET api/process` gives the process's figures, and
//! `POST api/curfew` with a roster puts it in force in the running match through the hub.
//!
//! Task 263: kick and ban a seat's person, list and lift bans, set a password server's join
//! password (kept only as a salted digest in `server.db`).
//!
//! Task 264: suspend a seat's person (`POST api/match/suspend`), list suspensions (`GET
//! api/suspensions`) and lift them (`POST api/suspensions/remove`) through the hub, which
//! journals each change for the world.

mod curfew;
mod options;
mod system;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use rom_rules::Rules;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Event, Log, Operator, ServerConfig, Status};
use crate::state::StateDb;
use crate::transport::Head;

pub(crate) use options::resume_settings;
pub(crate) use system::utc_text;
pub(crate) use system::{LogRing, set_aside};

/// The largest request body read.
const BODY_LIMIT: usize = 64 * 1024;
/// How long a session lasts.
const SESSION: Duration = Duration::from_secs(12 * 3600);
/// Sessions kept at once; the oldest goes first.
const MAX_SESSIONS: usize = 32;
/// Failed sign-ins allowed from one address in [`WINDOW`].
const FAILURES_ALLOWED: usize = 5;
/// The window failed sign-ins are counted in.
const WINDOW: Duration = Duration::from_secs(60);
/// The first wait after too many failures; it doubles each time, up to [`BLOCK_MAX`].
const BLOCK: Duration = Duration::from_secs(30);
/// The longest wait.
const BLOCK_MAX: Duration = Duration::from_secs(3600);
/// Addresses whose failures are remembered.
const MAX_ADDRESSES: usize = 4096;
/// How long a new match may take to set up before the page is told to look at the log.
const NEW_MATCH_WAIT: Duration = Duration::from_secs(180);
/// How long a curfew change may wait for the match's thread.
const CURFEW_WAIT: Duration = Duration::from_secs(20);
/// The longest roster text taken.
const ROSTER_LIMIT: usize = 2000;
/// Keys issued at once: one for every seat a match may have (task 262).
const MAX_KEYS: u64 = rom_match::MAX_SEATS as u64;
/// The longest ban with an end, in hours (a year); longer is for good.
const MAX_BAN_HOURS: u64 = 24 * 366;
/// The session cookie.
const COOKIE: &str = "rom_admin";

const INDEX: &str = include_str!("page/index.html");
const STYLE: &str = include_str!("page/admin.css");
const SCRIPT: &str = include_str!("page/admin.js");
/// The curfew strip's grid and compaction (task 194), loaded before the page's script.
const CURFEW_SCRIPT: &str = include_str!("page/curfew.js");

const SVG: &str = "image/svg+xml";
const JPG: &str = "image/jpeg";

macro_rules! asset {
    ($name:literal, $file:literal, $kind:expr) => {
        (
            $name,
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/", $file)) as &[u8],
            $kind,
        )
    };
}

/// The game's art the page shows: the launcher's and the HUD's chrome and icons, and the map
/// styles' pictures.
const ART: &[(&str, &[u8], &str)] = &[
    asset!("chrome/button.svg", "launcher/chrome/button.svg", SVG),
    asset!(
        "chrome/button_gold.svg",
        "launcher/chrome/button_gold.svg",
        SVG
    ),
    asset!("chrome/cell.svg", "hud/chrome/cell.svg", SVG),
    asset!("chrome/emblem.svg", "hud/chrome/emblem.svg", SVG),
    asset!("chrome/frame.svg", "launcher/chrome/frame.svg", SVG),
    asset!("chrome/panel.svg", "launcher/chrome/panel.svg", SVG),
    asset!(
        "chrome/panel_ornate.svg",
        "launcher/chrome/panel_ornate.svg",
        SVG
    ),
    asset!("chrome/tab_active.svg", "hud/chrome/tab_active.svg", SVG),
    asset!(
        "chrome/toggle_off.svg",
        "launcher/chrome/toggle_off.svg",
        SVG
    ),
    asset!("chrome/toggle_on.svg", "launcher/chrome/toggle_on.svg", SVG),
    asset!("icons/cities.svg", "hud/icons/cities.svg", SVG),
    asset!("icons/clock.svg", "hud/icons/clock.svg", SVG),
    asset!("icons/curfew.svg", "hud/icons/curfew.svg", SVG),
    asset!("icons/flag.svg", "hud/icons/flag.svg", SVG),
    asset!("icons/pic_person.svg", "hud/icons/pic_person.svg", SVG),
    asset!("icons/pic_scroll.svg", "hud/icons/pic_scroll.svg", SVG),
    asset!("icons/pic_shield.svg", "hud/icons/pic_shield.svg", SVG),
    asset!("icons/population.svg", "hud/icons/population.svg", SVG),
    asset!("icons/research.svg", "hud/icons/research.svg", SVG),
    asset!("maps/map.galaxy.jpg", "launcher/maps/map.galaxy.jpg", JPG),
    asset!(
        "maps/map.many_worlds.jpg",
        "launcher/maps/map.many_worlds.jpg",
        JPG
    ),
    asset!(
        "maps/map.one_world.jpg",
        "launcher/maps/map.one_world.jpg",
        JPG
    ),
    asset!(
        "maps/map.quadrant.jpg",
        "launcher/maps/map.quadrant.jpg",
        JPG
    ),
    asset!("maps/map.sector.jpg", "launcher/maps/map.sector.jpg", JPG),
    asset!("maps/map.solar.jpg", "launcher/maps/map.solar.jpg", JPG),
];

/// One of the page's files by its address below `<path>admin/` (`""`, `admin.css`, `art/…`):
/// its media type and bytes. The fleet's manager serves the same page (task 189).
pub fn page_file(sub: &str) -> Option<(&'static str, &'static [u8])> {
    match sub {
        "" | "index.html" => Some(("text/html; charset=utf-8", INDEX.as_bytes())),
        "admin.css" => Some(("text/css; charset=utf-8", STYLE.as_bytes())),
        "admin.js" => Some(("text/javascript; charset=utf-8", SCRIPT.as_bytes())),
        "curfew.js" => Some(("text/javascript; charset=utf-8", CURFEW_SCRIPT.as_bytes())),
        _ => sub
            .strip_prefix("art/")
            .and_then(|name| ART.iter().find(|(n, _, _)| *n == name))
            .map(|(_, bytes, kind)| (*kind, *bytes)),
    }
}

/// The curfew editor's check (task 187), for this page and the fleet console's (task 190):
/// `{"text": roster}` loads a roster into rows, `{"rows": […]}` writes rows as a roster; either
/// way the answer is the roster, the rows, each row's problem, the whole's problem and the
/// week's strip. An error is a body that cannot be read.
pub fn check_curfew(body: &Value) -> Result<Value, String> {
    if let Some(text) = body.get("text").and_then(Value::as_str) {
        if text.len() > ROSTER_LIMIT {
            return Err("the roster is too long".into());
        }
        return Ok(match curfew::rows_of(text) {
            Ok(rows) => json!(curfew::check(rows)),
            Err(problem) => json!({
                "roster": "", "rows": [], "errors": [], "error": problem,
                "strip": "0".repeat(curfew::STRIP_CELLS),
            }),
        });
    }
    let rows: Vec<curfew::Row> =
        serde_json::from_value(body.get("rows").cloned().unwrap_or(Value::Null))
            .map_err(|e| format!("rows: {e}"))?;
    Ok(json!(curfew::check(rows)))
}

fn sha256(text: &[u8]) -> [u8; 32] {
    Sha256::digest(text).into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Equal without leaving a trace in the time taken.
fn same_bytes(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0_u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

/// Reads a secret's text: without its line end, at least `min` characters, at most 1024 bytes.
fn secret_digest(text: &str, what: &str, min: usize) -> Result<[u8; 32], String> {
    let text = text.trim_end_matches(['\r', '\n']);
    if text.chars().count() < min {
        return Err(format!("the admin {what} needs at least {min} characters"));
    }
    if text.len() > 1024 {
        return Err(format!("the admin {what} may have at most 1024 bytes"));
    }
    Ok(sha256(text.as_bytes()))
}

/// Where a secret comes from.
#[derive(Clone)]
enum Source {
    /// Given once (an environment variable): its digest.
    Fixed([u8; 32]),
    /// A file, read again whenever its modified time or length changes.
    File(PathBuf),
}

/// The admin password or the service token: kept only as a SHA-256 digest, compared in
/// constant time, and re-read from its file when the file changes (a rotation needs no restart).
#[derive(Clone)]
pub struct AdminSecret {
    source: Source,
    what: &'static str,
    min: usize,
}

impl AdminSecret {
    /// A password given as text (at least 8 characters).
    pub fn password(text: &str) -> Result<Self, String> {
        Self::fixed(text, "password", 8)
    }

    /// A password in a file, checked now and re-read when the file changes.
    pub fn password_file(path: &Path) -> Result<Self, String> {
        Self::file(path, "password", 8)
    }

    /// A service token given as text (at least 16 characters).
    pub fn token(text: &str) -> Result<Self, String> {
        Self::fixed(text, "token", 16)
    }

    /// A service token in a file, checked now and re-read when the file changes.
    pub fn token_file(path: &Path) -> Result<Self, String> {
        Self::file(path, "token", 16)
    }

    fn fixed(text: &str, what: &'static str, min: usize) -> Result<Self, String> {
        Ok(Self {
            source: Source::Fixed(secret_digest(text, what, min)?),
            what,
            min,
        })
    }

    fn file(path: &Path, what: &'static str, min: usize) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("the admin {what} file cannot be read: {}", e.kind()))?;
        secret_digest(&text, what, min)?;
        Ok(Self {
            source: Source::File(path.to_owned()),
            what,
            min,
        })
    }
}

impl std::fmt::Debug for AdminSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AdminSecret({}, hidden)", self.what)
    }
}

/// A file's modified time and length: when either changes, the file is read again.
type Stamp = Option<(SystemTime, u64)>;

/// A secret at run time: its digest, and for a file the stamp it was read at.
struct Secret {
    source: AdminSecret,
    current: Mutex<Option<(Stamp, [u8; 32])>>,
}

impl Secret {
    fn new(source: AdminSecret) -> Self {
        Self {
            source,
            current: Mutex::new(None),
        }
    }

    /// The digest now: a file is read again when its modified time or length has changed; a
    /// file that cannot be read, or reads too short, keeps the last good digest.
    fn digest(&self, log: &dyn Fn(&str)) -> Option<[u8; 32]> {
        let path = match &self.source.source {
            Source::Fixed(digest) => return Some(*digest),
            Source::File(path) => path,
        };
        let mut current = self.current.lock().ok()?;
        let stamp = std::fs::metadata(path)
            .ok()
            .and_then(|m| Some((m.modified().ok()?, m.len())));
        let fresh = current.as_ref().is_some_and(|(at, _)| *at == stamp);
        if !fresh && stamp.is_some() {
            let read = std::fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|t| secret_digest(&t, self.source.what, self.source.min));
            match read {
                Ok(digest) => {
                    if current.is_some() {
                        log(&format!(
                            "the {} file changed: read again",
                            self.source.what
                        ));
                    }
                    *current = Some((stamp, digest));
                }
                Err(_) => log(&format!(
                    "the {} file cannot be used; the last one read stays",
                    self.source.what
                )),
            }
        }
        current.as_ref().map(|(_, digest)| *digest)
    }

    fn matches(&self, given: &str, log: &dyn Fn(&str)) -> bool {
        self.digest(log)
            .is_some_and(|d| same_bytes(&sha256(given.as_bytes()), &d))
    }
}

/// The admin page's settings. The page is on when a password or a token is set.
#[derive(Clone, Debug)]
pub struct AdminConfig {
    /// The password of the page's sign-in; without one, only the API answers (to the token).
    pub password: Option<AdminSecret>,
    /// The token a local service sends as `Authorization: Bearer <token>`.
    pub token: Option<AdminSecret>,
    /// The presets file (JSON).
    pub presets_file: PathBuf,
    /// Where a match's state folder is set aside when a new match starts.
    pub archive_dir: PathBuf,
}

impl AdminConfig {
    /// No secret yet; the presets file and the folder of earlier matches beside the state
    /// folder, named as the old controller named them: `ascension-presets.json` and
    /// `ascension-matches/`.
    pub fn new(state_dir: &Path) -> Self {
        let parent = state_dir
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        Self {
            password: None,
            token: None,
            presets_file: parent.join("ascension-presets.json"),
            archive_dir: parent.join("ascension-matches"),
        }
    }

    /// Whether the page is on: a password or a token is set.
    pub fn is_on(&self) -> bool {
        self.password.is_some() || self.token.is_some()
    }
}

/// Who is calling the API.
enum Caller {
    /// A browser signed in with the password: the session's digest.
    Session(String),
    /// A local service with the token.
    Service,
}

/// Failed sign-ins from one address.
#[derive(Default)]
struct Failures {
    recent: Vec<Instant>,
    strikes: u32,
    blocked_until: Option<Instant>,
}

/// An answer.
struct Reply {
    status: &'static str,
    kind: &'static str,
    body: Vec<u8>,
    headers: Vec<String>,
    cache: bool,
}

impl Reply {
    fn json(status: &'static str, value: &Value) -> Self {
        Self {
            status,
            kind: "application/json",
            body: serde_json::to_vec(value).unwrap_or_default(),
            headers: Vec::new(),
            cache: false,
        }
    }

    fn ok(value: &Value) -> Self {
        Self::json("200 OK", value)
    }

    fn error(status: &'static str, message: &str) -> Self {
        Self::json(status, &json!({ "error": message }))
    }

    fn file(kind: &'static str, body: &[u8]) -> Self {
        Self {
            status: "200 OK",
            kind,
            body: body.to_vec(),
            headers: Vec::new(),
            cache: true,
        }
    }

    fn with(mut self, header: String) -> Self {
        self.headers.push(header);
        self
    }

    fn write(&self, stream: &mut TcpStream) {
        let mut head = format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: {}\r\n\
             X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\n\
             Referrer-Policy: same-origin\r\nContent-Security-Policy: default-src 'none'; \
             script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; \
             form-action 'self'; base-uri 'none'; frame-ancestors 'none'\r\nConnection: close\r\n",
            self.status,
            self.kind,
            self.body.len(),
            if self.cache { "no-cache" } else { "no-store" },
        );
        for header in &self.headers {
            head.push_str(header);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(&self.body);
        let _ = stream.flush();
    }
}

/// A request as the routes see it.
struct Request<'a> {
    head: &'a Head,
    /// The path below `<path>admin/`.
    sub: &'a str,
    ip: IpAddr,
    /// Came over https (nginx said so).
    secure: bool,
}

impl Request<'_> {
    /// Whether the request comes from the admin page's own origin.
    fn same_origin(&self) -> bool {
        let Some(host) = self.head.header("host") else {
            return false;
        };
        let expected = format!(
            "{}://{}",
            if self.secure { "https" } else { "http" },
            host.trim()
        );
        let origin = match self.head.header("origin") {
            Some(origin) => origin.trim().to_owned(),
            None => {
                let Some(referer) = self.head.header("referer") else {
                    return false;
                };
                let Some((scheme, rest)) = referer.split_once("://") else {
                    return false;
                };
                format!("{scheme}://{}", rest.split('/').next().unwrap_or(""))
            }
        };
        origin.eq_ignore_ascii_case(&expected)
    }

    /// The session token's digest from the cookie, if one is sent.
    fn token_digest(&self) -> Option<String> {
        let cookies = self.head.header("cookie")?;
        cookies.split(';').find_map(|part| {
            let (name, value) = part.trim().split_once('=')?;
            (name == COOKIE && !value.is_empty() && value.len() <= 128)
                .then(|| hex(&sha256(value.as_bytes())))
        })
    }
}

/// The admin page of one server.
pub(crate) struct Admin {
    settings: AdminConfig,
    password: Option<Secret>,
    token: Option<Secret>,
    /// `<path>admin/`.
    root: String,
    state_dir: PathBuf,
    rules: Arc<Rules>,
    choices: Value,
    launch: options::MatchOptions,
    /// The server's settings at launch (for a resumed match's options).
    config: ServerConfig,
    tx: Mutex<Sender<Event>>,
    status: Arc<Mutex<Status>>,
    sessions: Mutex<BTreeMap<String, Instant>>,
    failures: Mutex<BTreeMap<IpAddr, Failures>>,
    metrics: Arc<system::Metrics>,
    ring: Arc<LogRing>,
    log: Log,
    /// When the admin page started (the uptime where `/proc` does not say).
    started: Instant,
    /// The state folder's size, for the fleet (task 188).
    state_size: system::FolderSize,
    folders: Vec<(String, &'static str)>,
    /// Held while a new match is set up.
    busy: Mutex<()>,
}

impl Admin {
    /// The admin page of a server starting with `config`; samples memory and processor use
    /// until `stop` is set.
    pub(crate) fn start(
        settings: AdminConfig,
        config: &ServerConfig,
        rules: Arc<Rules>,
        tx: Sender<Event>,
        status: Arc<Mutex<Status>>,
        ring: Arc<LogRing>,
        stop: Arc<AtomicBool>,
    ) -> Arc<Self> {
        let folders = system::folder_names(&[
            (&config.state_dir, "<state>"),
            (&settings.archive_dir, "<earlier matches>"),
            (&settings.presets_file, "<presets>"),
        ]);
        Arc::new(Self {
            root: format!("{}admin/", config.path),
            state_dir: config.state_dir.clone(),
            choices: options::choices(&rules),
            launch: options::MatchOptions::of_config(config, &rules),
            config: config.clone(),
            rules,
            tx: Mutex::new(tx),
            status,
            sessions: Mutex::new(BTreeMap::new()),
            failures: Mutex::new(BTreeMap::new()),
            metrics: system::Metrics::start(stop),
            ring,
            log: Arc::clone(&config.log),
            started: Instant::now(),
            state_size: system::FolderSize::new(&config.state_dir),
            folders,
            busy: Mutex::new(()),
            password: settings.password.clone().map(Secret::new),
            token: settings.token.clone().map(Secret::new),
            settings,
        })
    }

    fn log(&self, line: &str) {
        (self.log)(&format!("admin: {line}"));
    }

    fn send(&self, event: Event) -> bool {
        self.tx.lock().is_ok_and(|tx| tx.send(event).is_ok())
    }

    /// Answers one request under `<path>admin`; `local` is its path below `<path>` (`admin/…`,
    /// whether a proxy took the prefix off or not). Cookies and redirects name `<path>`, the
    /// address the browser sees. `proxied`: it came from this machine, so nginx's
    /// `X-Forwarded-Proto` is believed.
    pub(crate) fn serve(
        &self,
        stream: &mut TcpStream,
        head: &Head,
        local: &str,
        ip: IpAddr,
        proxied: bool,
    ) {
        let Some(sub) = local.strip_prefix("admin/") else {
            Reply {
                status: "301 Moved Permanently",
                kind: "text/plain",
                body: b"moved\n".to_vec(),
                headers: vec![format!("Location: {}", self.root)],
                cache: false,
            }
            .write(stream);
            return;
        };
        let secure = proxied
            && head
                .header("x-forwarded-proto")
                .is_some_and(|p| p.trim().eq_ignore_ascii_case("https"));
        let request = Request {
            head,
            sub,
            ip,
            secure,
        };
        let reply = if let Some(route) = sub.strip_prefix("api/") {
            self.api(stream, &request, route)
        } else if self.password.is_none() {
            // A token and no password: the API only, for the local service.
            Reply::error("404 Not Found", "not found")
        } else if head.method != "GET" {
            Reply::error("405 Method Not Allowed", "only GET here")
        } else {
            Self::page(request.sub)
        };
        reply.write(stream);
        if reply.status.starts_with("411") || reply.status.starts_with("413") {
            // A body left unread would make the close a reset that loses the answer: read
            // (and drop) a little of it first.
            let _ = stream.shutdown(std::net::Shutdown::Write);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            let _ = std::io::copy(
                &mut stream.take(4 * BODY_LIMIT as u64),
                &mut std::io::sink(),
            );
        }
    }

    /// The page's files.
    fn page(sub: &str) -> Reply {
        match page_file(sub) {
            Some((kind, bytes)) => Reply::file(kind, bytes),
            None => Reply::error("404 Not Found", "not found"),
        }
    }

    /// The API: sign-in and session first, then every route behind the session.
    fn api(&self, stream: &mut TcpStream, request: &Request, route: &str) -> Reply {
        let method = request.head.method.as_str();
        if method != "GET" && method != "POST" {
            return Reply::error("405 Method Not Allowed", "only GET and POST here");
        }
        let post = method == "POST";
        if route == "login" && self.password.is_none() {
            // A token and no password: no sign-in, only the API.
            return Reply::error("404 Not Found", "not found");
        }
        if route == "login" && post {
            if !request.same_origin() {
                return Reply::error("403 Forbidden", "cross-site request refused");
            }
            return match read_body(stream, request.head) {
                Ok(body) => self.login(request, &body),
                Err(reply) => reply,
            };
        }
        let caller = match self.bearer(request) {
            Some(Ok(())) => Some(Caller::Service),
            Some(Err(reply)) => return reply,
            None => request
                .token_digest()
                .filter(|d| self.valid_session(d))
                .map(Caller::Session),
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
        // The token's caller is a local service, not a browser: no origin to check.
        if post && matches!(caller, Caller::Session(_)) && !request.same_origin() {
            self.log(&format!("refused a cross-site request from {}", request.ip));
            return Reply::error("403 Forbidden", "cross-site request refused");
        }
        let body = if post {
            match read_body(stream, request.head) {
                Ok(body) => body,
                Err(reply) => return reply,
            }
        } else {
            Value::Null
        };
        let outcome = match (method, route) {
            ("POST", "logout") => Ok(self.logout(&caller, request)),
            ("GET", "status") => Ok(self.status()),
            ("GET", "process") => Ok(self.process()),
            ("GET", "metrics") => Ok(Reply::ok(&json!({
                "points": self.metrics.history(),
                "pollSeconds": system::SAMPLE_SECONDS,
            }))),
            ("GET", "match/options") => Ok(self.match_options()),
            ("POST", "match/new") => self.new_match(&body),
            ("POST", "match/pause") => self.operator(Operator::Pause, "paused the match"),
            ("POST", "match/resume") => self.operator(Operator::Resume, "resumed the match"),
            ("POST", "match/save") => self.save_now(),
            ("POST", "match/free-seat") => self.free_seat(&body),
            ("POST", "match/kick") => self.kick(&body),
            ("POST", "match/ban") => self.ban(&body),
            ("GET", "bans") => self.bans(),
            ("POST", "bans/remove") => self.unban(&body),
            ("POST", "match/suspend") => self.suspend(&body),
            ("GET", "suspensions") => self.suspensions(),
            ("POST", "suspensions/remove") => self.unsuspend(&body),
            ("POST", "admission/password") => self.join_password(&body),
            ("GET", "match/report") => self.report(),
            ("GET", "presets") => Ok(Reply::ok(
                &json!({ "presets": options::presets(&self.settings.presets_file) }),
            )),
            ("POST", "presets") => self.save_preset(&body),
            ("POST", "presets/delete") => self.delete_preset(&body),
            ("GET", "keys") => self.keys().map(|counts| Reply::ok(&counts)),
            ("POST", "keys") => self.issue_keys(&body),
            ("POST", "keys/withdraw-unused") => self.withdraw_keys(&body),
            ("GET", "saves") => Ok(self.saves()),
            ("GET", "log") => Ok(self.log_lines()),
            ("POST", "curfew") => self.curfew(&body),
            _ => Err(Reply::error("404 Not Found", "not found")),
        };
        outcome.unwrap_or_else(|reply| reply)
    }

    /// The `Authorization: Bearer` token, when one is sent: right, or refused (401, and slowed
    /// down like a wrong password).
    fn bearer(&self, request: &Request) -> Option<Result<(), Reply>> {
        let header = request.head.header("authorization")?;
        let (scheme, given) = header.trim().split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("bearer") {
            return None;
        }
        if let Some(left) = self.blocked(request.ip) {
            let seconds = left.as_secs().max(1);
            return Some(Err(Reply::error(
                "429 Too Many Requests",
                &format!("too many wrong tokens: try again in {seconds} s"),
            )
            .with(format!("Retry-After: {seconds}"))));
        }
        let log = |line: &str| self.log(line);
        let given = given.trim();
        let right = self
            .token
            .as_ref()
            .is_some_and(|t| given.len() <= 1024 && t.matches(given, &log));
        if right {
            return Some(Ok(()));
        }
        self.failed(request.ip);
        self.log(&format!("wrong token from {}", request.ip));
        Some(Err(Reply::error("401 Unauthorized", "wrong token")))
    }

    fn valid_session(&self, digest: &str) -> bool {
        let Ok(mut sessions) = self.sessions.lock() else {
            return false;
        };
        let now = Instant::now();
        sessions.retain(|_, until| *until > now);
        sessions.contains_key(digest)
    }

    /// The wait left for an address that failed too often.
    fn blocked(&self, ip: IpAddr) -> Option<Duration> {
        let failures = self.failures.lock().ok()?;
        let until = failures.get(&ip)?.blocked_until?;
        let left = until.saturating_duration_since(Instant::now());
        (!left.is_zero()).then_some(left)
    }

    fn failed(&self, ip: IpAddr) {
        let Ok(mut failures) = self.failures.lock() else {
            return;
        };
        let now = Instant::now();
        if failures.len() >= MAX_ADDRESSES && !failures.contains_key(&ip) {
            failures.retain(|_, f| {
                f.blocked_until.is_some_and(|t| t > now)
                    || f.recent
                        .last()
                        .is_some_and(|t| now.duration_since(*t) < WINDOW)
            });
            if failures.len() >= MAX_ADDRESSES
                && let Some(oldest) = failures
                    .iter()
                    .min_by_key(|(_, f)| f.recent.last().copied())
                    .map(|(ip, _)| *ip)
            {
                failures.remove(&oldest);
            }
        }
        let entry = failures.entry(ip).or_default();
        entry.recent.retain(|t| now.duration_since(*t) < WINDOW);
        entry.recent.push(now);
        if entry.recent.len() >= FAILURES_ALLOWED {
            entry.strikes += 1;
            let wait = BLOCK
                .saturating_mul(1 << (entry.strikes - 1).min(16))
                .min(BLOCK_MAX);
            entry.blocked_until = Some(now + wait);
            entry.recent.clear();
        }
    }

    fn login(&self, request: &Request, body: &Value) -> Reply {
        if let Some(left) = self.blocked(request.ip) {
            let seconds = left.as_secs().max(1);
            self.log(&format!(
                "sign-in from {} refused: too many failures",
                request.ip
            ));
            return Reply::error(
                "429 Too Many Requests",
                &format!("too many failed sign-ins: try again in {seconds} s"),
            )
            .with(format!("Retry-After: {seconds}"));
        }
        let given = body.get("password").and_then(Value::as_str).unwrap_or("");
        let log = |line: &str| self.log(line);
        let right = self
            .password
            .as_ref()
            .is_some_and(|p| given.len() <= 1024 && p.matches(given, &log));
        if !right {
            self.failed(request.ip);
            self.log(&format!("wrong password from {}", request.ip));
            return Reply::error("401 Unauthorized", "wrong password");
        }
        if let Ok(mut failures) = self.failures.lock() {
            failures.remove(&request.ip);
        }
        let mut bytes = [0_u8; 32];
        if getrandom::fill(&mut bytes).is_err() {
            return Reply::error("500 Internal Server Error", "no random bytes for a session");
        }
        let token = hex(&bytes);
        if let Ok(mut sessions) = self.sessions.lock() {
            let now = Instant::now();
            sessions.retain(|_, until| *until > now);
            while sessions.len() >= MAX_SESSIONS {
                let Some(oldest) = sessions
                    .iter()
                    .min_by_key(|(_, until)| **until)
                    .map(|(d, _)| d.clone())
                else {
                    break;
                };
                sessions.remove(&oldest);
            }
            sessions.insert(hex(&sha256(token.as_bytes())), now + SESSION);
        }
        self.log(&format!("signed in from {}", request.ip));
        Reply::ok(&json!({ "ok": true })).with(format!(
            "Set-Cookie: {COOKIE}={token}; Path={}; Max-Age={}; HttpOnly; SameSite=Strict{}",
            self.root,
            SESSION.as_secs(),
            if request.secure { "; Secure" } else { "" }
        ))
    }

    fn logout(&self, caller: &Caller, request: &Request) -> Reply {
        let Caller::Session(session) = caller else {
            return Reply::ok(&json!({ "ok": true }));
        };
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.remove(session);
        }
        self.log(&format!("signed out from {}", request.ip));
        Reply::ok(&json!({ "ok": true })).with(format!(
            "Set-Cookie: {COOKIE}=; Path={}; Max-Age=0; HttpOnly; SameSite=Strict{}",
            self.root,
            if request.secure { "; Secure" } else { "" }
        ))
    }

    fn status(&self) -> Reply {
        let status = self.status.lock().map(|s| s.clone()).unwrap_or_default();
        let (total, used) = system::host_memory();
        let running = options::match_info(&self.state_dir);
        Reply::ok(&json!({
            "status": status,
            "match": running.map(|m| json!({ "name": m.name, "created": m.created })),
            "process": {
                "memoryBytes": system::process_memory(),
                "cpuPercent": self.metrics.latest_cpu(),
                "uptimeSeconds": self.started.elapsed().as_secs(),
            },
            "host": {
                "memoryTotalBytes": total,
                "memoryUsedBytes": used,
                "load1": system::load_average(),
                "cpus": system::processors(),
            },
        }))
    }

    /// The process's figures for the fleet (task 188): memory and its peak, processor time,
    /// uptime, the state folder's size (measured at most every 5 minutes), the version and the
    /// rules fingerprint. Without `/proc` the process's figures are null.
    fn process(&self) -> Reply {
        let figures = system::process_figures();
        let (state_bytes, measured) = self.state_size.get();
        Reply::ok(&json!({
            "pid": std::process::id(),
            "version": crate::protocol::VERSION,
            "rules": crate::protocol::rules(),
            "protocol": crate::protocol::PROTOCOL,
            "uptimeSeconds": figures
                .uptime_seconds
                .unwrap_or_else(|| self.started.elapsed().as_secs()),
            "memoryBytes": figures.memory_bytes,
            "memoryPeakBytes": figures.memory_peak_bytes,
            "cpuSeconds": figures.cpu_seconds,
            "cpuPercent": self.metrics.latest_cpu(),
            "threads": figures.threads,
            "stateBytes": state_bytes,
            "stateMeasured": measured.map(system::utc_text),
        }))
    }

    fn match_options(&self) -> Reply {
        let running = options::match_info(&self.state_dir);
        let mut current = match &running {
            Some(m) => m.options.clone(),
            None => options::MatchOptions::of_state(&self.state_dir, &self.config, &self.rules)
                .unwrap_or_else(|| self.launch.clone()),
        };
        // The roster in force: the operator may have changed it during play (task 188).
        if let Ok(status) = self.status.lock() {
            current.curfew.clone_from(&status.curfew);
        }
        let archived: Vec<Value> = system::archived(&self.settings.archive_dir)
            .into_iter()
            .map(|name| json!({ "name": name }))
            .collect();
        Reply::ok(&json!({
            "current": current,
            "running": running,
            "choices": self.choices,
            "archived": archived,
            "presets": options::presets(&self.settings.presets_file),
        }))
    }

    fn checked_options(&self, raw: &Value) -> Result<options::MatchOptions, Reply> {
        let raw: options::MatchOptions = serde_json::from_value(raw.clone())
            .map_err(|e| Reply::error("400 Bad Request", &format!("options: {e}")))?;
        options::checked(&raw, &self.rules).map_err(|e| Reply::error("400 Bad Request", &e))
    }

    fn new_match(&self, body: &Value) -> Result<Reply, Reply> {
        if body.get("confirm") != Some(&Value::Bool(true)) {
            return Err(Reply::error("400 Bad Request", "confirm must be true"));
        }
        let name = options::checked_name(
            body.get("name")
                .and_then(Value::as_str)
                .filter(|n| !n.trim().is_empty())
                .unwrap_or("Custom"),
        )
        .map_err(|e| Reply::error("400 Bad Request", &e))?;
        let options = self.checked_options(body.get("options").unwrap_or(&Value::Null))?;
        let next = options::new_match(&options, &self.rules, &self.settings.archive_dir);
        super::hub::check_plan(&self.rules, &next.plan, &next.takeover)
            .map_err(|e| Reply::error("400 Bad Request", &e.to_string()))?;
        let Ok(_busy) = self.busy.try_lock() else {
            return Err(Reply::error(
                "409 Conflict",
                "a new match is being set up already",
            ));
        };
        let (reply, answer) = std::sync::mpsc::channel();
        if !self.send(Event::NewMatch {
            next: Box::new(next),
            reply,
        }) {
            return Err(Reply::error(
                "503 Service Unavailable",
                "the server is stopping",
            ));
        }
        match answer.recv_timeout(NEW_MATCH_WAIT) {
            Ok(Ok(kept)) => {
                let info = options::MatchInfo {
                    name: name.clone(),
                    options,
                    created: system::utc_text(system::unix_now())[..16].to_owned(),
                };
                if options::write_match_info(&self.state_dir, &info).is_err() {
                    self.log("the new match's info could not be written");
                }
                self.log(&format!("new match \"{name}\" set up"));
                Ok(Reply::ok(&json!({ "kept": kept })))
            }
            Ok(Err(message)) => Err(Reply::error("409 Conflict", &message)),
            Err(_) => Err(Reply::error(
                "504 Gateway Timeout",
                "the server did not answer in time; see the Log tab",
            )),
        }
    }

    fn operator(&self, operator: Operator, done: &str) -> Result<Reply, Reply> {
        if !self.send(Event::Operator(operator)) {
            return Err(Reply::error(
                "503 Service Unavailable",
                "the server is stopping",
            ));
        }
        self.log(done);
        Ok(Reply::ok(&json!({ "ok": true })))
    }

    /// Frees a drop-in match's seat whose person has been away long enough (task 238).
    fn free_seat(&self, body: &Value) -> Result<Reply, Reply> {
        let seat = body
            .get("seat")
            .and_then(Value::as_u64)
            .and_then(|s| u32::try_from(s).ok())
            .ok_or_else(|| Reply::error("400 Bad Request", "seat must be a seat number"))?;
        let tx = self
            .tx
            .lock()
            .map(|tx| tx.clone())
            .map_err(|_| Reply::error("503 Service Unavailable", "the server is stopping"))?;
        match super::free_seat(&tx, seat) {
            Ok(text) => {
                self.log(&format!("freed seat {seat}"));
                Ok(Reply::ok(&json!({ "ok": true, "text": text })))
            }
            Err(message) => Err(Reply::error("409 Conflict", &message)),
        }
    }

    fn seat_of(body: &Value) -> Result<u32, Reply> {
        body.get("seat")
            .and_then(Value::as_u64)
            .and_then(|s| u32::try_from(s).ok())
            .ok_or_else(|| Reply::error("400 Bad Request", "seat must be a seat number"))
    }

    fn hub(&self) -> Result<Sender<Event>, Reply> {
        self.tx
            .lock()
            .map(|tx| tx.clone())
            .map_err(|_| Reply::error("503 Service Unavailable", "the server is stopping"))
    }

    /// Ends the session of a seat's person; the seat stays theirs (task 263).
    fn kick(&self, body: &Value) -> Result<Reply, Reply> {
        let seat = Self::seat_of(body)?;
        match super::kick(&self.hub()?, seat) {
            Ok(text) => {
                self.log(&format!("kicked seat {seat}"));
                Ok(Reply::ok(&json!({ "ok": true, "text": text })))
            }
            Err(message) => Err(Reply::error("409 Conflict", &message)),
        }
    }

    /// A ban's or a suspension's `hours` (blank or 0 for no end: `None`) and `reason`.
    fn length_and_reason(body: &Value, none: &str) -> Result<(Option<Duration>, String), Reply> {
        let hours = match body.get("hours") {
            None | Some(Value::Null) => 0,
            Some(v) => v.as_u64().filter(|h| *h <= MAX_BAN_HOURS).ok_or_else(|| {
                Reply::error(
                    "400 Bad Request",
                    &format!("hours must be 0 ({none}) to {MAX_BAN_HOURS}"),
                )
            })?,
        };
        let reason = match body.get("reason") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(text)) => text.clone(),
            Some(_) => return Err(Reply::error("400 Bad Request", "reason must be text")),
        };
        Ok((
            (hours > 0).then(|| Duration::from_secs(hours * 3600)),
            reason,
        ))
    }

    /// Bans a seat's person (task 263): `hours` (blank or 0 for good) and a `reason`.
    fn ban(&self, body: &Value) -> Result<Reply, Reply> {
        let seat = Self::seat_of(body)?;
        let (length, reason) = Self::length_and_reason(body, "for good")?;
        match super::ban(&self.hub()?, seat, length, &reason) {
            Ok(text) => {
                self.log(&format!("banned seat {seat}"));
                Ok(Reply::ok(&json!({ "ok": true, "text": text })))
            }
            Err(message) => Err(Reply::error("409 Conflict", &message)),
        }
    }

    /// The bans in force: number, name, reason, when made and when they end; never a digest.
    fn bans(&self) -> Result<Reply, Reply> {
        let bans = self
            .key_store()?
            .bans()
            .map_err(|_| Reply::error("500 Internal Server Error", "the bans cannot be read"))?;
        let now = crate::state::unix_now();
        let list: Vec<Value> = bans
            .iter()
            .map(|b| {
                json!({
                    "id": b.id,
                    "name": b.name,
                    "reason": b.reason,
                    "created": system::utc_text(b.created),
                    "until": b.until.map(system::utc_text),
                    "hoursLeft": b.until.map(|t| ((t - now).max(0) as u64).div_ceil(3600)),
                })
            })
            .collect();
        Ok(Reply::ok(&json!({ "bans": list })))
    }

    /// Lifts a ban (`{"id"}`) or every ban (`{"all": true}`).
    fn unban(&self, body: &Value) -> Result<Reply, Reply> {
        let db = self.key_store()?;
        let failed = |_| Reply::error("500 Internal Server Error", "the bans cannot be changed");
        if body.get("all") == Some(&Value::Bool(true)) {
            let lifted = db.remove_all_bans().map_err(failed)?;
            self.log(&format!("lifted every ban ({lifted})"));
            return Ok(Reply::ok(&json!({ "lifted": lifted })));
        }
        let id = body
            .get("id")
            .and_then(Value::as_i64)
            .ok_or_else(|| Reply::error("400 Bad Request", "id must be a ban's number"))?;
        if !db.remove_ban(id).map_err(failed)? {
            return Err(Reply::error("404 Not Found", "no ban has that number"));
        }
        self.log(&format!("lifted ban {id}"));
        Ok(Reply::ok(&json!({ "lifted": 1 })))
    }

    /// Suspends a seat's person (task 264): `hours` (blank or 0 until lifted) and a `reason`.
    fn suspend(&self, body: &Value) -> Result<Reply, Reply> {
        let seat = Self::seat_of(body)?;
        let (length, reason) = Self::length_and_reason(body, "until lifted")?;
        match super::suspend(&self.hub()?, seat, length, &reason) {
            Ok(text) => {
                self.log(&format!("suspended seat {seat}"));
                Ok(Reply::ok(&json!({ "ok": true, "text": text })))
            }
            Err(message) => Err(Reply::error("409 Conflict", &message)),
        }
    }

    /// The suspensions in force (task 264): number, name, reason, when made and when they end;
    /// never a digest.
    fn suspensions(&self) -> Result<Reply, Reply> {
        let suspensions = self.key_store()?.suspensions().map_err(|_| {
            Reply::error(
                "500 Internal Server Error",
                "the suspensions cannot be read",
            )
        })?;
        let now = crate::state::unix_now();
        let list: Vec<Value> = suspensions
            .iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "name": s.name,
                    "reason": s.reason,
                    "created": system::utc_text(s.created),
                    "until": s.until.map(system::utc_text),
                    "hoursLeft": s.until.map(|t| ((t - now).max(0) as u64).div_ceil(3600)),
                })
            })
            .collect();
        Ok(Reply::ok(&json!({ "suspensions": list })))
    }

    /// Lifts a suspension (`{"id"}`) or every suspension (`{"all": true}`) through the hub
    /// (task 264): the domain goes on from the next tick.
    fn unsuspend(&self, body: &Value) -> Result<Reply, Reply> {
        let id = if body.get("all") == Some(&Value::Bool(true)) {
            None
        } else {
            Some(body.get("id").and_then(Value::as_i64).ok_or_else(|| {
                Reply::error("400 Bad Request", "id must be a suspension's number")
            })?)
        };
        match super::unsuspend(&self.hub()?, id) {
            Ok(text) => {
                self.log(&text);
                Ok(Reply::ok(&json!({ "ok": true, "text": text })))
            }
            Err(message) if message.starts_with("no suspension") => {
                Err(Reply::error("404 Not Found", &message))
            }
            Err(message) => Err(Reply::error("409 Conflict", &message)),
        }
    }

    /// Sets a password server's join password (task 263): its salted digest replaces the one
    /// kept; the password is neither logged nor answered.
    fn join_password(&self, body: &Value) -> Result<Reply, Reply> {
        let password = body
            .get("password")
            .and_then(Value::as_str)
            .ok_or_else(|| Reply::error("400 Bad Request", "password must be text"))?;
        let password =
            super::JoinPassword::new(password).map_err(|e| Reply::error("400 Bad Request", &e))?;
        self.key_store()?
            .set_join_password(password.text())
            .map_err(|_| {
                Reply::error("500 Internal Server Error", "the password cannot be kept")
            })?;
        self.log("set the join password");
        Ok(Reply::ok(&json!({ "ok": true })))
    }

    fn save_now(&self) -> Result<Reply, Reply> {
        let name = format!("manual-{}", system::utc_stamp(system::unix_now()));
        self.operator(Operator::Save(Some(name.clone())), "asked for a save")?;
        Ok(Reply::ok(
            &json!({ "ok": true, "name": format!("{name}.rom") }),
        ))
    }

    fn report(&self) -> Result<Reply, Reply> {
        let text = std::fs::read_to_string(self.state_dir.join("report.json"))
            .map_err(|_| Reply::error("404 Not Found", "no report yet: the match has not ended"))?;
        let report: Value = serde_json::from_str(&text)
            .map_err(|_| Reply::error("500 Internal Server Error", "the report cannot be read"))?;
        Ok(Reply::ok(&report))
    }

    fn save_preset(&self, body: &Value) -> Result<Reply, Reply> {
        let name = options::checked_name(body.get("name").and_then(Value::as_str).unwrap_or(""))
            .map_err(|e| Reply::error("400 Bad Request", &e))?;
        let options = self.checked_options(body.get("options").unwrap_or(&Value::Null))?;
        let now = &system::utc_text(system::unix_now())[..16];
        let presets = options::save_preset(&self.settings.presets_file, &name, options, now)
            .map_err(|e| Reply::error("409 Conflict", &e))?;
        self.log(&format!("saved the preset \"{name}\""));
        Ok(Reply::ok(&json!({ "presets": presets })))
    }

    fn delete_preset(&self, body: &Value) -> Result<Reply, Reply> {
        let name = options::checked_name(body.get("name").and_then(Value::as_str).unwrap_or(""))
            .map_err(|e| Reply::error("400 Bad Request", &e))?;
        let presets = options::delete_preset(&self.settings.presets_file, &name)
            .map_err(|e| Reply::error("404 Not Found", &e))?;
        self.log(&format!("deleted the preset \"{name}\""));
        Ok(Reply::ok(&json!({ "presets": presets })))
    }

    fn key_store(&self) -> Result<StateDb, Reply> {
        StateDb::open(&self.state_dir).map_err(|_| {
            self.log("the key store cannot be opened");
            Reply::error(
                "500 Internal Server Error",
                "the key store cannot be opened",
            )
        })
    }

    fn keys(&self) -> Result<Value, Reply> {
        let counts = self.key_store()?.key_counts().map_err(|_| {
            Reply::error("500 Internal Server Error", "the key store cannot be read")
        })?;
        Ok(json!({ "unused": counts.unused, "used": counts.used }))
    }

    fn issue_keys(&self, body: &Value) -> Result<Reply, Reply> {
        let count = body
            .get("count")
            .and_then(Value::as_u64)
            .filter(|n| (1..=MAX_KEYS).contains(n))
            .ok_or_else(|| {
                Reply::error("400 Bad Request", &format!("count must be 1 to {MAX_KEYS}"))
            })?;
        let keys = self
            .key_store()?
            .add_keys(count as u32, false)
            .map_err(|_| Reply::error("500 Internal Server Error", "keys could not be made"))?;
        self.log(&format!("issued {count} join key(s)"));
        Ok(Reply::ok(&json!({ "keys": keys, "counts": self.keys()? })))
    }

    fn withdraw_keys(&self, body: &Value) -> Result<Reply, Reply> {
        if body.get("confirm") != Some(&Value::Bool(true)) {
            return Err(Reply::error("400 Bad Request", "confirm must be true"));
        }
        let withdrawn = self.key_store()?.withdraw_unused_keys().map_err(|_| {
            Reply::error("500 Internal Server Error", "keys could not be withdrawn")
        })?;
        self.log(&format!("withdrew {withdrawn} unused join key(s)"));
        Ok(Reply::ok(
            &json!({ "withdrawn": withdrawn, "counts": self.keys()? }),
        ))
    }

    fn saves(&self) -> Reply {
        let mut saves: Vec<(i64, Value)> = std::fs::read_dir(self.state_dir.join("saves"))
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter_map(|entry| {
                        let meta = entry.metadata().ok().filter(std::fs::Metadata::is_file)?;
                        let name = entry.file_name().into_string().ok()?;
                        let modified = meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map_or(0, |d| d.as_secs() as i64);
                        Some((
                            modified,
                            json!({
                                "name": name,
                                "sizeBytes": meta.len(),
                                "modified": system::utc_text(modified),
                            }),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        saves.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let archived: Vec<Value> = system::archived(&self.settings.archive_dir)
            .into_iter()
            .map(|name| json!({ "name": name }))
            .collect();
        Reply::ok(&json!({
            "saves": saves.into_iter().map(|(_, s)| s).collect::<Vec<_>>(),
            "archived": archived,
        }))
    }

    fn log_lines(&self) -> Reply {
        let lines: Vec<String> = self
            .ring
            .lines()
            .iter()
            .map(|line| system::scrub(line, &self.folders))
            .collect();
        Reply::ok(&json!({ "lines": lines }))
    }

    /// Checks a roster (rows or text) for the editor; with `"roster": text`, or `"apply": true`
    /// beside rows or text, also puts it in force in the running match (task 188).
    fn curfew(&self, body: &Value) -> Result<Reply, Reply> {
        let apply = body.get("roster").is_some() || body.get("apply") == Some(&Value::Bool(true));
        if apply {
            return self.apply_curfew(body);
        }
        check_curfew(body)
            .map(|checked| Reply::ok(&checked))
            .map_err(|why| Reply::error("400 Bad Request", &why))
    }
}

impl Admin {
    /// Puts a roster in force in the running match (task 188): `{"roster": text}`, or rows or
    /// text with `"apply": true`. A roster that does not read is refused (400) and nothing
    /// changes. During play the change is a journalled host entry; in the lobby it is the
    /// setup's. Answers the roster as the game spells it, its rows, and whether a curfew is in
    /// force under it now.
    fn apply_curfew(&self, body: &Value) -> Result<Reply, Reply> {
        let text = match body.get("roster").or_else(|| body.get("text")) {
            Some(Value::String(text)) => text.clone(),
            Some(_) => return Err(Reply::error("400 Bad Request", "the roster must be text")),
            None => {
                let rows: Vec<curfew::Row> =
                    serde_json::from_value(body.get("rows").cloned().unwrap_or(Value::Null))
                        .map_err(|e| Reply::error("400 Bad Request", &format!("rows: {e}")))?;
                let checked = curfew::check(rows);
                let problem = checked
                    .error
                    .clone()
                    .or_else(|| checked.errors.iter().flatten().next().cloned());
                if let Some(problem) = problem {
                    let mut answer = json!(checked);
                    answer["error"] = json!(problem);
                    return Err(Reply::json("400 Bad Request", &answer));
                }
                checked.roster
            }
        };
        if text.len() > ROSTER_LIMIT {
            return Err(Reply::error("400 Bad Request", "the roster is too long"));
        }
        let roster = rom_match::Roster::parse(&text)
            .map_err(|e| Reply::error("400 Bad Request", &e.to_string()))?;
        let (reply, answer) = std::sync::mpsc::channel();
        if !self.send(Event::Curfew {
            roster: roster.clone(),
            reply,
        }) {
            return Err(Reply::error(
                "503 Service Unavailable",
                "the server is stopping",
            ));
        }
        let on = match answer.recv_timeout(CURFEW_WAIT) {
            Ok(Ok(on)) => on,
            Ok(Err(message)) => return Err(Reply::error("409 Conflict", &message)),
            Err(_) => {
                return Err(Reply::error(
                    "504 Gateway Timeout",
                    "the server did not answer in time; see the Log tab",
                ));
            }
        };
        // The match's options keep the roster in force for the next "new match" form.
        if let Some(mut info) = options::match_info(&self.state_dir)
            && info.options.curfew != roster.text()
        {
            info.options.curfew = roster.text().to_owned();
            if options::write_match_info(&self.state_dir, &info).is_err() {
                self.log("the match's info could not be written");
            }
        }
        self.log("changed the curfew roster");
        Ok(Reply::ok(&json!({
            "applied": true,
            "roster": roster.text(),
            "rows": curfew::rows_of(roster.text()).unwrap_or_default(),
            "curfewOn": on,
        })))
    }
}

/// The request's body as JSON (an empty body is `{}`), at most [`BODY_LIMIT`] bytes.
fn read_body(stream: &mut TcpStream, head: &Head) -> Result<Value, Reply> {
    if head.header("transfer-encoding").is_some() {
        return Err(Reply::error("411 Length Required", "send a Content-Length"));
    }
    let length: usize = match head.header("content-length") {
        Some(value) => value
            .trim()
            .parse()
            .map_err(|_| Reply::error("400 Bad Request", "a bad Content-Length"))?,
        None => 0,
    };
    if length > BODY_LIMIT {
        return Err(Reply::error(
            "413 Content Too Large",
            "the request is too large",
        ));
    }
    let start = head
        .bytes
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map_or(head.bytes.len(), |at| at + 4);
    let mut body = head.bytes[start..].to_vec();
    body.truncate(length);
    let mut chunk = [0_u8; 4096];
    while body.len() < length {
        let n = stream
            .read(&mut chunk)
            .map_err(|_| Reply::error("400 Bad Request", "the request ended early"))?;
        if n == 0 {
            return Err(Reply::error("400 Bad Request", "the request ended early"));
        }
        let take = n.min(length - body.len());
        body.extend_from_slice(&chunk[..take]);
    }
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(json!({}));
    }
    match serde_json::from_slice::<Value>(&body) {
        Ok(value @ Value::Object(_)) => Ok(value),
        _ => Err(Reply::error(
            "400 Bad Request",
            "the request is not a JSON object",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_password_is_kept_as_a_digest_and_compared_whole() {
        let quiet = |_: &str| {};
        assert!(AdminSecret::password("short").is_err());
        assert!(AdminSecret::token("only twelve!").is_err());
        let source = AdminSecret::password("correct horse\n").unwrap();
        assert!(!format!("{source:?}").contains("horse"));
        let password = Secret::new(source);
        assert!(password.matches("correct horse", &quiet));
        assert!(!password.matches("correct hors", &quiet));
        assert!(!password.matches("correct horse\n", &quiet));
    }

    #[test]
    fn a_secret_file_is_read_again_when_it_changes() {
        let quiet = |_: &str| {};
        let dir = std::env::temp_dir().join(format!("rom-net-secret-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("token");
        std::fs::write(&file, "first token, long enough\n").unwrap();
        let token = Secret::new(AdminSecret::token_file(&file).unwrap());
        assert!(token.matches("first token, long enough", &quiet));
        // A longer text changes the length even within the same second.
        std::fs::write(&file, "the second token, longer still").unwrap();
        assert!(token.matches("the second token, longer still", &quiet));
        assert!(!token.matches("first token, long enough", &quiet));
        // A broken rotation keeps the last good token.
        std::fs::write(&file, "short").unwrap();
        assert!(token.matches("the second token, longer still", &quiet));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_art_file_is_the_game_s_own() {
        for (name, bytes, kind) in ART {
            assert!(!bytes.is_empty(), "{name}");
            if *kind == SVG {
                assert!(String::from_utf8_lossy(bytes).contains("<svg"), "{name}");
            }
        }
    }
}
