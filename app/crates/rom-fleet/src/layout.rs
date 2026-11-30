// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The fleet's folder (`~/ascension-fleet/`, `docs/server-fleet.md` section 3): where each
//! instance's files are, instance names, and the instance's options file `instance.env`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::FleetError;

/// The first and last game port the fleet allocates.
pub const PORTS: (u16, u16) = (7401, 7499);
/// A manager listens this far above its game's port (7501–7599; 7500 for an adopted 7400).
pub const MANAGER_OFFSET: u16 = 100;
/// The default memory limit of an instance: 2 GB (owner, section 12).
pub const DEFAULT_MEMORY: u64 = 2 * 1024 * 1024 * 1024;
/// The default processor limit: one core.
pub const DEFAULT_CPU: u32 = 100;

/// Whether a name is an instance name: `[a-z0-9-]{1,24}`.
pub fn valid_name(name: &str) -> bool {
    (1..=24).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether a text is a version: `^\d+\.\d+\.\d+$`.
pub fn valid_version(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// The fleet's folder and the names of everything in it.
#[derive(Clone, Debug)]
pub struct Layout {
    /// `~/ascension-fleet`.
    pub root: PathBuf,
}

impl Layout {
    /// The folder at `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `$ROM_FLEET_ROOT`, else `~/ascension-fleet`.
    pub fn default_root() -> PathBuf {
        if let Some(root) = std::env::var_os("ROM_FLEET_ROOT") {
            return PathBuf::from(root);
        }
        let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
        home.join("ascension-fleet")
    }

    /// `instances/<name>/`.
    pub fn instance(&self, name: &str) -> PathBuf {
        self.root.join("instances").join(name)
    }

    /// `instances/<name>/instance.env`.
    pub fn env_file(&self, name: &str) -> PathBuf {
        self.instance(name).join("instance.env")
    }

    /// `instances/<name>/admin.secret`: the manager's page password.
    pub fn admin_secret(&self, name: &str) -> PathBuf {
        self.instance(name).join("admin.secret")
    }

    /// `instances/<name>/admin.token`: the game server's access token.
    pub fn admin_token(&self, name: &str) -> PathBuf {
        self.instance(name).join("admin.token")
    }

    /// `instances/<name>/manager.key`: the key of the manager's tickets and of the master's
    /// calls to it.
    pub fn manager_key(&self, name: &str) -> PathBuf {
        self.instance(name).join("manager.key")
    }

    /// The instance's state folder: `ASC_STATE_DIR` (an adopted server's own folder), else
    /// `instances/<name>/state/`.
    pub fn state_dir(&self, name: &str, env: &InstanceEnv) -> PathBuf {
        env.get("ASC_STATE_DIR")
            .map_or_else(|| self.instance(name).join("state"), PathBuf::from)
    }

    /// `archive/`.
    pub fn archive(&self) -> PathBuf {
        self.root.join("archive")
    }

    /// `registry.sqlite`.
    pub fn registry(&self) -> PathBuf {
        self.root.join("registry.sqlite")
    }

    /// `presets.json`.
    pub fn presets(&self) -> PathBuf {
        self.root.join("presets.json")
    }

    /// `bin/`.
    pub fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }

    /// `bin/rom-<version>`.
    pub fn game_binary(&self, version: &str) -> PathBuf {
        self.bin().join(format!("rom-{version}"))
    }

    /// `logs/`: the build log.
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
}

/// An instance's options file, `KEY=VALUE` lines (a value with spaces in double quotes), as
/// systemd's `EnvironmentFile=` reads it. Values never hold a quote, a backslash or a line
/// end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstanceEnv {
    values: BTreeMap<String, String>,
}

impl InstanceEnv {
    /// Reads the file.
    pub fn read(path: &Path) -> Result<Self, FleetError> {
        Ok(Self::parse(&std::fs::read_to_string(path)?))
    }

    /// Reads the text.
    pub fn parse(text: &str) -> Self {
        let mut values = BTreeMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(value);
            values.insert(key.trim().to_owned(), value.to_owned());
        }
        Self { values }
    }

    /// A value.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// Sets a value; refused when it holds a quote, a backslash, a line end or another control
    /// character, or the key is not `[A-Z0-9_]+`.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), FleetError> {
        let key_ok = !key.is_empty()
            && key
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
        let value_ok = value.len() <= 4096
            && value
                .chars()
                .all(|c| !c.is_control() && c != '"' && c != '\\' && c != '$' && c != '`');
        if !key_ok || !value_ok {
            return Err(FleetError::Invalid(format!(
                "{key}: not a value for the options file"
            )));
        }
        self.values.insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    /// Removes a value.
    pub fn remove(&mut self, key: &str) {
        self.values.remove(key);
    }

    /// The text of the file.
    pub fn text(&self) -> String {
        let mut out = String::from("# Written by rom-fleet; read by its manager.\n");
        for (key, value) in &self.values {
            if value.contains(' ') || value.contains(';') || value.contains('#') {
                out.push_str(&format!("{key}=\"{value}\"\n"));
            } else {
                out.push_str(&format!("{key}={value}\n"));
            }
        }
        out
    }

    /// Writes the file with mode 0600.
    pub fn write(&self, path: &Path) -> Result<(), FleetError> {
        let text = self.text();
        crate::secret::write_secret(path, text.trim_end_matches('\n'))
    }

    /// A number.
    pub fn number(&self, key: &str) -> Option<u64> {
        self.get(key).and_then(|v| v.parse().ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_versions() {
        assert!(valid_name("main"));
        assert!(valid_name("weekend-2"));
        assert!(!valid_name(""));
        assert!(!valid_name("Main"));
        assert!(!valid_name("a_b"));
        assert!(!valid_name("../x"));
        assert!(!valid_name(&"a".repeat(25)));
        assert!(valid_version("0.166.0"));
        assert!(!valid_version("0.166"));
        assert!(!valid_version("0.166.0; rm"));
        assert!(!valid_version("v0.1.0"));
        assert!(!valid_version("0..1"));
    }

    #[test]
    fn the_options_file_reads_back() {
        let mut env = InstanceEnv::default();
        env.set("ASC_VERSION", "0.166.0").unwrap();
        env.set("ASC_CURFEW", "mon-fri 22:00-07:00; sat 00:00-08:00")
            .unwrap();
        assert!(env.set("ASC_CURFEW", "a\"b").is_err());
        assert!(env.set("ASC_CURFEW", "a\nb").is_err());
        assert!(env.set("ASC_CURFEW", "$(x)").is_err());
        assert!(env.set("asc", "x").is_err());
        let back = InstanceEnv::parse(&env.text());
        assert_eq!(back, env);
        assert_eq!(
            back.get("ASC_CURFEW"),
            Some("mon-fri 22:00-07:00; sat 00:00-08:00")
        );
    }
}
