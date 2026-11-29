// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Match presets (task 112): a name, a line, an icon, a picture and the Play form's fields they
//! set. The bundled presets are `app/assets/launcher/presets.json`; the person's own are kept in
//! the launcher's settings; both export to and import from a file in the same format:
//!
//! ```json
//! { "format": "rise-of-man presets 1",
//!   "presets": [ { "name": "Classic", "line": "…", "icon": "tab_political",
//!                  "picture": "tiles/classic",
//!                  "fields": { "style": "map.many_worlds", "opponents": "3" } } ] }
//! ```
//!
//! `fields` are the forms' match fields ([`MATCH_FIELDS`] of `simple::FIELDS`: style,
//! opponents, difficulty, placement, city_area, gather_rate, research_speed, seed, speed, age,
//! script, watch, and for a hosted or served match remote, humans, computers, drop, wait and
//! autosave); `script` names a bundled script or a file. `icon`, `picture` and `mode` are
//! optional: `mode` is the form the preset starts, `play` (the default), `host` (you play,
//! others join; task 183's slow games) or `serve`.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};

use super::scripts;
use super::simple::{FIELDS, Mode, Simple};

/// The format line every presets file starts with.
pub(super) const FORMAT: &str = "rise-of-man presets 1";

/// The fields a preset may set: the match, never the person's race, name or server.
pub(super) const MATCH_FIELDS: [&str; 18] = [
    "style",
    "opponents",
    "difficulty",
    "placement",
    "city_area",
    "gather_rate",
    "research_speed",
    "seed",
    "speed",
    "age",
    "script",
    "watch",
    // A hosted or served match's seats and network (task 183).
    "remote",
    "humans",
    "computers",
    "drop",
    "wait",
    "autosave",
];

/// One preset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Preset {
    pub name: String,
    pub line: String,
    pub icon: String,
    pub picture: String,
    /// The form the preset starts: Play, Host a game or Run a server (never Join).
    pub mode: Mode,
    pub fields: BTreeMap<String, String>,
}

/// A preset's `mode` in a file: blank or absent is Play.
fn mode_key(mode: Mode) -> &'static str {
    match mode {
        Mode::Play | Mode::Join => "",
        Mode::Host => "host",
        Mode::Serve => "serve",
    }
}

/// The presets that come with the game.
pub(super) fn bundled() -> Vec<Preset> {
    parse(include_str!("../../../../assets/launcher/presets.json")).unwrap_or_default()
}

/// Reads a presets file; refuses another format or a field the Play form does not have.
pub(super) fn parse(text: &str) -> Result<Vec<Preset>, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if value["format"].as_str() != Some(FORMAT) {
        return Err(format!(
            "not a presets file (the format line is \"{FORMAT}\")"
        ));
    }
    let list = value["presets"]
        .as_array()
        .ok_or("the file has no \"presets\" list")?;
    list.iter().map(from_json).collect()
}

fn from_json(value: &Value) -> Result<Preset, String> {
    let text = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
    let name = text("name");
    if name.trim().is_empty() {
        return Err("a preset has no name".into());
    }
    let mut fields = BTreeMap::new();
    for (key, field) in value["fields"].as_object().into_iter().flatten() {
        if !MATCH_FIELDS.contains(&key.as_str()) {
            return Err(format!("{name}: \"{key}\" is not a field a preset sets"));
        }
        let field = field
            .as_str()
            .ok_or_else(|| format!("{name}: \"{key}\" must be text"))?;
        fields.insert(key.clone(), field.to_owned());
    }
    let mode = match text("mode").as_str() {
        "" | "play" => Mode::Play,
        "host" => Mode::Host,
        "serve" => Mode::Serve,
        other => return Err(format!("{name}: \"{other}\" is not play, host or serve")),
    };
    Ok(Preset {
        name,
        line: text("line"),
        icon: text("icon"),
        picture: text("picture"),
        mode,
        fields,
    })
}

/// Writes presets in the file format.
pub(super) fn to_json(presets: &[Preset]) -> String {
    let list: Vec<Value> = presets.iter().map(Preset::json).collect();
    serde_json::to_string_pretty(&json!({ "format": FORMAT, "presets": list })).unwrap_or_default()
}

impl Preset {
    /// The preset as one entry of a file (or the settings).
    pub fn json(&self) -> Value {
        let mut value = json!({
            "name": self.name,
            "line": self.line,
            "icon": self.icon,
            "picture": self.picture,
            "fields": self.fields,
        });
        if self.mode != Mode::Play {
            value["mode"] = json!(mode_key(self.mode));
        }
        value
    }

    /// Reads one entry as [`Preset::json`] writes it.
    pub fn from_value(value: &Value) -> Option<Self> {
        from_json(value).ok()
    }

