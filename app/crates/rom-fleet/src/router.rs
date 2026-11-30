// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The router (`docs/server-fleet.md` sections 2, 2a and 8): nginx sends `/s/`, `/ws`,
//! `/status` and `/fleet/` to the master, which passes each request on by its path.
//!
//! | Path | Goes to |
//! | --- | --- |
//! | `/s/<name>/admin`, `/s/<name>/admin/…` | the instance's manager |
//! | `/s/<name>/…` (`ws`, `status`, …) | the instance's game server |
//! | `/ws`, `/status` | the default instance's game server |
//!
//! The path is passed on as it came (the game runs with `--path /s/<name>/`), or with
//! `/s/<name>` taken off for a server that runs at `--path /` (an adopted one). Both HTTP and
//! WebSocket are carried; the router adds `X-Real-IP`, `X-Forwarded-For` and
//! `X-Forwarded-Proto`, refuses bodies over 64 KiB, and drops a WebSocket idle for 10 minutes.
//! A stopped instance answers 503 with a short page.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use crate::http::{self, Reply, Request};

/// How the router passes requests on.
#[derive(Clone, Debug)]
pub struct Limits {
    /// A WebSocket with no traffic either way this long is dropped.
    pub idle: Duration,
    /// The largest request body passed on.
    pub body: usize,
    /// How long an answer may take.
    pub upstream: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(600),
            body: http::BODY_LIMIT,
            upstream: Duration::from_secs(200),
        }
    }
}

/// Where one instance's traffic goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// The game server.
    pub game: SocketAddr,
    /// The manager; `None` while an adopted server runs outside the fleet.
    pub manager: Option<SocketAddr>,
    /// Take `/s/<name>` off the path (a server at `--path /`).
    pub strip: bool,
    /// `None` when traffic may pass; else the state the 503 page names (`stopped`, …).
    pub down: Option<String>,
}

/// Every instance's route and the default instance.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// By instance name.
    pub routes: BTreeMap<String, Route>,
    /// The instance answering `/ws` and `/status`.
    pub default: Option<String>,
}

/// The routes, changed at once when an instance is made, stopped or removed.
pub type Routes = Arc<RwLock<Table>>;

/// Where a request goes.
#[derive(Debug, PartialEq, Eq)]
pub enum Target {
    /// To this address, with this path and query.
    Pass(SocketAddr, String),
    /// An answer of the router's own.
    Answer(u16, String),
}

/// Decides where a request goes.
pub fn target(table: &Table, path: &str, query: &str) -> Target {
    let with_query = |p: String| {
        if query.is_empty() {
            p
        } else {
            format!("{p}?{query}")
        }
    };
    if path == "/ws" || path == "/status" {
        let Some(name) = &table.default else {
            return Target::Answer(404, "no default server: ask for the server's link".into());
        };
        let Some(route) = table.routes.get(name) else {
            return Target::Answer(404, "no default server: ask for the server's link".into());
        };
        if let Some(down) = &route.down {
            return Target::Answer(503, format!("{name} is {down}"));
        }
        return Target::Pass(route.game, with_query(path.into()));
    }
    let Some(rest) = path.strip_prefix("/s/") else {
        return Target::Answer(404, "not found".into());
    };
    let (name, local) = rest.split_once('/').unwrap_or((rest, ""));
    let Some(route) = table.routes.get(name) else {
        return Target::Answer(404, "no such server".into());
    };
    if !rest.contains('/') {
        return Target::Answer(301, format!("/s/{name}/"));
    }
    if let Some(down) = &route.down {
        return Target::Answer(503, format!("{name} is {down}"));
    }
    let passed = if route.strip {
        format!("/{local}")
    } else {
        path.to_owned()
    };
    if local == "admin" || local.starts_with("admin/") {
        return match route.manager {
            Some(manager) => Target::Pass(manager, with_query(path.to_owned())),
            None => Target::Answer(
                503,
                format!("{name}'s admin page is not run by the fleet yet"),
            ),
        };
    }
    Target::Pass(route.game, with_query(passed))
}

