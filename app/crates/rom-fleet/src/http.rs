// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Small HTTP/1.1 pieces over blocking sockets: reading a request's head and body, writing an
//! answer with the security headers, a loopback client, sessions in cookies, and the limit on
//! failed sign-ins. One request per connection (`Connection: close`).

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::secret;

/// The largest request body read or passed on: 64 KiB.
pub const BODY_LIMIT: usize = 64 * 1024;
/// Longest request head accepted.
pub const HEAD_LIMIT: usize = 16 * 1024;
/// Time allowed to send a request's head.
pub const HEAD_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a session lasts.
pub const SESSION: Duration = Duration::from_secs(12 * 3600);

/// An HTTP request's head, as read.
#[derive(Clone, Debug)]
pub struct Request {
    /// `GET`, `POST`, …
    pub method: String,
    /// The path and query as sent.
    pub target: String,
    /// The path, without the query.
    pub path: String,
    /// The query, without `?`.
    pub query: String,
    /// Header names in lower case, with their values.
    pub headers: Vec<(String, String)>,
    /// Every byte read: the head and whatever followed it.
    pub bytes: Vec<u8>,
    /// Where the head ends in `bytes`.
    pub head_len: usize,
    /// The connection's peer.
    pub peer: SocketAddr,
}

impl Request {
    /// A header's value.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The client's address: nginx's `X-Real-IP` (believed only from this machine), else the
    /// peer.
    pub fn client_ip(&self) -> IpAddr {
        let peer = self.peer.ip();
        if peer.is_loopback() {
            self.header("x-real-ip")
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(peer)
        } else {
            peer
        }
    }

    /// Came over https, as nginx on this machine says.
    pub fn secure(&self) -> bool {
        self.peer.ip().is_loopback()
            && self
                .header("x-forwarded-proto")
                .is_some_and(|p| p.trim().eq_ignore_ascii_case("https"))
    }