    /// A preset of the Play form's current match fields.
    pub fn of(simple: &Simple, name: &str, line: &str) -> Self {
        Self {
            name: name.to_owned(),
            line: line.to_owned(),
            icon: String::new(),
            picture: String::new(),
            mode: Mode::Play,
            fields: MATCH_FIELDS
                .iter()
                .filter(|key| {
                    let default = FIELDS.iter().find(|(k, _)| k == *key).map(|(_, v)| *v);
                    Some(simple.get(key)) != default
                })
                .map(|key| ((*key).to_owned(), simple.get(key).to_owned()))
                .collect(),
        }
    }

    /// The Play form's fields with this preset applied: the match fields start from their
    /// defaults, the person's own (race, name, server) stay. A bundled script's name becomes
    /// its file beside the settings at `settings`.
    pub fn apply(&self, base: &Simple, settings: &Path) -> Simple {
        let mut simple = base.clone();
        let defaults = Simple::default();
        for key in MATCH_FIELDS {
            simple.set(key, defaults.get(key));
        }
        for (key, value) in &self.fields {
            let value = if key == "script" && scripts::BUNDLED.iter().any(|(name, _)| name == value)
            {
                scripts::path(settings, value)
                    .to_string_lossy()
                    .into_owned()
            } else {
                value.clone()
            };
            simple.set(key, value);
        }
        simple
    }
}

#[cfg(test)]
mod tests {
    use super::super::simple::Mode;
    use super::*;
    use crate::args;

