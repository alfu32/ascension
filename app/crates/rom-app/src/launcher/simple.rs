// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The simple launcher's four forms, window-independent: each one fills the same advanced
//! [`Form`] (and so the same `Options`) that the command line gives.

use std::collections::BTreeMap;

use serde_json::Value;

use super::form::Form;
use crate::args;

/// The most players in one match (task 262: the one limit of `rom-match`).
const MAX_PLAYERS: u32 = rom_match::MAX_SEATS;

/// The game speeds the simple forms offer (task 186), in percent of the normal 20 ticks a
/// second; the game and `rom serve` take any speed from 1 to 10 000.
pub(super) const SPEEDS: [u32; 6] = [25, 50, 100, 150, 200, 300];

/// The four things the simple launcher starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    /// Standalone.
    Play,
    /// Standalone with a server: you play, others join.
    Host,
    /// A client.
    Join,
    /// A server without a game window.
    Serve,
}

impl Mode {
    #[cfg(test)]
    pub const ALL: [Mode; 4] = [Mode::Play, Mode::Host, Mode::Join, Mode::Serve];

    /// The big choice's title.
    pub fn title(self) -> &'static str {
        match self {
            Mode::Play => "Play",
            Mode::Host => "Host a game",
            Mode::Join => "Join a game",
            Mode::Serve => "Run a server",
        }
    }

    /// The one line under the choice.
    pub fn blurb(self) -> &'static str {
        match self {
            Mode::Play => "Start a game on this computer against computer players.",
            Mode::Host => "You play here and others join over the network.",
            Mode::Join => "Join a game that someone else hosts or a server runs.",
            Mode::Serve => "Run a game server with no game window, only a status window.",
        }
    }

    /// The label of the form's final button.
    pub fn action(self) -> &'static str {
        match self {
            Mode::Play => "Start",
            Mode::Host => "Host",
            Mode::Join => "Join",
            Mode::Serve => "Start server",
        }
    }
}

/// Every field of every simple form, with its default; the values are the text the form shows.
pub(super) const FIELDS: &[(&str, &str)] = &[
    // Play and Host: your side.
    ("race", ""),
    ("opponents", "3"),
    // The computers' difficulty: easiest unless chosen (owner, task 183).
    ("difficulty", "easiest"),
    // Shared by Play, Host and Run a server.
    ("style", "map.many_worlds"),
    // Start placement: blank keeps the rules' default (task 112).
    ("placement", ""),
    // Whether the city area limits building (task 158): on or off.
    ("city_area", "on"),
    // Whether builders may build in an ally's territory (task 192): off or on.
    ("cooperative_building", "off"),
    // When a player is out (task 221): conquest, capital (capital hold) or sudden_death.
    ("elimination", "conquest"),
    // Whether players may switch teams during the match (task 196): on or off.
    ("team_switching", "on"),
    // The team of each seat in seat order (task 195): `1,2,-,2`, `-` for none; blank for none.
    ("teams", ""),
    // The economy's pace (tasks 159, 166): gathering rate and research speed, in percent.
    ("gather_rate", "100"),
    ("research_speed", "100"),
    // Weekly UTC hours without attacks between players (task 184); blank for none.
    ("curfew", ""),
    // Starting age (an ordinal), a setup script (a file) and, in Play, watching the computers
    // (task 112's presets and the forms' script choice); blank or "false" leave them off.
    ("age", ""),
    ("script", ""),
    ("watch", "false"),
    ("seed", ""),
    ("speed", "100"),
    ("drop", "pause-then-computer"),
    // Seconds a paused match waits for a dropped person (task 183's presets wait 300).
    ("wait", "120"),
    // Host and Run a server: a drop-in match, no lobby (task 238): off or on; or an open world
    // (task 260), drop-in too: open.
    ("drop_in", "off"),
    // Host and Run a server: how people without a key come in (task 263): blank for the match's
    // default, key, open or password.
    ("admission", ""),
    // Host and Run a server.
    ("remote", "1"),
    ("port", "7400"),
    // Join.
    ("url", ""),
    // The fleet host whose public servers the Join form lists (task 190).
    ("servers_host", super::servers::OFFICIAL_HOST),
    ("key", ""),
    ("name", ""),
    // Run a server.
    ("bind", "127.0.0.1"),
    ("humans", "2"),
    ("computers", "0"),
    ("autosave", "5"),
];