    /// Whether the request's `Origin` (or `Referer`) is the page's own.
    pub fn same_origin(&self) -> bool {
        let Some(host) = self.header("host") else {
            return false;
        };
        let expected = format!(
            "{}://{}",
            if self.secure() { "https" } else { "http" },
            host.trim()
        );
        let origin = match self.header("origin") {
            Some(origin) => origin.trim().to_owned(),
            None => {
                let Some(referer) = self.header("referer") else {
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

    /// A cookie's value.
    pub fn cookie(&self, name: &str) -> Option<String> {
        let cookies = self.header("cookie")?;
        cookies.split(';').find_map(|part| {
            let (n, v) = part.trim().split_once('=')?;
            (n == name && !v.is_empty() && v.len() <= 128).then(|| v.to_owned())
        })
    }

    /// A query parameter (no percent-decoding: the fleet's parameters are plain).
    pub fn query_param(&self, name: &str) -> Option<&str> {
        self.query.split('&').find_map(|pair| {
            let (n, v) = pair.split_once('=')?;
            (n == name).then_some(v)
        })
    }

    /// The `Authorization: Bearer` value.
    pub fn bearer(&self) -> Option<&str> {
        let (scheme, value) = self.header("authorization")?.trim().split_once(' ')?;
        scheme
            .eq_ignore_ascii_case("bearer")
            .then(|| value.trim())
            .filter(|v| v.len() <= 1024)
    }

    /// Whether the client asks for a WebSocket.
    pub fn is_upgrade(&self) -> bool {
        self.header("upgrade")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("websocket"))
    }

    /// The body's declared length; an error answer for a chunked body (411) or one over the
    /// limit (413).
    pub fn body_length(&self, limit: usize) -> Result<usize, Reply> {
        if self.header("transfer-encoding").is_some() {
            return Err(Reply::error("411 Length Required", "send a Content-Length"));
        }
        let length = match self.header("content-length") {
            Some(v) => v
                .trim()
                .parse::<usize>()
                .map_err(|_| Reply::error("400 Bad Request", "bad Content-Length"))?,
            None => 0,
        };
        if length > limit {
            return Err(Reply::error(
                "413 Content Too Large",
                "the body is too large",
            ));
        }
        Ok(length)
    }

    /// Reads the body (at most `limit` bytes).
    pub fn read_body(&self, stream: &mut TcpStream, limit: usize) -> Result<Vec<u8>, Reply> {
        let length = self.body_length(limit)?;
        let mut body = self.bytes[self.head_len..].to_vec();
        body.truncate(length);
        let mut chunk = [0_u8; 4096];
        while body.len() < length {
            let n = stream
                .read(&mut chunk)
                .map_err(|_| Reply::error("400 Bad Request", "the body ended early"))?;
            if n == 0 {
                return Err(Reply::error("400 Bad Request", "the body ended early"));
            }
            let take = n.min(length - body.len());
            body.extend_from_slice(&chunk[..take]);
        }
        Ok(body)
    }

    /// Reads a JSON object body (an empty body is `{}`).
    pub fn read_json(&self, stream: &mut TcpStream) -> Result<Value, Reply> {
        let body = self.read_body(stream, BODY_LIMIT)?;
        if body.iter().all(u8::is_ascii_whitespace) {
            return Ok(json!({}));
        }
        match serde_json::from_slice::<Value>(&body) {
            Ok(value @ Value::Object(_)) => Ok(value),
            _ => Err(Reply::error(
                "400 Bad Request",
                "the body must be a JSON object",
            )),
        }
    }
}

/// Reads a request's head.
pub fn read_request(stream: &mut TcpStream) -> Result<Request, String> {
    let peer = stream.peer_addr().map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        let n = stream.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("closed before the request ended".into());
        }
        bytes.extend_from_slice(&chunk[..n]);
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut request = httparse::Request::new(&mut headers);
        match request.parse(&bytes) {
            Ok(httparse::Status::Complete(head_len)) => {
                let target = request.path.unwrap_or("/").to_owned();
                let (path, query) = target
                    .split_once('?')
                    .map_or((target.clone(), String::new()), |(p, q)| {
                        (p.to_owned(), q.to_owned())
                    });
                let headers = request
                    .headers
                    .iter()
                    .map(|h| {
                        (
                            h.name.to_ascii_lowercase(),
                            String::from_utf8_lossy(h.value).into_owned(),
                        )
                    })
                    .collect();
                return Ok(Request {
                    method: request.method.unwrap_or("").to_owned(),
                    target,
                    path,
                    query,
                    headers,
                    bytes,
                    head_len,
                    peer,
                });
            }
            Ok(httparse::Status::Partial) if bytes.len() < HEAD_LIMIT => {}
            Ok(httparse::Status::Partial) => return Err("request head too long".into()),
            Err(error) => return Err(error.to_string()),
        }
    }
}

/// An answer.
#[derive(Clone, Debug)]
pub struct Reply {
    /// `200 OK`, …
    pub status: &'static str,
    /// The media type.
    pub kind: &'static str,
    /// The body.
    pub body: Vec<u8>,
    /// More header lines.
    pub headers: Vec<String>,
    /// A file the browser may keep (revalidated), not an answer it must never keep.
    pub cache: bool,
}

impl Reply {
    /// JSON with a status.
    pub fn json(status: &'static str, value: &Value) -> Self {
        Self {
            status,
            kind: "application/json",
            body: serde_json::to_vec(value).unwrap_or_default(),
            headers: Vec::new(),
            cache: false,
        }
    }

    /// JSON, 200.
    pub fn ok(value: &Value) -> Self {
        Self::json("200 OK", value)
    }

    /// `{"error": …}` with a status.
    pub fn error(status: &'static str, message: &str) -> Self {
        Self::json(status, &json!({ "error": message }))
    }

    /// A page.
    pub fn html(status: &'static str, body: String) -> Self {
        Self {
            status,
            kind: "text/html; charset=utf-8",
            body: body.into_bytes(),
            headers: Vec::new(),
            cache: false,
        }
    }

