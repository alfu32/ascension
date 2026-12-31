// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The Join form's public server list (task 190): a fleet host's public, running game servers
//! (`GET <host>/s/`, `docs/server-fleet.md` section 9), each with the address that joins it.
//! A server on another version than this game is shown greyed, with the reason.

use rom_net::PublicServer;

/// The official fleet host, the setting's default.
pub(super) const OFFICIAL_HOST: &str = "https://ascension-euw-1.duckdns.org";

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    /// The title, or the name when it has none.
    pub title: String,
    /// Name, version, players and phase in one line.
    pub line: String,
    /// The address that joins it: `https://<host>/s/<name>/`.
    pub address: String,
    /// Why this game cannot join it (another version); `None` when it can.
    pub refusal: Option<String>,
}

/// The rows of a host's list, joinable ones first, each group in the host's order.
pub(super) fn rows(host: &str, servers: &[PublicServer], ours: &str) -> Vec<Row> {
    let Ok(url) = rom_net::listing::host_url(host) else {
        return Vec::new();
    };
    let mut rows: Vec<Row> = servers
        .iter()
        .map(|s| {
            let players = match s.players {
                1 => "1 player".to_owned(),
                n => format!("{n} players"),
            };
            Row {
                title: if s.title.trim().is_empty() {
                    s.name.clone()
                } else {
                    s.title.trim().to_owned()
                },
                line: format!(
                    "{} · version {} · {players} · {}",
                    s.name,
                    if s.version.is_empty() {
                        "unknown"
                    } else {
                        &s.version
                    },
                    phase(s.phase.as_deref())
                ) + &drop_in(s),
                address: s.address(&url),
                refusal: s.refusal(ours),
            }
        })
        .collect();
    rows.sort_by_key(|r| r.refusal.is_some());
    rows
}

/// A drop-in match's free seats (task 238), or an open world's free slots and active players
/// (task 260), for the end of its line.
fn drop_in(server: &PublicServer) -> String {
    if server.open_world {
        let slots = match server.free_seats {
            0 => "no free slot".to_owned(),
            1 => "1 free slot".to_owned(),
            n => format!("{n} free slots"),
        };
        let active = match server.active_players {
            1 => "1 active".to_owned(),
            n => format!("{n} active"),
        };
        return format!(" · open world · {slots} · {active}");
    }
    if !server.drop_in {
        return String::new();
    }
    match server.free_seats {
        0 => " · drop-in · no free seat".into(),
        1 => " · drop-in · 1 free seat".into(),
        n => format!(" · drop-in · {n} free seats"),
    }
}

/// A match's phase in words.
fn phase(phase: Option<&str>) -> &str {
    match phase {
        Some("lobby") => "in the lobby",
        Some("countdown") => "starting",
        Some("playing") => "playing",
        Some("finished") => "finished",
        Some("stopped") => "stopped",
        Some(other) => other,
        None => "phase unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(name: &str, title: &str, version: &str, players: u64, phase: &str) -> PublicServer {
        PublicServer {
            name: name.into(),
            title: title.into(),
            version: version.into(),
            players,
            phase: Some(phase.into()),
            drop_in: false,
            free_seats: 0,
            open_world: false,
            active_players: 0,
        }
    }

    #[test]
    fn joinable_servers_come_first_and_others_say_why_not() {
        let list = [
            server("old", "Last week's league", "0.160.0", 0, "playing"),
            server("main", "Ascension", "0.167.0", 3, "lobby"),
            server("weekend", "", "0.167.0", 1, "playing"),
        ];
        let rows = rows("https://ascension.example.org/", &list, "0.167.0");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].title, "Ascension");
        assert_eq!(rows[0].address, "https://ascension.example.org/s/main/");
        assert_eq!(
            rows[0].line,
            "main · version 0.167.0 · 3 players · in the lobby"
        );
        assert_eq!(rows[1].title, "weekend", "no title: the name");
        assert_eq!(
            rows[1].line,
            "weekend · version 0.167.0 · 1 player · playing"
        );
        assert_eq!(rows[2].title, "Last week's league");
        assert_eq!(
            rows[2].refusal.as_deref(),
            Some("runs version 0.160.0; this game is 0.167.0")
        );
        assert!(rows[0].refusal.is_none() && rows[1].refusal.is_none());
        // Task 238: a drop-in match says so, with its free seats.
        let drop = PublicServer {
            drop_in: true,
            free_seats: 2,
            ..server("open", "Open world", "0.167.0", 1, "playing")
        };
        assert_eq!(
            super::rows("https://ascension.example.org/", &[drop], "0.167.0")[0].line,
            "open · version 0.167.0 · 1 player · playing · drop-in · 2 free seats"
        );
        // Task 260: an open world says so, with its free slots and active players.
        let world = PublicServer {
            drop_in: true,
            open_world: true,
            free_seats: 3,
            active_players: 2,
            ..server("world", "Open world", "0.167.0", 1, "playing")
        };
        assert_eq!(
            super::rows("https://ascension.example.org/", &[world], "0.167.0")[0].line,
            "world · version 0.167.0 · 1 player · playing · open world · 3 free slots · 2 active"
        );
        assert!(
            super::rows("", &list, "0.167.0").is_empty(),
            "no host, no rows"
        );
    }

    #[test]
    fn the_official_host_is_the_default() {
        let simple = super::super::simple::Simple::default();
        assert_eq!(simple.get("servers_host"), OFFICIAL_HOST);
    }
}