/// The short page of a router answer.
fn page(code: u16, text: &str) -> Reply {
    let status = crate::manager::status_text(code);
    let body = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Ascension</title>\
         <body style=\"background:#0c1118;color:#f2f2f2;font-family:sans-serif;padding:24px\">\
         <h1 style=\"color:#e8c98a;font-weight:500\">Ascension</h1><p>{}</p></body></html>",
        escape(text)
    );
    let mut reply = Reply::html(status, body);
    if code == 503 {
        reply = reply.with("Retry-After: 30".into());
    }
    reply
}

/// Text for a page.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Passes one request on (or answers it), then carries the answer back, or both directions
/// of a WebSocket.
pub fn proxy(mut stream: TcpStream, request: &Request, routes: &Routes, limits: &Limits) {
    let decided = routes
        .read()
        .map(|t| target(&t, &request.path, &request.query))
        .unwrap_or(Target::Answer(500, "router".into()));
    let (upstream_addr, path) = match decided {
        Target::Pass(addr, path) => (addr, path),
        Target::Answer(301, location) => {
            Reply::redirect("301 Moved Permanently", &location).write(&mut stream);
            return;
        }
        Target::Answer(code, text) => {
            page(code, &text).write(&mut stream);
            return;
        }
    };
    let upgrade = request.is_upgrade();
    let length = match request.body_length(limits.body) {
        Ok(length) => length,
        Err(reply) => {
            reply.write(&mut stream);
            return;
        }
    };
    let Ok(mut upstream) = TcpStream::connect_timeout(&upstream_addr, Duration::from_secs(5))
    else {
        page(503, "the server is not answering; try again in a moment").write(&mut stream);
        return;
    };
    let _ = upstream.set_nodelay(true);
    let _ = upstream.set_write_timeout(Some(Duration::from_secs(30)));
    let head = forwarded_head(request, &path, upgrade);
    let early = &request.bytes[request.head_len..];
    let early = &early[..early.len().min(if upgrade { early.len() } else { length })];
    if upstream.write_all(head.as_bytes()).is_err() || upstream.write_all(early).is_err() {
        page(502, "the server closed the connection").write(&mut stream);
        return;
    }
    if upgrade {
        tunnel(stream, upstream, limits.idle);
        return;
    }
    // The rest of the body, exactly as long as it said.
    let rest = (length - early.len()) as u64;
    if rest > 0 && std::io::copy(&mut (&stream).take(rest), &mut upstream).is_err() {
        return;
    }
    let _ = upstream.set_read_timeout(Some(limits.upstream));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let _ = std::io::copy(&mut upstream, &mut stream);
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Write);
}

