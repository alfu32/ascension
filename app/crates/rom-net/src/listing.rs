// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The public server list (task 190, `docs/server-fleet.md` section 9): a fleet host answers
//! `GET https://<host>/s/` with its public, running instances; the launcher's Join form shows
//! them and joins one at `https://<host>/s/<name>/`.

use std::io::{Read, Write};
use std::time::Duration;

use serde::Deserialize;

use crate::NetError;
use crate::url::ServerUrl;

/// The longest answer read.
const ANSWER_LIMIT: u64 = 1 << 20;
/// How long the list may take to arrive.
const READ_TIMEOUT: Duration = Duration::from_secs(10);

/// One public game server of a fleet host.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PublicServer {
    /// The instance's name, `[a-z0-9-]{1,24}`.
    pub name: String,
    /// The title the host gave it.
    pub title: String,
    /// Its game version.
    pub version: String,
    /// People connected.
    pub players: u64,
    /// `lobby`, `countdown`, `playing`, `finished`; `None` when not known.
    pub phase: Option<String>,
    /// A drop-in match (task 238): no lobby; people take free seats at any moment.
    pub drop_in: bool,
    /// The seats free to take now (a drop-in match).
    pub free_seats: u64,
    /// An open world (task 260): free slots hold nothing until someone takes one; it never ends.
    pub open_world: bool,
    /// Players in the world now (an open world): neither dormant nor defeated.
    pub active_players: u64,
    /// How people without a key are admitted (task 263): `key`, `open` or `password`; a host
    /// from before says nothing, which is keys.
    pub admission: String,
}

impl PublicServer {
    /// Whether anyone may join it without a key (task 263): open, or with its password.
    pub fn keyless(&self) -> bool {
        matches!(self.admission.as_str(), "open" | "password")
    }

    /// Whether it asks for a password (task 263).
    pub fn needs_password(&self) -> bool {
        self.admission == "password"
    }

    /// The address to join it at, on the host the list came from: `https://<host>/s/<name>/`.
    pub fn address(&self, host: &ServerUrl) -> String {
        let scheme = if host.secure { "https" } else { "http" };
        format!("{scheme}://{}/s/{}/", host.authority(), self.name)
    }

    /// Why this game cannot join it, if it cannot: a server on another version.
    pub fn refusal(&self, ours: &str) -> Option<String> {
        (self.version != ours).then(|| {
            format!(
                "runs version {}; this game is {ours}",
                if self.version.is_empty() {
                    "unknown"
                } else {
                    &self.version
                }
            )
        })
    }
}

fn plain_name(name: &str) -> bool {
    (1..=24).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The fleet host of a setting: `https://host`, `host` (https), or `http://host:port`; the
/// path is ignored, the list is always at `/s/`.
pub fn host_url(text: &str) -> Result<ServerUrl, NetError> {
    let text = text.trim();
    let with_scheme = if text.contains("://") {
        text.to_owned()
    } else {
        format!("https://{text}")
    };
    let mut url = ServerUrl::parse(&with_scheme)?;
    url.path = "/".into();
    Ok(url)
}

/// Reads the list's JSON (`{"servers": […]}`); entries with a name that is not a plain
/// instance name are left out.
pub fn parse_listing(body: &[u8]) -> Result<Vec<PublicServer>, NetError> {
    #[derive(Deserialize)]
    struct Listing {
        servers: Vec<PublicServer>,
    }
    let listing: Listing = serde_json::from_slice(body)
        .map_err(|e| NetError::Protocol(format!("the server list: {e}")))?;
    Ok(listing
        .servers
        .into_iter()
        .filter(|s| plain_name(&s.name))
        .collect())
}

/// An HTTP/1.1 answer's body: its status must be 200; a chunked body is put together.
fn answer_body(answer: &[u8]) -> Result<Vec<u8>, NetError> {
    let end = answer
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| NetError::Protocol("the server list: no answer".into()))?;
    let head = String::from_utf8_lossy(&answer[..end]);
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap_or("");
    let code = status.split(' ').nth(1).unwrap_or("");
    if code != "200" {
        return Err(NetError::Protocol(format!(
            "the server list: the host answered {}",
            status.split_once(' ').map_or(status, |(_, s)| s).trim()
        )));
    }
    let chunked = lines.any(|line| {
        line.split_once(':').is_some_and(|(n, v)| {
            n.trim().eq_ignore_ascii_case("transfer-encoding")
                && v.trim().eq_ignore_ascii_case("chunked")
        })
    });
    let body = &answer[end + 4..];
    if !chunked {
        return Ok(body.to_vec());
    }
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let line_end = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| NetError::Protocol("the server list: a broken chunk".into()))?;
        let size_text = String::from_utf8_lossy(&rest[..line_end]);
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| NetError::Protocol("the server list: a broken chunk".into()))?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Ok(out);
        }
        if rest.len() < size {
            return Err(NetError::Protocol("the server list: cut short".into()));
        }
        out.extend_from_slice(&rest[..size]);
        rest = rest.get(size + 2..).unwrap_or(&[]);
    }
}

