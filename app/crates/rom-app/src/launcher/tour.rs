// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The launcher tour (task 198): `ROM_LAUNCHER_TOUR=<file>` plays a small script of launcher
//! steps with pauses, through the launcher's own state changes (never input simulation), so a
//! recording shows how a match is set up. The format, one step a line, `#` starts a comment:
//!
//! ```text
//! wait 3                      pause, seconds
//! screen host                 home, play, host, join or server
//! highlight style             ring the control of this field (a field key, age, race, start,
//!                             home-host, home-join); `highlight none` clears it
//! set speed 300               choose or type a field's value; a count (opponents, remote)
//!                             steps there one press at a time; @<file> reads the value from
//!                             the first line of a file
//! scroll 40                   scroll the form to this percent of its length
//! wait-file <file> [seconds]  wait for a file to have a line (the host's first key)
//!                             `${NAME}` in a file name is that environment variable
//! start                       press the form's final button
//! ```

use std::path::PathBuf;

/// One step of a tour.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Step {
    /// Pause for this many seconds.
    Wait(f64),
    /// Wait for the file to hold a line, at most this many seconds.
    WaitFile(PathBuf, f64),
    /// Go to this screen (`home`, `play`, `host`, `join`, `server`).
    Screen(String),
    /// Ring this control, or none.
    Highlight(Option<String>),
    /// Give this field this value (`@file` reads it from a file's first line).
    Set(String, String),
    /// Scroll the form to this percent.
    Scroll(f32),
    /// Press the form's final button.
    Start,
}

/// The longest a `wait-file` waits unless the step says.
pub(super) const FILE_WAIT: f64 = 600.0;

/// Reads a tour; the error names the line.
pub(super) fn parse(text: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let fail = |why: &str| format!("tour line {}: {why}: {raw:?}", index + 1);
        let (verb, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        let seconds = |text: &str| {
            text.parse::<f64>()
                .ok()
                .filter(|s| s.is_finite() && (0.0..=3600.0).contains(s))
        };
        steps.push(match verb {
            "wait" => Step::Wait(seconds(rest).ok_or_else(|| fail("wait expects seconds"))?),
            "wait-file" => {
                let (file, limit) = match rest.rsplit_once(char::is_whitespace) {
                    Some((file, limit)) if seconds(limit).is_some() => {
                        (file.trim(), seconds(limit).unwrap_or(FILE_WAIT))
                    }
                    _ => (rest, FILE_WAIT),
                };
                if file.is_empty() {
                    return Err(fail("wait-file expects a file"));
                }
                Step::WaitFile(PathBuf::from(file), limit)
            }
            "screen" => match rest {
                "home" | "play" | "host" | "join" | "server" => Step::Screen(rest.into()),
                _ => return Err(fail("screen expects home, play, host, join or server")),
            },
            "highlight" => match rest {
                "" => return Err(fail("highlight expects a control or none")),
                "none" => Step::Highlight(None),
                key => Step::Highlight(Some(key.into())),
            },
            "set" => {
                let (key, value) = rest
                    .split_once(char::is_whitespace)
                    .ok_or_else(|| fail("set expects a field and a value"))?;
                Step::Set(key.into(), value.trim().into())
            }
            "scroll" => Step::Scroll(
                rest.trim_end_matches('%')
                    .parse::<f32>()
                    .ok()
                    .filter(|p| (0.0..=100.0).contains(p))
                    .ok_or_else(|| fail("scroll expects a percent from 0 to 100"))?,
            ),
            "start" => Step::Start,
            _ => return Err(fail("unknown step")),
        });
    }
    Ok(steps)
}

/// Replaces every `${NAME}` with that environment variable (empty when unset), so one tour
/// serves different files.
pub(super) fn expand(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("${") {
        out.push_str(&rest[..at]);
        match rest[at + 2..].split_once('}') {
            Some((name, after)) => {
                out.push_str(&std::env::var(name).unwrap_or_default());
                rest = after;
            }
            None => {
                out.push_str(&rest[at..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// The first line of a file, trimmed, if there is one.
pub(super) fn first_line(path: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()?
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tour_reads_every_step() {
        let steps = parse(
            "# a tour\nwait 2.5\nscreen host  # the form\nhighlight style\nset style map.many_worlds\n\
             set name Ada Lovelace\nscroll 40%\nwait-file /tmp/keys 90\nwait-file /tmp/other\nhighlight none\nstart\n",
        )
        .unwrap();
        assert_eq!(
            steps,
            [
                Step::Wait(2.5),
                Step::Screen("host".into()),
                Step::Highlight(Some("style".into())),
                Step::Set("style".into(), "map.many_worlds".into()),
                Step::Set("name".into(), "Ada Lovelace".into()),
                Step::Scroll(40.0),
                Step::WaitFile("/tmp/keys".into(), 90.0),
                Step::WaitFile("/tmp/other".into(), FILE_WAIT),
                Step::Highlight(None),
                Step::Start,
            ]
        );
    }

    #[test]
    fn variables_are_expanded() {
        assert_eq!(expand("a${ROM_TOUR_NOPE_X}b"), "ab");
        assert!(!expand("${PATH}").is_empty());
        assert_eq!(expand("x${open"), "x${open");
    }

    #[test]
    fn a_bad_line_is_named() {
        for bad in [
            "wait soon",
            "screen moon",
            "dance",
            "set speed",
            "scroll 400",
            "highlight",
            "wait-file",
        ] {
            let error = parse(&format!("wait 1\n{bad}\n")).unwrap_err();
            assert!(error.contains("line 2"), "{bad}: {error}");
        }
    }

    #[test]
    fn the_bundled_tours_parse() {
        for tour in ["host", "host-space", "host-space-trial", "join"] {
            let path = format!(
                "{}/../../../scripts/demo/tours/{tour}.tour",
                env!("CARGO_MANIFEST_DIR")
            );
            let text = std::fs::read_to_string(&path).unwrap();
            let steps = parse(&text).unwrap_or_else(|e| panic!("{path}: {e}"));
            assert!(steps.contains(&Step::Start), "{path}");
        }
    }
}
