// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! A match's options (the admin page's keys, `docs/network.md`) turned into `rom serve`
//! arguments. Every value is checked by type, range or character set here; `rom serve`
//! checks them against the rules again when it starts. No shell ever sees them: they travel
//! as an argument list. The curfew roster is the one value with spaces: it is read as the game
//! reads it and kept apart (`ASC_CURFEW`), then passed as one argument.

use serde_json::Value;

use crate::FleetError;

/// The arguments and the curfew roster of a set of options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MatchArgs {
    /// `--style map.solar --seed 7 …`: no value holds a space.
    pub args: Vec<String>,
    /// The roster as the game spells it; empty for none.
    pub curfew: String,
}

fn bad(what: &str) -> FleetError {
    FleetError::Invalid(format!("{what}: not a value the fleet accepts"))
}

/// `[a-z0-9_.]{1,64}`: a definition key or a profile name.
fn key(text: &str) -> bool {
    (1..=64).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}

fn number(options: &Value, name: &str, low: u64, high: u64) -> Result<Option<u64>, FleetError> {
    match options.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .filter(|n| (low..=high).contains(n))
            .map(Some)
            .ok_or_else(|| bad(name)),
    }
}

fn choice(options: &Value, name: &str, list: &[&str]) -> Result<Option<String>, FleetError> {
    match options.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .filter(|s| list.contains(s))
            .map(|s| Some(s.to_owned()))
            .ok_or_else(|| bad(name)),
    }
}

fn computer(value: &Value, what: &str) -> Result<String, FleetError> {
    let profile = value.get("profile").and_then(Value::as_str).unwrap_or("");
    let difficulty = value
        .get("difficulty")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !key(profile) || !key(difficulty) {
        return Err(bad(what));
    }
    Ok(format!("{profile}:{difficulty}"))
}

/// Reads a roster as the game does and spells it as the game spells it; refused when it
/// holds anything but letters, digits, spaces and `-:;,`.
pub fn check_roster(text: &str) -> Result<String, FleetError> {
    if text.len() > 2000
        || !text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | ':' | ';' | ','))
    {
        return Err(bad("curfew"));
    }
    rom_match::Roster::parse(text)
        .map(|r| r.text().to_owned())
        .map_err(|e| FleetError::Invalid(e.to_string()))
}

/// The arguments of a set of options (the admin page's keys; a key left out is the game's
/// default).
pub fn match_args(options: &Value) -> Result<MatchArgs, FleetError> {
    if !options.is_object() {
        return Err(FleetError::Invalid("options must be an object".into()));
    }
    let mut args = Vec::new();
    let mut push = |flag: &str, value: String| {
        args.push(flag.to_owned());
        args.push(value);
    };
    if let Some(style) = options.get("style").filter(|v| !v.is_null()) {
        let style = style
            .as_str()
            .filter(|s| key(s))
            .ok_or_else(|| bad("style"))?;
        push("--style", style.to_owned());
    }
    let seats = u64::from(rom_match::MAX_SEATS);
    for (name, flag, low, high) in [
        ("seed", "--seed", 0, 2_000_000_000),
        ("humans", "--humans", 1, seats),
        ("age", "--age", 0, 14),
        ("speed", "--speed", 10, 1000),
        ("wait_seconds", "--wait-seconds", 10, 3600),
        ("autosave_minutes", "--autosave-minutes", 0, 120),
        ("countdown_seconds", "--countdown-seconds", 0, 60),
        ("home_size", "--home-size", 64, 512),
        ("gather_rate", "--gather-rate", 1, 1000),
        ("research_speed", "--research-speed", 1, 1000),
        ("seat_free_after", "--seat-free-after", 1, 10_080),
    ] {
        if let Some(n) = number(options, name, low, high)? {
            push(flag, n.to_string());
        }
    }
    for (name, flag, list) in [
        (
            "start_placement",
            "--start-placement",
            &["separate", "together"][..],
        ),
        (
            "on_disconnect",
            "--on-disconnect",
            &["pause-then-computer", "idle", "computer"][..],
        ),
        ("city_area", "--city-area", &["on", "off"][..]),
    ] {
        if let Some(value) = choice(options, name, list)? {
            push(flag, value);
        }
    }
    if let Some(list) = options.get("computers").filter(|v| !v.is_null()) {
        let list = list.as_array().ok_or_else(|| bad("computers"))?;
        if list.len() >= rom_match::MAX_SEATS as usize {
            return Err(bad("computers"));
        }
        let specs = list
            .iter()
            .map(|c| computer(c, "computers"))
            .collect::<Result<Vec<_>, _>>()?;
        push(
            "--ai",
            if specs.is_empty() {
                "none".into()
            } else {
                specs.join(",")
            },
        );
    }
    if let Some(list) = options.get("factions").filter(|v| !v.is_null()) {
        let list = list.as_array().ok_or_else(|| bad("factions"))?;
        let mut names = Vec::new();
        for f in list {
            let f = f.as_str().ok_or_else(|| bad("factions"))?;
            if !f.is_empty() && !key(f) {
                return Err(bad("factions"));
            }
            names.push(f.to_owned());
        }
        while names.last().is_some_and(String::is_empty) {
            names.pop();
        }
        if names.len() > rom_match::MAX_SEATS as usize {
            return Err(bad("factions"));
        }
        if !names.is_empty() {
            push("--factions", names.join(","));
        }
    }
    if let Some(t) = options.get("takeover").filter(|v| !v.is_null()) {
        push("--takeover", computer(t, "takeover")?);
    }
    // A drop-in match (task 238): a flag without a value.
    match options.get("drop_in") {
        None | Some(Value::Null | Value::Bool(false)) => {}
        Some(Value::Bool(true)) => args.push(DROP_IN.into()),
        Some(_) => return Err(bad("drop_in")),
    }
    // An open world (task 260): a flag without a value too.
    match options.get("open_world") {
        None | Some(Value::Null | Value::Bool(false)) => {}
        Some(Value::Bool(true)) => args.push(OPEN_WORLD.into()),
        Some(_) => return Err(bad("open_world")),
    }
    // How people without a key are admitted (task 263); blank is the match's default.
    match options.get("admission") {
        None | Some(Value::Null) => {}
        Some(Value::String(text)) if text.is_empty() => {}
        Some(_) => {
            if let Some(value) = choice(options, "admission", &["key", "open", "password"])? {
                args.push("--admission".into());
                args.push(value);
            }
        }
    }
    let curfew = match options.get("curfew") {
        None | Some(Value::Null) => String::new(),
        Some(v) => check_roster(v.as_str().ok_or_else(|| bad("curfew"))?)?,
    };
    Ok(MatchArgs { args, curfew })
}