/// Fetches a fleet host's public servers (`GET <host>/s/`), over TLS for `https://`.
pub fn fetch_public_servers(host: &str) -> Result<Vec<PublicServer>, NetError> {
    let url = host_url(host)?;
    let mut stream = crate::transport::open(&url)?;
    stream_timeouts(&stream)?;
    write!(
        stream,
        "GET /s/ HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\n\
         User-Agent: ascension-launcher/{}\r\nConnection: close\r\n\r\n",
        url.authority(),
        crate::VERSION
    )?;
    stream.flush()?;
    let mut answer = Vec::new();
    let read = (&mut stream).take(ANSWER_LIMIT).read_to_end(&mut answer);
    // A TLS peer that closes without its close notice still sent the whole answer.
    if let Err(error) = read
        && answer.is_empty()
    {
        return Err(error.into());
    }
    parse_listing(&answer_body(&answer)?)
}

fn stream_timeouts(stream: &crate::transport::ClientStream) -> Result<(), NetError> {
    use crate::transport::Socket;
    stream.tcp().set_read_timeout(Some(READ_TIMEOUT))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn a_listing_is_read_and_its_addresses_are_made() {
        let body = br#"{"servers":[
            {"name":"main","title":"Ascension","version":"0.167.0","players":3,"phase":"playing","drop_in":true,"free_seats":2,"open_world":true,"active_players":4,"admission":"password","path":"/s/main/"},
            {"name":"old","title":"","version":"0.160.0","players":0,"phase":null},
            {"name":"../x","title":"bad","version":"0.167.0"}
        ]}"#;
        let list = parse_listing(body).unwrap();
        assert_eq!(list.len(), 2, "a name that is not plain is left out");
        assert_eq!(list[0].players, 3);
        assert_eq!(list[1].phase, None);
        // Task 238: a drop-in match and its free seats; a list without them has none.
        assert!(list[0].drop_in && list[0].free_seats == 2);
        assert!(!list[1].drop_in && list[1].free_seats == 0);
        // Task 260: an open world and its active players.
        assert!(list[0].open_world && list[0].active_players == 4);
        assert!(!list[1].open_world && list[1].active_players == 0);
        // Task 263: the admission; a host that does not say is keys.
        assert!(list[0].keyless() && list[0].needs_password());
        assert!(!list[1].keyless() && !list[1].needs_password());
        let host = host_url("ascension.example.org").unwrap();
        assert_eq!(
            list[0].address(&host),
            "https://ascension.example.org/s/main/"
        );
        let local = host_url("http://127.0.0.1:18095/fleet/").unwrap();
        assert_eq!(list[0].address(&local), "http://127.0.0.1:18095/s/main/");
        assert_eq!(list[0].refusal("0.167.0"), None);
        assert_eq!(
            list[1].refusal("0.167.0").unwrap(),
            "runs version 0.160.0; this game is 0.167.0"
        );
        assert!(parse_listing(b"not json").is_err());
    }

    #[test]
    fn answers_plain_and_chunked() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\n{\"servers\":[]}";
        assert_eq!(answer_body(plain).unwrap(), b"{\"servers\":[]}");
        let chunked =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n{\"ser\r\n9;x=1\r\nvers\":[]}\r\n0\r\n\r\n";
        assert_eq!(answer_body(chunked).unwrap(), b"{\"servers\":[]}");
        let missing = b"HTTP/1.1 404 Not Found\r\n\r\n{}";
        assert!(
            answer_body(missing)
                .unwrap_err()
                .to_string()
                .contains("404")
        );
    }

    #[test]
    fn the_list_is_fetched_from_a_host() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0_u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut chunk).unwrap();
                assert!(n > 0, "the request ended early");
                request.extend_from_slice(&chunk[..n]);
            }
            let request = String::from_utf8_lossy(&request).into_owned();
            let body = r#"{"servers":[{"name":"alpha","title":"Alpha","version":"1.0.0","players":1,"phase":"lobby"}]}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            request
        });
        let list = fetch_public_servers(&format!("http://127.0.0.1:{port}")).unwrap();
        assert_eq!(list[0].name, "alpha");
        assert_eq!(list[0].phase.as_deref(), Some("lobby"));
        let request = server.join().unwrap();
        assert!(request.starts_with("GET /s/ HTTP/1.1\r\n"), "{request}");
        assert!(request.contains(&format!("Host: 127.0.0.1:{port}\r\n")));
    }
}