/// The values of the simple forms, remembered between runs in the launcher's settings file.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Simple {
    values: BTreeMap<String, String>,
}

impl Default for Simple {
    fn default() -> Self {
        Self {
            values: FIELDS
                .iter()
                .map(|(key, value)| ((*key).into(), (*value).into()))
                .collect(),
        }
    }
}

impl Simple {
    /// The text of a field.
    pub fn get(&self, key: &str) -> &str {
        self.values.get(key).map_or("", String::as_str)
    }

    /// Changes one field.
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        self.values.insert(key.into(), value.into());
    }

    /// Every field, for the settings file.
    pub fn values(&self) -> &BTreeMap<String, String> {
        &self.values
    }

    /// Reads known fields; others and mistyped ones keep their defaults.
    pub fn from_json(value: &Value) -> Self {
        let mut simple = Self::default();
        for (key, _) in FIELDS {
            if let Some(text) = value.get(*key).and_then(Value::as_str) {
                simple.set(key, text);
            }
        }
        simple
    }

    /// The whole-number range a stepper keeps field `key` in, if it is a count.
    pub fn bounds(key: &str) -> Option<(u32, u32)> {
        match key {
            "opponents" | "computers" => Some((0, MAX_PLAYERS - 1)),
            "remote" => Some((1, MAX_PLAYERS - 1)),
            "humans" => Some((1, MAX_PLAYERS)),
            _ => None,
        }
    }

    /// Moves count `key` by `delta` within its bounds (a stepper's − and +); a value that does
    /// not parse starts from the lower bound.
    pub fn step(&mut self, key: &str, delta: i64) {
        let Some((low, high)) = Self::bounds(key) else {
            return;
        };
        let now = self
            .get(key)
            .trim()
            .parse::<i64>()
            .unwrap_or(i64::from(low));
        let next = (now + delta).clamp(i64::from(low), i64::from(high));
        self.set(key, next.to_string());
    }

    /// A whole number in `low..=high`, or the sentence that says what is wrong.
    fn number(&self, key: &str, label: &str, low: u32, high: u32) -> Result<u32, String> {
        self.get(key)
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|n| (low..=high).contains(n))
            .ok_or_else(|| format!("{label}: a whole number from {low} to {high}"))
    }

    fn port(&self) -> Result<u16, String> {
        self.get("port")
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 0)
            .ok_or_else(|| "Port: a whole number from 1 to 65535".into())
    }

    fn url(&self) -> Result<String, String> {
        let url = self.get("url").trim();
        let host = url
            .strip_prefix("http://")
            .or_else(|| url.strip_prefix("https://"))
            .unwrap_or("");
        if host.is_empty() || host.starts_with('/') || url.contains(char::is_whitespace) {
            Err("Server address: it must start with http:// or https://".into())
        } else {
            Ok(url.into())
        }
    }

    /// The faction list for `players` players when the person chose a race: that race first,
    /// the others from the default mix (`mix`, longer than any match).
    fn factions(&self, players: u32, mix: &[String]) -> Option<String> {
        let race = self.get("race");
        if race.is_empty() {
            return None;
        }
        let mut others: Vec<&String> = mix.iter().collect();
        if let Some(at) = others.iter().position(|key| key.as_str() == race) {
            others.remove(at);
        }
        let rest = (players as usize).saturating_sub(1);
        let list: Vec<&str> = std::iter::once(race)
            .chain(
                others
                    .iter()
                    .cycle()
                    .take(if others.is_empty() { 0 } else { rest })
                    .map(|key| key.as_str()),
            )
            .collect();
        (list.len() == players as usize).then(|| list.join(","))
    }

    /// The team of each seat (task 195), as the command line spells it, for a match of
    /// `players`: seats beyond the match are left out; `None` when nobody has a team.
    pub fn teams(&self, players: u32) -> Result<Option<String>, String> {
        let mut teams =
            rom_match::parse_teams(self.get("teams")).map_err(|error| format!("Teams: {error}"))?;
        teams.truncate(players as usize);
        let text = rom_match::teams_text(&teams);
        Ok((!text.is_empty()).then_some(text))
    }

    /// The team of seat `seat` (from 0) the form holds: 0 for none.
    pub fn seat_team(&self, seat: usize) -> u32 {
        rom_match::parse_teams(self.get("teams"))
            .ok()
            .and_then(|teams| teams.get(seat).copied())
            .unwrap_or(0)
    }

    /// Puts seat `seat` (from 0) in team `team` (0 for none), keeping the other seats' teams.
    pub fn set_seat_team(&mut self, seat: usize, team: u32) {
        let mut teams = rom_match::parse_teams(self.get("teams")).unwrap_or_default();
        if teams.len() <= seat {
            teams.resize(seat + 1, 0);
        }
        teams[seat] = team;
        self.set("teams", rom_match::teams_text(&teams));
    }

    /// `profile:difficulty` for each of `count` computer seats; `none` when there are none.
    fn computers(&self, count: u32) -> String {
        if count == 0 {
            return "none".into();
        }
        let (profile, default) = crate::computer::DEFAULT_SPEC;
        let difficulty = match self.get("difficulty") {
            "" => default,
            chosen => chosen,
        };
        vec![format!("{profile}:{difficulty}"); count as usize].join(",")
    }

    /// The advanced form this mode's fields stand for. `mix` is the rules' default race mix and
    /// `random_seed` replaces a blank seed. Fails with a sentence naming the first bad field.
    pub fn form(&self, mode: Mode, mix: &[String], random_seed: u64) -> Result<Form, String> {
        let mut form = Form::default();
        if mode == Mode::Join {
            form.set("connect", self.url()?);
            let key = self.get("key").trim();
            if key.is_empty() {
                // An open or password server (task 263) takes a name by its rules.
                open_name(self.get("name"))?;
            } else {
                form.set("key", key);
            }
            self.name_into(&mut form)?;
            return Ok(form);
        }
        // The match: Play, Host and Run a server start universe matches.
        form.set("universe", "true");
        form.set("style", self.get("style"));
        let seed = self.get("seed").trim();
        if seed.is_empty() {
            form.set("seed", random_seed.to_string());
        } else {
            seed.parse::<u64>()
                .map_err(|_| "Seed: a whole number, or blank for a random one".to_string())?;
            form.set("seed", seed);
        }
        form.set("speed", self.get("speed").trim());
        let (people, computers) = match mode {
            Mode::Play => (
                1,
                self.number("opponents", "Opponents", 0, MAX_PLAYERS - 1)?,
            ),
            Mode::Host => {
                let remote = self.number("remote", "Remote players", 1, MAX_PLAYERS - 1)?;
                (
                    1 + remote,
                    self.number("opponents", "Opponents", 0, MAX_PLAYERS - 1)?,
                )
            }
            _ => (
                self.number("humans", "Human seats", 1, MAX_PLAYERS)?,
                self.number("computers", "Computer seats", 0, MAX_PLAYERS - 1)?,
            ),
        };
        // Watching: player one is a computer too.
        let watch = mode == Mode::Play && self.get("watch") == "true";
        let computers = computers + u32::from(watch);
        let players = people + computers - u32::from(watch);
        if players > MAX_PLAYERS {
            return Err(format!(
                "A match has at most {MAX_PLAYERS} players; this one has {players}"
            ));
        }
        form.set("players", players.to_string());
        let placement = self.get("placement").trim();
        if !placement.is_empty() {
            form.set("start-placement", placement);
        }
        match self.get("city_area") {
            "on" => {}
            "off" => form.set("city-area", "off"),
            _ => return Err("City area: on or off".into()),
        }
        match self.get("elimination") {
            "conquest" => {}
            rule @ ("capital" | "sudden_death") => form.set("elimination", rule),
            _ => return Err("Elimination: conquest, capital hold or sudden death".into()),
        }
        match self.get("cooperative_building") {
            "on" => form.set("cooperative-building", "on"),
            "off" => {}
            _ => return Err("Cooperative building: on or off".into()),
        }
        match self.get("team_switching") {
            "on" => {}
            "off" => form.set("team-switching", "off"),
            _ => return Err("Team switching: on or off".into()),
        }
        if let Some(teams) = self.teams(players)? {
            form.set("teams", teams);
        }
        match self.get("gather_rate").trim() {
            "100" => {}
            pct if rom_sim::EconomyPace::parse_gather_rate(pct).is_some() => {
                form.set("gather-rate", pct)
            }
            _ => {
                return Err(format!(
                    "Gathering rate: {} %",
                    rom_sim::EconomyPace::gather_rate_choices()
                ));
            }
        }
        match self.get("research_speed").trim() {
            "100" => {}
            pct if rom_sim::EconomyPace::parse_research_speed(pct).is_some() => {
                form.set("research-speed", pct)
            }
            _ => {
                return Err(format!(
                    "Research speed: {} %",
                    rom_sim::EconomyPace::research_speed_choices()
                ));
            }
        }
        let curfew = self.get("curfew").trim();
        if !curfew.is_empty() {
            // The editor's rows (task 186): a bad row is named with its reason.
            let roster =
                super::curfew::check(curfew).map_err(|error| format!("Curfew: {error}"))?;
            form.set("curfew", roster.text());
        }
        form.set("ai", self.computers(computers));
        if watch {
            form.set("watch", "true");
        }
        let age = self.get("age").trim();
        if !age.is_empty() {
            form.set("age", age);
        }
        let script = self.get("script").trim();
        if !script.is_empty() {
            form.set("script", script);
        }
        if mode != Mode::Serve
            && let Some(list) = self.factions(players, mix)
        {
            form.set("factions", list);
        }
        match mode {
            Mode::Play => {}
            Mode::Host => {
                form.set("host", self.port()?.to_string());
                form.set("remote-players", (people - 1).to_string());
                form.set("bind", "0.0.0.0");
                form.set("on-disconnect", self.get("drop"));
                self.network_times_into(&mut form)?;
            }
            _ => {
                form.set("serve", "true");
                form.set("host", self.port()?.to_string());
                let bind = self.get("bind").trim();
                if bind.is_empty() || bind.contains(char::is_whitespace) {
                    return Err("Listen address: for example 127.0.0.1 or 0.0.0.0".into());
                }
                form.set("bind", bind);
                form.set("remote-players", people.to_string());
                form.set("on-disconnect", self.get("drop"));
                self.network_times_into(&mut form)?;
            }
        }
        Ok(form)
    }

    /// A hosted or served match's wait for a dropped person and its autosave interval, and
    /// whether it is a drop-in match (task 238) or an open world (task 260).
    fn network_times_into(&self, form: &mut Form) -> Result<(), String> {
        match self.get("drop_in") {
            "on" => form.set("drop-in", "true"),
            "open" => {
                form.set("drop-in", "true");
                form.set("open-world", "true");
            }
            "off" => {}
            _ => return Err("Joining: lobby, drop-in or open world".into()),
        }
        match self.get("admission") {
            "" => {}
            mode @ ("key" | "open" | "password") => form.set("admission", mode),
            _ => return Err("Admission: keys, open or password".into()),
        }
        form.set(
            "wait-seconds",
            self.number("wait", "Wait for a dropped player", 1, 86_400)?
                .to_string(),
        );
        form.set(
            "autosave-minutes",
            self.number("autosave", "Autosave minutes", 0, 1440)?
                .to_string(),
        );
        Ok(())
    }

    fn name_into(&self, form: &mut Form) -> Result<(), String> {
        let name = self.get("name").trim();
        if name.chars().count() > 32 {
            return Err("Your name: at most 32 characters".into());
        }
        if !name.is_empty() {
            form.set("name", name);
        }
        Ok(())
    }

    /// The form that takes the seat a server remembered for this address (`token`).
    pub fn rejoin_form(&self, token: &str) -> Result<Form, String> {
        let mut form = Form::default();
        form.set("connect", self.url()?);
        form.set("token", token);
        self.name_into(&mut form)?;
        Ok(form)
    }

    /// The options a Start press runs with, or the first thing wrong with the fields.
    #[cfg(test)]
    pub fn options(
        &self,
        mode: Mode,
        mix: &[String],
        random_seed: u64,
    ) -> Result<args::Options, String> {
        self.form(mode, mix, random_seed)?.validate()
    }
}