/// The request's head as it is passed on.
fn forwarded_head(request: &Request, path: &str, upgrade: bool) -> String {
    const DROPPED: [&str; 11] = [
        "connection",
        "keep-alive",
        "proxy-connection",
        "te",
        "trailer",
        "upgrade",
        "x-real-ip",
        "x-forwarded-for",
        "x-forwarded-proto",
        "forwarded",
        "proxy-authorization",
    ];
    let ip = request.client_ip();
    let chain = if request.peer.ip().is_loopback() {
        request
            .header("x-forwarded-for")
            .map(|c| format!("{}, ", c.trim()))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let mut head = format!("{} {path} HTTP/1.1\r\n", request.method);
    for (name, value) in &request.headers {
        if !DROPPED.contains(&name.as_str()) {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    head.push_str(&format!(
        "x-real-ip: {ip}\r\nx-forwarded-for: {chain}{ip}\r\nx-forwarded-proto: {}\r\n",
        if request.secure() { "https" } else { "http" }
    ));
    if upgrade {
        head.push_str("connection: Upgrade\r\nupgrade: websocket\r\n");
    } else {
        head.push_str("connection: close\r\n");
    }
    head.push_str("\r\n");
    head
}

/// Carries bytes both ways until either side closes or nothing passes for `idle`.
fn tunnel(client: TcpStream, upstream: TcpStream, idle: Duration) {
    let started = Instant::now();
    let last = Arc::new(AtomicU64::new(0));
    let poll = idle
        .min(Duration::from_secs(30))
        .max(Duration::from_millis(50));
    let pump = move |mut from: TcpStream, mut to: TcpStream, last: Arc<AtomicU64>| {
        let _ = from.set_read_timeout(Some(poll));
        let _ = to.set_write_timeout(Some(Duration::from_secs(30)));
        let mut buffer = [0_u8; 16 * 1024];
        loop {
            match from.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    if to.write_all(&buffer[..n]).is_err() {
                        break;
                    }
                    last.store(started.elapsed().as_millis() as u64, Ordering::SeqCst);
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    let quiet = started.elapsed().as_millis() as u64 - last.load(Ordering::SeqCst);
                    if quiet >= idle.as_millis() as u64 {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = from.shutdown(Shutdown::Both);
        let _ = to.shutdown(Shutdown::Both);
    };
    let (Ok(client_2), Ok(upstream_2)) = (client.try_clone(), upstream.try_clone()) else {
        return;
    };
    let back = {
        let last = Arc::clone(&last);
        std::thread::Builder::new()
            .name("rom-fleet tunnel".into())
            .spawn(move || pump(upstream_2, client_2, last))
    };
    pump(client, upstream, last);
    if let Ok(back) = back {
        let _ = back.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Table {
        let mut routes = BTreeMap::new();
        routes.insert(
            "main".into(),
            Route {
                game: "127.0.0.1:7400".parse().unwrap(),
                manager: None,
                strip: true,
                down: None,
            },
        );
        routes.insert(
            "week".into(),
            Route {
                game: "127.0.0.1:7402".parse().unwrap(),
                manager: Some("127.0.0.1:7502".parse().unwrap()),
                strip: false,
                down: None,
            },
        );
        routes.insert(
            "off".into(),
            Route {
                game: "127.0.0.1:7403".parse().unwrap(),
                manager: Some("127.0.0.1:7503".parse().unwrap()),
                strip: false,
                down: Some("stopped".into()),
            },
        );
        Table {
            routes,
            default: Some("main".into()),
        }
    }

    #[test]
    fn paths_choose_their_targets() {
        let t = table();
        let game = |p: u16| SocketAddr::from(([127, 0, 0, 1], p));
        assert_eq!(
            target(&t, "/s/week/ws", ""),
            Target::Pass(game(7402), "/s/week/ws".into())
        );
        assert_eq!(
            target(&t, "/s/week/admin/api/status", ""),
            Target::Pass(game(7502), "/s/week/admin/api/status".into())
        );
        assert_eq!(
            target(&t, "/s/week/admin/login/ticket", "t=1"),
            Target::Pass(game(7502), "/s/week/admin/login/ticket?t=1".into())
        );
        assert_eq!(
            target(&t, "/s/main/status", ""),
            Target::Pass(game(7400), "/status".into())
        );
        assert!(matches!(
            target(&t, "/s/main/admin/", ""),
            Target::Answer(503, _)
        ));
        assert_eq!(
            target(&t, "/ws", ""),
            Target::Pass(game(7400), "/ws".into())
        );
        assert!(matches!(
            target(&t, "/s/off/ws", ""),
            Target::Answer(503, _)
        ));
        assert!(matches!(
            target(&t, "/s/nope/ws", ""),
            Target::Answer(404, _)
        ));
        assert_eq!(
            target(&t, "/s/week", ""),
            Target::Answer(301, "/s/week/".into())
        );
        assert!(matches!(target(&t, "/other", ""), Target::Answer(404, _)));
        let none = Table {
            default: None,
            ..table()
        };
        assert_eq!(
            target(&none, "/status", ""),
            Target::Answer(404, "no default server: ask for the server's link".into())
        );
    }
}