    /// A file of the page.
    pub fn file(kind: &'static str, body: &[u8]) -> Self {
        Self {
            status: "200 OK",
            kind,
            body: body.to_vec(),
            headers: Vec::new(),
            cache: true,
        }
    }

    /// A redirect.
    pub fn redirect(status: &'static str, location: &str) -> Self {
        Self {
            status,
            kind: "text/plain",
            body: b"moved\n".to_vec(),
            headers: vec![format!("Location: {location}")],
            cache: false,
        }
    }

    /// Adds a header line.
    pub fn with(mut self, header: String) -> Self {
        self.headers.push(header);
        self
    }

    /// The status code.
    pub fn code(&self) -> u16 {
        self.status
            .split(' ')
            .next()
            .and_then(|c| c.parse().ok())
            .unwrap_or(500)
    }

    /// Writes the answer with the security headers and ends it.
    pub fn write(&self, stream: &mut TcpStream) {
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
        finish(stream);
    }
}

/// How long an answered connection waits for its client to close.
const DRAIN_WAIT: Duration = Duration::from_secs(2);

/// Ends an answered connection without losing the answer: the write side is shut, then
/// whatever the client still sends (a body an early refusal never read: 401, 403, 413, 429…)
/// is read and dropped until it closes, at most 4 × the body limit or [`DRAIN_WAIT`]. Closing
/// with unread bytes would make the close a reset, and the client would see the reset instead
/// of the answer.
pub fn finish(stream: &mut TcpStream) {
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let until = std::time::Instant::now() + DRAIN_WAIT;
    let mut left = 4 * BODY_LIMIT;
    let mut buffer = [0_u8; 8192];
    while left > 0 {
        let now = std::time::Instant::now();
        if now >= until || stream.set_read_timeout(Some(until - now)).is_err() {
            break;
        }
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(n) => left = left.saturating_sub(n),
        }
    }
}