/// The name rules of an open or password server (task 263), checked before joining: 1 to 24
/// printable characters, not one kept for the server. The server also refuses a name another
/// player has.
pub(super) fn open_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    let count = name.chars().count();
    if count == 0 || count > 24 || name.chars().any(char::is_control) {
        return Err("Your name: 1 to 24 characters, needed to join without a key".into());
    }
    if ["server", "admin", "host"].contains(&name.to_lowercase().as_str()) {
        return Err(format!("Your name: \"{name}\" is kept for the server"));
    }
    Ok(())
}

/// The admission choices the Host and Run a server forms offer (task 263): value, label and the
/// sentence shown under it.
pub(super) fn admission_choices() -> [(&'static str, &'static str, &'static str); 4] {
    [
        (
            "",
            "Default",
            "Keys for an ordinary match; open for an open world.",
        ),
        (
            "key",
            "Keys",
            "Only people with a key you hand out come in.",
        ),
        (
            "open",
            "Open",
            "Anyone may take a free slot; the server is listed where public servers are.",
        ),
        (
            "password",
            "Password",
            "Like open, with a password you tell your players.",
        ),
    ]
}

/// The disconnect choices the forms offer: command-line value, a short label for the choice
/// and the sentence shown under it.
pub(super) fn drop_choices() -> [(&'static str, &'static str, &'static str); 3] {
    use args::DisconnectPolicy::*;
    [
        (
            PauseThenComputer.name(),
            "Pause, then computer",
            "The match pauses for them, then a computer plays their side.",
        ),
        (
            Idle.name(),
            "Units stand idle",
            "The match goes on; their units stand idle until they return.",
        ),
        (
            Computer.name(),
            "Computer at once",
            "A computer plays their side at once.",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::Options;

    fn parse(list: &[&str]) -> Options {
        args::parse(list.iter().map(|s| (*s).to_owned())).unwrap()
    }

    fn mix() -> Vec<String> {
        ["a", "b", "c", "d", "e", "f", "g", "h"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    }

    #[test]
    fn defaults_match_the_table_and_port() {
        assert_eq!(Simple::default().get("port"), "7400");
        assert_eq!(Simple::default().get("opponents"), "3");
        assert_eq!(Simple::default().get("difficulty"), "easiest");
    }

    #[test]
    fn play_gives_the_command_line_options() {
        let simple = Simple::default();
        let options = simple.options(Mode::Play, &mix(), 77).unwrap();
        // Owner, task 183: the computers play at easiest unless chosen.
        let ai = "balanced:easiest,balanced:easiest,balanced:easiest";
        assert_eq!(
            options,
            parse(&[
                "--universe",
                "--style",
                "map.many_worlds",
                "--seed",
                "77",
                "--players",
                "4",
                "--ai",
                ai,
            ])
        );
        let mut chosen = Simple::default();
        chosen.set("race", "c");
        chosen.set("opponents", "2");
        chosen.set("difficulty", "tough");
        chosen.set("style", "map.solar");
        chosen.set("seed", "12");
        chosen.set("speed", "200");
        assert_eq!(
            chosen.options(Mode::Play, &mix(), 77).unwrap(),
            parse(&[
                "--universe",
                "--style",
                "map.solar",
                "--seed",
                "12",
                "--factions",
                "c,a,b",
                "--ai",
                "balanced:tough,balanced:tough",
                "--speed",
                "200",
            ])
        );
        chosen.set("opponents", "0");
        let alone = chosen.options(Mode::Play, &mix(), 1).unwrap();
        assert_eq!((alone.players, alone.no_ai), (1, true));
    }

    #[test]
    fn host_adds_the_network_options() {
        let mut simple = Simple::default();
        simple.set("remote", "2");
        simple.set("opponents", "1");
        simple.set("port", "7401");
        simple.set("drop", "idle");
        simple.set("seed", "5");
        assert_eq!(
            simple.options(Mode::Host, &mix(), 1).unwrap(),
            parse(&[
                "--universe",
                "--style",
                "map.many_worlds",
                "--seed",
                "5",
                "--players",
                "4",
                "--ai",
                "balanced:easiest",
                "--host",
                "7401",
                "--remote-players",
                "2",
                "--bind",
                "0.0.0.0",
                "--on-disconnect",
                "idle",
            ])
        );
        // One here, 63 away and one computer: 65 players, one more than a match may have.
        simple.set("remote", "63");
        assert!(simple.options(Mode::Host, &mix(), 1).is_err());
        // Task 183: the wait for a dropped person and the autosave reach a hosted match.
        simple.set("remote", "1");
        simple.set("wait", "300");
        simple.set("autosave", "10");
        let host = simple.options(Mode::Host, &mix(), 1).unwrap();
        assert_eq!((host.wait_seconds, host.autosave_minutes), (300, 10));
    }

    #[test]
    fn join_and_rejoin() {
        let mut simple = Simple::default();
        assert!(simple.options(Mode::Join, &mix(), 1).is_err());
        simple.set("url", "https://play.example.org/ascension/");
        // Task 263: no key joins an open server, with a name by its rules.
        assert!(
            simple.options(Mode::Join, &mix(), 1).is_err(),
            "no name yet"
        );
        for bad in ["Admin", "host", &"x".repeat(25)] {
            simple.set("name", bad);
            assert!(simple.options(Mode::Join, &mix(), 1).is_err(), "{bad}");
        }
        simple.set("name", "Bo");
        assert_eq!(
            simple.options(Mode::Join, &mix(), 1).unwrap(),
            parse(&[
                "--connect",
                "https://play.example.org/ascension/",
                "--name",
                "Bo"
            ])
        );
        simple.set("key", " k-1 ");
        simple.set("name", "Ana");
        assert_eq!(
            simple.options(Mode::Join, &mix(), 1).unwrap(),
            parse(&[
                "--connect",
                "https://play.example.org/ascension/",
                "--key",
                "k-1",
                "--name",
                "Ana",
            ])
        );
        assert_eq!(
            simple.rejoin_form("tok").unwrap().validate().unwrap(),
            parse(&[
                "--connect",
                "https://play.example.org/ascension/",
                "--token",
                "tok",
                "--name",
                "Ana",
            ])
        );
    }

    #[test]
    fn serve_gives_the_server_options() {
        let mut simple = Simple::default();
        simple.set("bind", "0.0.0.0");
        simple.set("port", "7402");
        simple.set("humans", "3");
        simple.set("computers", "2");
        simple.set("difficulty", "easy");
        simple.set("autosave", "10");
        simple.set("seed", "9");
        simple.set("race", "c");
        assert_eq!(
            simple.options(Mode::Serve, &mix(), 1).unwrap(),
            parse(&[
                "--universe",
                "--style",
                "map.many_worlds",
                "--seed",
                "9",
                "--players",
                "5",
                "--ai",
                "balanced:easy,balanced:easy",
                "--serve",
                "--host",
                "7402",
                "--bind",
                "0.0.0.0",
                "--remote-players",
                "3",
                "--autosave-minutes",
                "10",
            ])
        );
    }

    #[test]
    fn invalid_fields_are_refused() {
        let bad = |mode: Mode, key: &str, value: &str| {
            let mut simple = Simple::default();
            simple.set("url", "http://127.0.0.1:7400/");
            simple.set("key", "k");
            simple.set(key, value);
            simple.options(mode, &mix(), 1).is_err()
        };
        for url in ["ftp://x", "play.example.org", "http://", "https:///x", ""] {
            assert!(bad(Mode::Join, "url", url), "{url}");
        }
        assert!(bad(Mode::Join, "name", &"y".repeat(33)));
        assert!(bad(Mode::Host, "admission", "free"));
        for port in ["0", "65536", "abc", ""] {
            assert!(bad(Mode::Host, "port", port), "{port}");
            assert!(bad(Mode::Serve, "port", port), "{port}");
        }
        assert!(bad(Mode::Play, "opponents", "64"));
        assert!(bad(Mode::Play, "seed", "-1"));
        assert!(bad(Mode::Play, "speed", "0"));
        assert!(bad(Mode::Serve, "bind", ""));
        assert!(bad(Mode::Serve, "humans", "0"));
        assert!(bad(Mode::Serve, "autosave", "x"));
        for wait in ["0", "86401", "x", ""] {
            assert!(bad(Mode::Host, "wait", wait), "{wait}");
            assert!(bad(Mode::Serve, "wait", wait), "{wait}");
        }
    }

    #[test]
    fn advanced_gets_the_same_options() {
        let mut simple = Simple::default();
        simple.set("humans", "2");
        simple.set("seed", "3");
        for mode in Mode::ALL {
            simple.set("url", "http://127.0.0.1:7400/");
            simple.set("key", "k");
            let form = simple.form(mode, &mix(), 1).unwrap();
            let again = args::parse(form.arguments()).unwrap();
            assert_eq!(again, simple.options(mode, &mix(), 1).unwrap(), "{mode:?}");
        }
    }

    #[test]
    fn steppers_stay_in_bounds() {
        let mut simple = Simple::default();
        for _ in 0..70 {
            simple.step("opponents", 1);
        }
        assert_eq!(simple.get("opponents"), "63");
        for _ in 0..70 {
            simple.step("opponents", -1);
        }
        assert_eq!(simple.get("opponents"), "0");
        simple.step("remote", -5);
        assert_eq!(simple.get("remote"), "1");
        simple.step("humans", 100);
        assert_eq!(simple.get("humans"), "64");
        simple.set("computers", "junk");
        simple.step("computers", 1);
        assert_eq!(simple.get("computers"), "1");
        // Not a count: nothing changes.
        simple.step("port", 1);
        assert_eq!(simple.get("port"), "7400");
        // Every count the steppers reach is one the forms accept.
        let mut play = Simple::default();
        play.step("opponents", 99);
        assert_eq!(
            play.options(Mode::Play, &mix(), 1).unwrap().players,
            MAX_PLAYERS
        );
        let mut serve = Simple::default();
        serve.set("computers", "0");
        serve.step("humans", 99);
        assert_eq!(
            serve
                .options(Mode::Serve, &mix(), 1)
                .unwrap()
                .remote_players,
            MAX_PLAYERS
        );
    }

    #[test]
    fn segmented_choices_reach_the_options() {
        for (key, _, _) in drop_choices() {
            let mut simple = Simple::default();
            simple.set("drop", key);
            simple.set("difficulty", "easy");
            simple.set("placement", "together");
            let options = simple.options(Mode::Host, &mix(), 1).unwrap();
            assert_eq!(options.on_disconnect.name(), key);
            assert_eq!(options.ai[0].to_string(), "balanced:easy");
            assert_eq!(
                options,
                parse(&[
                    "--universe",
                    "--style",
                    "map.many_worlds",
                    "--seed",
                    "1",
                    "--players",
                    "5",
                    "--start-placement",
                    "together",
                    "--ai",
                    "balanced:easy,balanced:easy,balanced:easy",
                    "--host",
                    "7400",
                    "--remote-players",
                    "1",
                    "--bind",
                    "0.0.0.0",
                    "--on-disconnect",
                    key,
                ])
            );
        }
        // A blank placement leaves the rules' default.
        let options = Simple::default().options(Mode::Play, &mix(), 1).unwrap();
        assert_eq!(options.start_placement, None);
        // Task 158: the city area is on unless the form turns it off, in every mode that
        // starts a match.
        assert_eq!(options.city_area, rom_sim::CityArea::LimitsBuilding);
        for mode in [Mode::Play, Mode::Host, Mode::Serve] {
            let mut simple = Simple::default();
            simple.set("city_area", "off");
            let options = simple.options(mode, &mix(), 1).unwrap();
            assert_eq!(options.city_area, rom_sim::CityArea::Free, "{mode:?}");
        }
        // Task 221: conquest unless the form picks capital hold or sudden death.
        assert_eq!(options.elimination, rom_sim::Elimination::Conquest);
        for (rule, expected) in [
            ("capital", rom_sim::Elimination::Capital),
            ("sudden_death", rom_sim::Elimination::SuddenDeath),
        ] {
            for mode in [Mode::Play, Mode::Host, Mode::Serve] {
                let mut simple = Simple::default();
                simple.set("elimination", rule);
                let options = simple.options(mode, &mix(), 1).unwrap();
                assert_eq!(options.elimination, expected, "{mode:?}");
            }
        }
        // Task 192: cooperative building is off unless the form turns it on, in every edition.
        assert!(!options.cooperative_building);
        for mode in [Mode::Play, Mode::Host, Mode::Serve] {
            let mut simple = Simple::default();
            simple.set("cooperative_building", "on");
            let options = simple.options(mode, &mix(), 1).unwrap();
            assert!(options.cooperative_building, "{mode:?}");
        }
        // Task 196: team switching is on unless the form turns it off, in every mode.
        assert!(options.team_switching);
        for mode in [Mode::Play, Mode::Host, Mode::Serve] {
            let mut simple = Simple::default();
            simple.set("team_switching", "off");
            let options = simple.options(mode, &mix(), 1).unwrap();
            assert!(!options.team_switching, "{mode:?}");
        }
        // Task 195: no teams unless chosen; a seat's team reaches the match, seats beyond the
        // match are left out, and a bad list is named.
        assert!(options.teams.is_empty());
        for mode in [Mode::Play, Mode::Host, Mode::Serve] {
            let mut simple = Simple::default();
            simple.set("computers", "2");
            simple.set_seat_team(0, 1);
            simple.set_seat_team(2, 1);
            simple.set_seat_team(9, 3);
            assert_eq!(simple.get("teams"), "1,-,1,-,-,-,-,-,-,3");
            assert_eq!((simple.seat_team(2), simple.seat_team(1)), (1, 0));
            let options = simple.options(mode, &mix(), 1).unwrap();
            assert_eq!(options.teams, [1, 0, 1], "{mode:?}");
            simple.set("teams", "1,7");
            assert!(
                simple
                    .options(mode, &mix(), 1)
                    .unwrap_err()
                    .starts_with("Teams")
            );
        }
        // Task 159: the economy pace is 100 % unless the form slows it, in every such mode.
        assert_eq!(
            Simple::default()
                .options(Mode::Play, &mix(), 1)
                .unwrap()
                .pace,
            rom_sim::EconomyPace::default()
        );
        for mode in [Mode::Play, Mode::Host, Mode::Serve] {
            let mut simple = Simple::default();
            simple.set("gather_rate", "5");
            simple.set("research_speed", "10");
            let options = simple.options(mode, &mix(), 1).unwrap();
            assert_eq!(
                options.pace,
                rom_sim::EconomyPace {
                    gather_rate: 5,
                    research_time: 1000
                },
                "{mode:?}"
            );
            simple.set("gather_rate", "7");
            assert!(simple.options(mode, &mix(), 1).is_err(), "{mode:?}");
            // Task 183: 1 % gathering.
            simple.set("gather_rate", "1");
            assert_eq!(
                simple.options(mode, &mix(), 1).unwrap().pace.gather_rate,
                1,
                "{mode:?}"
            );
            // Task 166: the research speed, faster and slower, stands for a research time.
            simple.set("gather_rate", "100");
            for (speed, time) in [(1000, 10), (500, 20), (200, 50), (20, 500), (1, 10_000)] {
                simple.set("research_speed", speed.to_string());
                let options = simple.options(mode, &mix(), 1).unwrap();
                assert_eq!(options.pace.research_time, time, "{mode:?}");
            }
            simple.set("research_speed", "400");
            assert!(simple.options(mode, &mix(), 1).is_err(), "{mode:?}");
        }
    }

    #[test]
    fn the_speed_choice_reaches_the_launch_arguments() {
        // Task 186: every speed the simple forms offer, in Play, Host and Run a server.
        for mode in [Mode::Play, Mode::Host, Mode::Serve] {
            for speed in SPEEDS {
                let mut simple = Simple::default();
                simple.set("speed", speed.to_string());
                let form = simple.form(mode, &mix(), 1).unwrap();
                let arguments = form.arguments();
                let given = arguments
                    .iter()
                    .position(|a| a == "--speed")
                    .map(|at| arguments[at + 1].as_str());
                // 100 is the command line's default and is left off it.
                let expected = (speed != 100).then(|| speed.to_string());
                assert_eq!(given, expected.as_deref(), "{mode:?} {speed}");
                let options = simple.options(mode, &mix(), 1).unwrap();
                assert_eq!(options.speed_pct, speed, "{mode:?}");
                assert_eq!(args::parse(arguments).unwrap(), options, "{mode:?}");
            }
        }
    }

    #[test]
    fn the_curfew_rows_reach_the_launch_arguments() {
        let text = "mon 08:00-10:00; mon 20:00-23:00; sat,sun 22:00-07:00";
        for mode in [Mode::Play, Mode::Host, Mode::Serve] {
            let mut simple = Simple::default();
            simple.set("curfew", text);
            let options = simple.options(mode, &mix(), 1).unwrap();
            assert_eq!(options.curfew.text(), text, "{mode:?}");
            // A row that cannot be valid keeps the final button off, with its reason.
            simple.set("curfew", "mon 08:00-10:00; 20:00-23:00");
            assert_eq!(
                simple.options(mode, &mix(), 1).unwrap_err(),
                "Curfew: in row 2, choose at least one day",
                "{mode:?}"
            );
            simple.set("curfew", "daily 00:00-24:00");
            assert!(
                simple
                    .options(mode, &mix(), 1)
                    .unwrap_err()
                    .starts_with("Curfew: it covers the whole week"),
                "{mode:?}"
            );
        }
    }

    #[test]
    fn remembered_values_come_back() {
        let mut simple = Simple::default();
        simple.set("seed", "31");
        simple.set("url", "http://x/");
        let json: Value = serde_json::to_value(simple.values()).unwrap();
        assert_eq!(Simple::from_json(&json), simple);
        let partial = serde_json::json!({"seed": "4", "future": "x", "port": 3});
        let loaded = Simple::from_json(&partial);
        assert_eq!((loaded.get("seed"), loaded.get("port")), ("4", "7400"));
    }
}
