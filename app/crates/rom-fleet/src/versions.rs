// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Game versions (`docs/server-fleet.md` section 4): the binaries `bin/rom-<version>` built on
//! this host, which instances use each, removing an unused one, and building one with the
//! fixed script `build-version.sh <tag>`: one build at a time, the tag checked by
//! `^\d+\.\d+\.\d+$` before it reaches the script as a single argument (no shell).

use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::FleetError;
use crate::layout::{Layout, valid_version};
use crate::registry::Instance;

/// Build log lines kept.
const BUILD_LINES: usize = 400;

/// The built versions, oldest first.
pub fn built(layout: &Layout) -> Vec<String> {
    let mut versions: Vec<String> = std::fs::read_dir(layout.bin())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            let version = name.strip_prefix("rom-")?;
            (valid_version(version) && entry.path().is_file()).then(|| version.to_owned())
        })
        .collect();
    versions.sort_by_key(|v| key(v));
    versions
}

/// A version's numbers, for ordering.
pub fn key(version: &str) -> Vec<u64> {
    version.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// The built versions and the instances on each (archived ones too: they keep theirs).
pub fn list(layout: &Layout, instances: &[Instance]) -> Value {
    let versions: Vec<Value> = built(layout)
        .into_iter()
        .map(|v| {
            let users: Vec<&str> = instances
                .iter()
                .filter(|i| i.version == v)
                .map(|i| i.name.as_str())
                .collect();
            json!({ "version": v, "instances": users })
        })
        .collect();
    json!({ "versions": versions })
}

/// Removes a version no instance uses.
pub fn remove(layout: &Layout, version: &str, instances: &[Instance]) -> Result<(), FleetError> {
    if !valid_version(version) {
        return Err(FleetError::Invalid("version must look like 0.166.0".into()));
    }
    let path = layout.game_binary(version);
    if !path.is_file() {
        return Err(FleetError::NotFound(version.to_owned()));
    }
    let users: Vec<&str> = instances
        .iter()
        .filter(|i| i.version == version)
        .map(|i| i.name.as_str())
        .collect();
    if !users.is_empty() {
        return Err(FleetError::Refused(format!(
            "version {version} is used by {}",
            users.join(", ")
        )));
    }
    std::fs::remove_file(path)?;
    Ok(())
}

#[derive(Default)]
struct BuildState {
    running: Option<String>,
    lines: VecDeque<String>,
    last: Option<(String, String)>,
}

/// Version builds: one at a time, its log kept for the console.
pub struct Builds {
    script: PathBuf,
    layout: Layout,
    state: Arc<Mutex<BuildState>>,
}

impl Builds {
    /// Builds with `script` into the fleet's `bin/`.
    pub fn new(script: PathBuf, layout: Layout) -> Self {
        Self {
            script,
            layout,
            state: Arc::default(),
        }
    }

    /// Starts building `tag`; refused while another build runs.
    pub fn start(&self, tag: &str) -> Result<(), FleetError> {
        if !valid_version(tag) {
            return Err(FleetError::Invalid(
                "a tag looks like 0.166.0 (digits and two dots)".into(),
            ));
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(running) = &state.running {
            return Err(FleetError::Refused(format!(
                "version {running} is being built; one build at a time"
            )));
        }
        if !self.script.is_file() {
            return Err(FleetError::Refused(
                "the build script is not installed".into(),
            ));
        }
        let mut child = Command::new(&self.script)
            .arg(tag)
            .env("ROM_FLEET_ROOT", &self.layout.root)
            .env_remove("ROM_FLEET_LOGIN_TOKEN")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| FleetError::Command(format!("the build cannot start: {}", e.kind())))?;
        state.running = Some(tag.to_owned());
        state.lines.clear();
        drop(state);
        let folders = vec![
            (self.layout.root.display().to_string(), "<fleet>"),
            (std::env::var("HOME").unwrap_or_default(), "<home>"),
        ];
        let mut readers = Vec::new();
        for out in [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let (state, folders) = (Arc::clone(&self.state), folders.clone());
            readers.push(std::thread::spawn(move || {
                for line in BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    let line = crate::http::mask_line(&line, &folders);
                    if let Ok(mut s) = state.lock() {
                        if s.lines.len() >= BUILD_LINES {
                            s.lines.pop_front();
                        }
                        s.lines.push_back(line);
                    }
                }
            }));
        }
        let (state, tag) = (Arc::clone(&self.state), tag.to_owned());
        std::thread::Builder::new()
            .name("rom-fleet build".into())
            .spawn(move || {
                let outcome = match child.wait() {
                    Ok(status) if status.success() => "built".to_owned(),
                    Ok(status) => format!("failed ({status})"),
                    Err(e) => format!("failed ({})", e.kind()),
                };
                for reader in readers {
                    let _ = reader.join();
                }
                crate::log(&format!("version {tag}: {outcome}"));
                if let Ok(mut s) = state.lock() {
                    s.running = None;
                    s.last = Some((tag, outcome));
                }
            })?;
        Ok(())
    }

    /// The build running, its log and the last outcome.
    pub fn view(&self) -> Value {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        json!({
            "running": state.running,
            "log": state.lines.iter().collect::<Vec<_>>(),
            "last": state.last.as_ref().map(|(tag, outcome)| json!({ "tag": tag, "outcome": outcome })),
        })
    }

    /// Whether a build runs.
    pub fn busy(&self) -> bool {
        self.state.lock().is_ok_and(|s| s.running.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_take_checked_tags_one_at_a_time() {
        let dir = crate::test_dir("builds");
        let layout = Layout::new(&dir);
        std::fs::create_dir_all(layout.bin()).unwrap();
        // A stand-in script: it prints its argument, waits a little and "installs" a binary.
        let script = dir.join("build-version.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\necho \"building $1\"\nsleep 1\n: > \"$ROM_FLEET_ROOT/bin/rom-$1\"\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let builds = Builds::new(script, layout.clone());
        for bad in ["0.1", "0.1.0; reboot", "$(id)", "v0.1.0", "0.1.0 0.2.0"] {
            assert!(builds.start(bad).is_err(), "{bad}");
        }
        builds.start("0.2.0").unwrap();
        assert!(
            builds
                .start("0.3.0")
                .unwrap_err()
                .to_string()
                .contains("one build")
        );
        for _ in 0..100 {
            if !builds.busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let view = builds.view();
        assert_eq!(view["last"]["outcome"], "built");
        assert_eq!(view["log"][0], "building 0.2.0");
        assert_eq!(built(&layout), ["0.2.0"]);
        assert!(remove(&layout, "0.2.0", &[]).is_ok());
        assert!(built(&layout).is_empty());
    }
}