/// A flag the fleet writes without a value (task 238).
const DROP_IN: &str = "--drop-in";
/// The other flag the fleet writes without a value (task 260).
const OPEN_WORLD: &str = "--open-world";

/// Reads `ASC_MATCH_ARGS` back into a list (the values never hold spaces) and checks that it
/// is only flags the fleet writes, each with a plain value (`--drop-in` and `--open-world`
/// have none).
pub fn split_args(text: &str) -> Result<Vec<String>, FleetError> {
    const FLAGS: [&str; 18] = [
        "--style",
        "--seed",
        "--humans",
        "--age",
        "--speed",
        "--wait-seconds",
        "--autosave-minutes",
        "--countdown-seconds",
        "--home-size",
        "--gather-rate",
        "--research-speed",
        "--seat-free-after",
        "--start-placement",
        "--on-disconnect",
        "--city-area",
        "--ai",
        "--factions",
        "--admission",
    ];
    let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
    let mut rest = words.iter();
    let (mut drop_in, mut open_world) = (false, false);
    while let Some(flag) = rest.next() {
        if flag == DROP_IN && !drop_in {
            drop_in = true;
            continue;
        }
        if flag == OPEN_WORLD && !open_world {
            open_world = true;
            continue;
        }
        let Some(value) = rest.next() else {
            return Err(bad("ASC_MATCH_ARGS"));
        };
        let flag_ok = FLAGS.contains(&flag.as_str()) || flag == "--takeover";
        let value_ok = value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':' | b','))
            && !value.starts_with('-');
        if !flag_ok || !value_ok {
            return Err(bad("ASC_MATCH_ARGS"));
        }
    }
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn options_become_checked_arguments() {
        let m = match_args(&json!({
            "style": "map.solar",
            "seed": 9,
            "humans": 2,
            "computers": [{"profile": "balanced", "difficulty": "easiest"}],
            "factions": ["", "nation.romans", ""],
            "on_disconnect": "idle",
            "home_size": null,
            "curfew": "Mon-Fri 22:00-07:00",
            "takeover": {"profile": "balanced", "difficulty": "moderate"},
            "drop_in": true,
            "open_world": true,
            "seat_free_after": 45,
            "admission": "password",
        }))
        .unwrap();
        assert_eq!(
            m.args.join(" "),
            "--style map.solar --seed 9 --humans 2 --seat-free-after 45 --on-disconnect idle \
             --ai balanced:easiest --factions ,nation.romans --takeover balanced:moderate \
             --drop-in --open-world --admission password"
        );
        assert!(
            match_args(&json!({"admission": ""}))
                .unwrap()
                .args
                .is_empty()
        );
        assert_eq!(m.curfew, "mon-fri 22:00-07:00");
        assert_eq!(split_args(&m.args.join(" ")).unwrap(), m.args);
    }

    #[test]
    fn bad_options_are_refused() {
        for bad in [
            json!({"style": "map solar"}),
            json!({"style": "$(reboot)"}),
            json!({"seed": -1}),
            json!({"humans": 65}),
            json!({"on_disconnect": "never"}),
            json!({"computers": [{"profile": "a b", "difficulty": "x"}]}),
            json!({"factions": ["--path"]}),
            json!({"curfew": "mon 22:00-07:00\"; rm"}),
            json!({"curfew": "every day"}),
            json!({"drop_in": "yes"}),
            json!({"open_world": 1}),
            json!({"admission": "free"}),
            json!({"admission": 2}),
            json!({"seat_free_after": 0}),
            json!([1]),
        ] {
            assert!(match_args(&bad).is_err(), "{bad}");
        }
        assert!(split_args("--path /x").is_err());
        assert!(split_args("--seed").is_err());
        assert!(split_args("--seed --resume").is_err());
        assert!(split_args("--drop-in --drop-in").is_err());
        assert!(split_args("--open-world --open-world").is_err());
        assert!(split_args("--seed --drop-in 3").is_err());
        assert_eq!(
            split_args("--drop-in --seed 3").unwrap(),
            ["--drop-in", "--seed", "3"]
        );
    }
}