    fn mix() -> Vec<String> {
        ["a", "b", "c", "d", "e", "f", "g", "h"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    }

    fn parse_args(list: &[&str]) -> args::Options {
        args::parse(list.iter().map(|s| (*s).to_owned())).unwrap()
    }

    #[test]
    fn bundled_presets_give_their_command_lines() {
        let settings = Path::new("/cfg/rise-of-man/launcher.json");
        let presets = bundled();
        assert!(presets.len() >= 7);
        let line = |name: &str| {
            let preset = presets.iter().find(|p| p.name == name).unwrap();
            preset
                .apply(&Simple::default(), settings)
                .options(Mode::Play, &mix(), 9)
                .unwrap()
        };
        let base = ["--universe", "--seed", "9"];
        let with = |extra: &[&str]| {
            let mut all: Vec<&str> = base.to_vec();
            all.extend_from_slice(extra);
            parse_args(&all)
        };
        assert_eq!(
            line("Quick match"),
            with(&[
                "--style",
                "map.one_world",
                "--players",
                "2",
                "--ai",
                "balanced:easiest"
            ])
        );
        assert_eq!(
            line("Classic"),
            with(&[
                "--style",
                "map.many_worlds",
                "--players",
                "4",
                "--ai",
                "balanced:easiest,balanced:easiest,balanced:easiest"
            ])
        );
        assert_eq!(line("Galactic war").players, 8);
        assert_eq!(line("Galactic war").ai[6].to_string(), "balanced:easiest");
        assert_eq!(
            line("Start in space"),
            with(&[
                "--style",
                "map.many_worlds",
                "--players",
                "4",
                "--ai",
                "balanced:easiest,balanced:easiest,balanced:easiest",
                "--age",
                "10",
                "--script",
                "/cfg/rise-of-man/scripts/rich-start-10-starfaring.txt",
            ])
        );
        assert_eq!(
            line("Sandbox"),
            with(&[
                "--style",
                "map.many_worlds",
                "--players",
                "1",
                "--ai",
                "none",
                "--age",
                "14",
                "--script",
                "/cfg/rise-of-man/scripts/rich-start-14-federation.txt",
            ])
        );
        assert_eq!(
            line("Peaceful build"),
            with(&[
                "--style",
                "map.many_worlds",
                "--players",
                "1",
                "--ai",
                "none"
            ])
        );
        assert_eq!(
            line("Big battle").script.as_deref(),
            Some(Path::new("/cfg/rise-of-man/scripts/big-battle.txt"))
        );
        let watch = line("Watch the computers");
        assert_eq!(
            watch,
            with(&[
                "--style",
                "map.one_world",
                "--players",
                "4",
                "--watch",
                "--ai",
                "balanced:easiest,balanced:easiest,balanced:easiest,balanced:easiest",
                "--speed",
                "200",
            ])
        );
        // Every named icon and picture exists, every named script is bundled.
        let chrome = crate::style::chrome();
        for preset in &presets {
            assert!(chrome.picture(&preset.picture).is_some(), "{}", preset.name);
            assert!(crate::style::has_icon(&preset.icon), "{}", preset.name);
        }
        // Owner, task 183: every bundled preset's computers play at easiest.
        for preset in &presets {
            let applied = preset.apply(&Simple::default(), settings);
            let options = applied.options(preset.mode, &mix(), 9).unwrap();
            assert!(
                options
                    .ai
                    .iter()
                    .all(|spec| spec.to_string() == "balanced:easiest"),
                "{}: {:?}",
                preset.name,
                options.ai
            );
        }
    }

    /// Task 183: the slow games host two people and two balanced computers at easiest in the
    /// first age at game speed 100, pause for a dropped person 300 s before a computer takes
    /// over, autosave every 5 minutes, and say their length in the name and the line.
    #[test]
    fn the_slow_game_presets_host_at_their_pace() {
        let settings = Path::new("/cfg/rise-of-man/launcher.json");
        let presets = bundled();
        let slow = [
            ("Long evening - about 3.5 h", "50", "50"),
            ("All day - about 8 h", "25", "25"),
            ("Weekend - about 15 h", "10", "10"),
            ("Three days - about 3 days", "2", "5"),
            ("Week - about 6 days", "1", "1"),
        ];
        assert_eq!(
            presets.iter().filter(|p| p.mode == Mode::Host).count(),
            slow.len()
        );
        for (name, gather, research) in slow {
            let preset = presets.iter().find(|p| p.name == name).expect(name);
            assert_eq!(preset.mode, Mode::Host, "{name}");
            let estimate = name.split(" - ").nth(1).unwrap();
            assert!(preset.line.contains(estimate), "{name}: {}", preset.line);
            assert!(
                name.chars()
                    .all(|c| c.is_ascii_alphanumeric() || " ._'-".contains(c)),
                "{name}"
            );
            let applied = preset.apply(&Simple::default(), settings);
            assert_eq!(
                applied.options(Mode::Host, &mix(), 9).unwrap(),
                parse_args(&[
                    "--universe",
                    "--style",
                    "map.many_worlds",
                    "--seed",
                    "9",
                    "--players",
                    "4",
                    "--gather-rate",
                    gather,
                    "--research-speed",
                    research,
                    "--ai",
                    "balanced:easiest,balanced:easiest",
                    "--host",
                    "7400",
                    "--remote-players",
                    "1",
                    "--bind",
                    "0.0.0.0",
                    "--on-disconnect",
                    "pause-then-computer",
                    "--wait-seconds",
                    "300",
                    "--autosave-minutes",
                    "5",
                ]),
                "{name}"
            );
            let host = applied.options(Mode::Host, &mix(), 9).unwrap();
            assert_eq!((host.speed_pct, host.age), (100, None), "{name}");
            // Run as a server, the same seats: two people and two computers.
            let served = applied.options(Mode::Serve, &mix(), 9).unwrap();
            assert_eq!((served.players, served.remote_players), (4, 2), "{name}");
            assert_eq!(served.ai, host.ai, "{name}");
            assert_eq!(served.wait_seconds, 300, "{name}");
            assert_eq!(served.autosave_minutes, 5, "{name}");
            assert_eq!(served.pace, host.pace, "{name}");
            // The file round-trips the mode.
            let one = std::slice::from_ref(preset);
            assert_eq!(parse(&to_json(one)).unwrap(), one);
        }
        // A preset that names a form nobody starts from a tile is refused.
        assert!(
            parse(&format!(
                r#"{{"format":"{FORMAT}","presets":[{{"name":"x","mode":"join","fields":{{}}}}]}}"#
            ))
            .is_err()
        );
    }

    #[test]
    fn a_preset_keeps_the_persons_own_fields() {
        let mut mine = Simple::default();
        mine.set("race", "c");
        mine.set("opponents", "6");
        mine.set("script", "/old.txt");
        let preset = Preset {
            name: "x".into(),
            line: String::new(),
            icon: String::new(),
            picture: String::new(),
            mode: Mode::Play,
            fields: BTreeMap::from([("style".to_owned(), "map.solar".to_owned())]),
        };
        let applied = preset.apply(&mine, Path::new("/cfg/launcher.json"));
        assert_eq!(applied.get("race"), "c");
        assert_eq!(applied.get("opponents"), "3");
        assert_eq!(applied.get("script"), "");
        assert_eq!(applied.get("style"), "map.solar");
    }

    #[test]
    fn export_then_import_round_trips() {
        let mut mine = Simple::default();
        mine.set("style", "map.sector");
        mine.set("opponents", "5");
        mine.set("script", "/home/me/my script.txt");
        let own = Preset::of(&mine, "Mine", "Five in a sector");
        assert_eq!(own.fields.len(), 3);
        let mut all = bundled();
        all.push(own.clone());
        let text = to_json(&all);
        assert_eq!(parse(&text).unwrap(), all);
        let back = parse(&text).unwrap().pop().unwrap();
        let applied = back.apply(&Simple::default(), Path::new("/cfg/launcher.json"));
        assert_eq!(applied.get("script"), "/home/me/my script.txt");
        // Not a presets file, or a field no preset sets.
        assert!(parse("{}").is_err());
        assert!(
            parse(&format!(
                r#"{{"format":"{FORMAT}","presets":[{{"name":"x","fields":{{"port":"1"}}}}]}}"#
            ))
            .is_err()
        );
        assert!(
            parse(&format!(
                r#"{{"format":"{FORMAT}","presets":[{{"fields":{{}}}}]}}"#
            ))
            .is_err()
        );
    }
}