/// An answer read by [`call`].
#[derive(Clone, Debug)]
pub struct Answer {
    /// The status code.
    pub status: u16,
    /// Header names in lower case, with their values.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

impl Answer {
    /// A header's value.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The body as JSON (`null` when it is not).
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// One request to a server on this machine: `Connection: close`, the answer read to its end.
pub fn call(
    addr: SocketAddr,
    method: &str,
    target: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> Result<Answer, String> {
    let mut stream = TcpStream::connect_timeout(&addr, timeout.min(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    let mut head = format!("{method} {target} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(body) = body {
        head.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .map_err(|e| e.to_string())?;
    if let Some(body) = body {
        stream.write_all(body).map_err(|e| e.to_string())?;
    }
    let mut bytes = Vec::new();
    stream
        .take(32 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let mut parsed = [httparse::EMPTY_HEADER; 64];
    let mut response = httparse::Response::new(&mut parsed);
    let head_len = match response.parse(&bytes) {
        Ok(httparse::Status::Complete(n)) => n,
        _ => return Err("no answer".into()),
    };
    let headers: Vec<(String, String)> = response
        .headers
        .iter()
        .map(|h| {
            (
                h.name.to_ascii_lowercase(),
                String::from_utf8_lossy(h.value).into_owned(),
            )
        })
        .collect();
    let mut body = bytes[head_len..].to_vec();
    if let Some(length) = headers
        .iter()
        .find(|(n, _)| n == "content-length")
        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
    {
        body.truncate(length);
    }
    Ok(Answer {
        status: response.code.unwrap_or(0),
        headers,
        body,
    })
}

/// A request handler: the connection and its request's head.
pub type Handler = Arc<dyn Fn(TcpStream, Request) + Send + Sync>;

/// Accepts connections until `stop` is set, one thread each (at most `max` at once), reads
/// each request's head and hands both to `handler`.
pub fn accept_loop(listener: TcpListener, stop: Arc<AtomicBool>, max: usize, handler: Handler) {
    let open = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Ok(mut stream) = stream else { continue };
        if open.load(Ordering::SeqCst) >= max {
            continue;
        }
        open.fetch_add(1, Ordering::SeqCst);
        let (handler, open_here) = (Arc::clone(&handler), Arc::clone(&open));
        let spawned = std::thread::Builder::new()
            .name("rom-fleet conn".into())
            .spawn(move || {
                let _ = stream.set_nodelay(true);
                let _ = stream.set_read_timeout(Some(HEAD_TIMEOUT));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
                if let Ok(request) = read_request(&mut stream) {
                    handler(stream, request);
                }
                open_here.fetch_sub(1, Ordering::SeqCst);
            });
        if spawned.is_err() {
            open.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Signed-in sessions: only the digest of each session's random token is kept.
pub struct Sessions {
    map: BTreeMap<String, (Instant, String)>,
    max: usize,
}

impl Sessions {
    /// At most `max` sessions; the oldest goes first.
    pub fn new(max: usize) -> Self {
        Self {
            map: BTreeMap::new(),
            max,
        }
    }

    /// A new session for `who`: its token (for the cookie).
    pub fn open(&mut self, who: &str) -> Result<String, crate::FleetError> {
        let token = secret::new_token()?;
        let now = Instant::now();
        self.map.retain(|_, (until, _)| *until > now);
        while self.map.len() >= self.max {
            let Some(oldest) = self
                .map
                .iter()
                .min_by_key(|(_, (until, _))| *until)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.map.remove(&oldest);
        }
        self.map
            .insert(secret::digest_hex(&token), (now + SESSION, who.to_owned()));
        Ok(token)
    }

    /// Who holds this session token, while it lasts.
    pub fn who(&mut self, token: &str) -> Option<String> {
        let now = Instant::now();
        self.map.retain(|_, (until, _)| *until > now);
        let digest = secret::digest_hex(token);
        // The map is searched by digest; the digest is compared, never the token.
        self.map.get(&digest).map(|(_, who)| who.clone())
    }

    /// Ends a session.
    pub fn close(&mut self, token: &str) {
        self.map.remove(&secret::digest_hex(token));
    }

    /// Ends every session.
    pub fn clear(&mut self) {
        self.map.clear();
    }
}

/// The session cookie for `path`.
pub fn session_cookie(name: &str, token: &str, path: &str, secure: bool) -> String {
    format!(
        "Set-Cookie: {name}={token}; Path={path}; HttpOnly; SameSite=Strict; Max-Age={}{}",
        SESSION.as_secs(),
        if secure { "; Secure" } else { "" }
    )
}

/// A cookie that ends the session.
pub fn clear_cookie(name: &str, path: &str) -> String {
    format!("Set-Cookie: {name}=; Path={path}; HttpOnly; SameSite=Strict; Max-Age=0")
}

/// Failed sign-ins allowed from one address in a minute.
const FAILURES_ALLOWED: usize = 5;
/// The window they are counted in.
const WINDOW: Duration = Duration::from_secs(60);
/// The first wait; it doubles each time, up to an hour.
const BLOCK: Duration = Duration::from_secs(30);
const BLOCK_MAX: Duration = Duration::from_secs(3600);
const MAX_ADDRESSES: usize = 4096;

#[derive(Default)]
struct Failures {
    recent: Vec<Instant>,
    strikes: u32,
    blocked_until: Option<Instant>,
}

/// The limit on failed sign-ins per address: 5 a minute, then a wait of 30 s that doubles up
/// to an hour. While an address waits, even the right secret is refused.
#[derive(Default)]
pub struct Throttle {
    map: BTreeMap<IpAddr, Failures>,
}

impl Throttle {
    /// The wait left for an address.
    pub fn blocked(&self, ip: IpAddr) -> Option<Duration> {
        let until = self.map.get(&ip)?.blocked_until?;
        let left = until.saturating_duration_since(Instant::now());
        (!left.is_zero()).then_some(left)
    }

    /// Counts a failure.
    pub fn failed(&mut self, ip: IpAddr) {
        let now = Instant::now();
        if self.map.len() >= MAX_ADDRESSES && !self.map.contains_key(&ip) {
            self.map.retain(|_, f| {
                f.blocked_until.is_some_and(|t| t > now)
                    || f.recent
                        .last()
                        .is_some_and(|t| now.duration_since(*t) < WINDOW)
            });
            if self.map.len() >= MAX_ADDRESSES {
                return;
            }
        }
        let entry = self.map.entry(ip).or_default();
        entry.recent.retain(|t| now.duration_since(*t) < WINDOW);
        entry.recent.push(now);
        if entry.recent.len() >= FAILURES_ALLOWED {
            let wait = BLOCK
                .saturating_mul(1 << entry.strikes.min(10))
                .min(BLOCK_MAX);
            entry.strikes += 1;
            entry.blocked_until = Some(now + wait);
            entry.recent.clear();
        }
    }

    /// Forgets an address's failures after a right sign-in.
    pub fn succeeded(&mut self, ip: IpAddr) {
        self.map.remove(&ip);
    }

    /// The 429 answer for a waiting address.
    pub fn refusal(left: Duration) -> Reply {
        let seconds = left.as_secs().max(1);
        Reply::error(
            "429 Too Many Requests",
            &format!("too many failed sign-ins: try again in {seconds} s"),
        )
        .with(format!("Retry-After: {seconds}"))
    }
}

/// A log line with folders replaced by names and keys masked: never a path or a secret in an
/// answer.
pub fn mask_line(line: &str, folders: &[(String, &str)]) -> String {
    let mut out = line.to_owned();
    for (folder, name) in folders {
        if !folder.is_empty() {
            out = out.replace(folder.as_str(), name);
        }
    }
    let words: Vec<String> = out
        .split(' ')
        .map(|word| {
            let bare = word.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | '"' | '\''));
            let is_path = [
                "/home/", "/tmp/", "/var/", "/etc/", "/opt/", "/usr/", "/root/", "/srv/",
            ]
            .iter()
            .any(|p| bare.starts_with(p));
            if is_path {
                word.replace(bare, "[path]")
            } else {
                word.to_owned()
            }
        })
        .collect();
    let out = words.join(" ");
    if let Some(rest) = out.strip_prefix("key: ")
        && !rest.is_empty()
    {
        return "key: [hidden]".into();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_throttle_blocks_after_five_failures() {
        let mut t = Throttle::default();
        let ip: IpAddr = [10, 0, 0, 1].into();
        for _ in 0..4 {
            t.failed(ip);
            assert!(t.blocked(ip).is_none());
        }
        t.failed(ip);
        assert!(t.blocked(ip).is_some());
        t.succeeded(ip);
        assert!(t.blocked(ip).is_none());
    }

    #[test]
    fn sessions_open_find_and_close() {
        let mut s = Sessions::new(2);
        let a = s.open("owner").unwrap();
        let b = s.open("owner").unwrap();
        assert_eq!(s.who(&a).as_deref(), Some("owner"));
        let c = s.open("owner").unwrap();
        // At most two: the oldest went.
        assert!(s.who(&a).is_none());
        assert!(s.who(&b).is_some() && s.who(&c).is_some());
        s.close(&b);
        assert!(s.who(&b).is_none());
    }

    #[test]
    fn lines_lose_their_paths_and_keys() {
        let folders = vec![("/srv/fleet/instances/a/state".to_owned(), "<state>")];
        assert_eq!(
            mask_line("state in /srv/fleet/instances/a/state, ok", &folders),
            "state in <state>, ok"
        );
        assert_eq!(
            mask_line("cannot read /home/someone/x.txt", &[]),
            "cannot read [path]"
        );
        assert_eq!(mask_line("key: ABCD-EFGH", &[]), "key: [hidden]");
        assert_eq!(
            mask_line("address: http://127.0.0.1:7401/s/a/", &[]),
            "address: http://127.0.0.1:7401/s/a/"
        );
    }
}
