// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The managers' units (`docs/server-fleet.md` section 3): one `ascension-manager@<name>`
//! per instance, driven through `systemctl --user` with argument lists. The master reaches them
//! through [`Units`], so tests use [`FakeUnits`] and a local demonstration [`DirectUnits`]
//! (the managers as the master's own child processes).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::FleetError;

/// The unit of an instance's manager.
pub fn unit_name(name: &str) -> String {
    format!("ascension-manager@{name}.service")
}

/// A unit's state and its cgroup's figures.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitStatus {
    /// `active`, `activating`, `inactive`, `failed`, …
    pub active: String,
    /// Processor time of the whole cgroup (manager and game), nanoseconds.
    pub cpu_nsec: Option<u64>,
    /// Memory of the whole cgroup, bytes.
    pub memory: Option<u64>,
    /// Its peak, bytes.
    pub memory_peak: Option<u64>,
}

/// What the master asks of the managers' units.
pub trait Units: Send + Sync {
    /// Enables the unit and starts it (`enable --now`).
    fn enable_now(&self, name: &str) -> Result<(), FleetError>;
    /// Stops and disables it (`disable --now`).
    fn disable_now(&self, name: &str) -> Result<(), FleetError>;
    /// Starts it.
    fn start(&self, name: &str) -> Result<(), FleetError>;
    /// Stops it (the game saves on SIGTERM).
    fn stop(&self, name: &str) -> Result<(), FleetError>;
    /// Restarts it.
    fn restart(&self, name: &str) -> Result<(), FleetError>;
    /// Sets its memory and processor limits (`set-property MemoryMax= CPUQuota=`).
    fn set_limits(&self, name: &str, memory_max: u64, cpu_quota: u32) -> Result<(), FleetError>;
    /// Its state and figures.
    fn status(&self, name: &str) -> UnitStatus;
    /// The last lines of its journal.
    fn journal(&self, name: &str, lines: usize) -> Vec<String>;
}

/// The real units: `systemctl --user` and `journalctl --user`.
pub struct Systemctl;

fn run(program: &str, args: &[&str]) -> Result<String, FleetError> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| FleetError::Command(format!("{program} cannot run: {}", e.kind())))?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr);
        let first = text.lines().next().unwrap_or("").trim();
        return Err(FleetError::Command(format!(
            "{program} {}: {}",
            args.first().copied().unwrap_or(""),
            crate::http::mask_line(first, &[])
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Reads `systemctl show` output (`Key=Value` lines).
pub fn parse_show(text: &str) -> UnitStatus {
    let mut values = BTreeMap::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            values.insert(k.trim(), v.trim());
        }
    }
    let number = |key: &str| {
        values
            .get(key)
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|n| *n != u64::MAX)
    };
    UnitStatus {
        active: values.get("ActiveState").unwrap_or(&"unknown").to_string(),
        cpu_nsec: number("CPUUsageNSec"),
        memory: number("MemoryCurrent"),
        memory_peak: number("MemoryPeak"),
    }
}

impl Units for Systemctl {
    fn enable_now(&self, name: &str) -> Result<(), FleetError> {
        run(
            "systemctl",
            &["--user", "enable", "--now", &unit_name(name)],
        )
        .map(|_| ())
    }

    fn disable_now(&self, name: &str) -> Result<(), FleetError> {
        run(
            "systemctl",
            &["--user", "disable", "--now", &unit_name(name)],
        )
        .map(|_| ())
    }

    fn start(&self, name: &str) -> Result<(), FleetError> {
        run("systemctl", &["--user", "start", &unit_name(name)]).map(|_| ())
    }

    fn stop(&self, name: &str) -> Result<(), FleetError> {
        run("systemctl", &["--user", "stop", &unit_name(name)]).map(|_| ())
    }

    fn restart(&self, name: &str) -> Result<(), FleetError> {
        run("systemctl", &["--user", "restart", &unit_name(name)]).map(|_| ())
    }

    fn set_limits(&self, name: &str, memory_max: u64, cpu_quota: u32) -> Result<(), FleetError> {
        run(
            "systemctl",
            &[
                "--user",
                "set-property",
                &unit_name(name),
                &format!("MemoryMax={memory_max}"),
                &format!("CPUQuota={cpu_quota}%"),
            ],
        )
        .map(|_| ())
    }

    fn status(&self, name: &str) -> UnitStatus {
        run(
            "systemctl",
            &[
                "--user",
                "show",
                &unit_name(name),
                "-p",
                "ActiveState,CPUUsageNSec,MemoryCurrent,MemoryPeak",
            ],
        )
        .map(|t| parse_show(&t))
        .unwrap_or_default()
    }

    fn journal(&self, name: &str, lines: usize) -> Vec<String> {
        run(
            "journalctl",
            &[
                "--user",
                "-u",
                &unit_name(name),
                "-n",
                &lines.min(2000).to_string(),
                "-o",
                "cat",
                "--no-pager",
            ],
        )
        .map(|t| t.lines().map(str::to_owned).collect())
        .unwrap_or_default()
    }
}

/// A test's hook on the fake units: the action and the instance.
pub type Hook = Arc<dyn Fn(&str, &str) + Send + Sync>;

/// Units for tests: every call is recorded, the state kept, and `hook` told (to start or stop
/// an in-process manager).
#[derive(Default)]
pub struct FakeUnits {
    /// `enable_now alpha`, `stop alpha`, …
    pub calls: Mutex<Vec<String>>,
    active: Mutex<BTreeMap<String, String>>,
    /// Called with the action and the instance.
    pub hook: Option<Hook>,
}

impl FakeUnits {
    /// Fake units that call `hook` on every change.
    pub fn with_hook(hook: Hook) -> Self {
        Self {
            hook: Some(hook),
            ..Self::default()
        }
    }

    /// Marks a unit failed (as systemd would after crashes).
    pub fn fail(&self, name: &str) {
        if let Ok(mut a) = self.active.lock() {
            a.insert(name.into(), "failed".into());
        }
    }

    fn record(&self, action: &str, name: &str, active: Option<&str>) {
        if let Ok(mut c) = self.calls.lock() {
            c.push(format!("{action} {name}"));
        }
        if let (Some(state), Ok(mut a)) = (active, self.active.lock()) {
            a.insert(name.into(), state.into());
        }
        if let Some(hook) = &self.hook {
            hook(action, name);
        }
    }
}

impl Units for FakeUnits {
    fn enable_now(&self, name: &str) -> Result<(), FleetError> {
        self.record("enable_now", name, Some("active"));
        Ok(())
    }

    fn disable_now(&self, name: &str) -> Result<(), FleetError> {
        self.record("disable_now", name, Some("inactive"));
        Ok(())
    }

    fn start(&self, name: &str) -> Result<(), FleetError> {
        self.record("start", name, Some("active"));
        Ok(())
    }

    fn stop(&self, name: &str) -> Result<(), FleetError> {
        self.record("stop", name, Some("inactive"));
        Ok(())
    }

    fn restart(&self, name: &str) -> Result<(), FleetError> {
        self.record("restart", name, Some("active"));
        Ok(())
    }

    fn set_limits(&self, name: &str, memory_max: u64, cpu_quota: u32) -> Result<(), FleetError> {
        self.record(&format!("limits {memory_max} {cpu_quota}"), name, None);
        Ok(())
    }

    fn status(&self, name: &str) -> UnitStatus {
        UnitStatus {
            active: self
                .active
                .lock()
                .ok()
                .and_then(|a| a.get(name).cloned())
                .unwrap_or_else(|| "inactive".into()),
            cpu_nsec: Some(1_000_000_000),
            memory: Some(64 * 1024 * 1024),
            memory_peak: Some(80 * 1024 * 1024),
        }
    }

    fn journal(&self, name: &str, lines: usize) -> Vec<String> {
        (0..lines.min(3))
            .map(|i| format!("{name} line {i}"))
            .collect()
    }
}

/// The managers as the master's own child processes, without systemd (a local
/// demonstration): `rom-fleet manager --instance <name> --root <root>`.
pub struct DirectUnits {
    program: PathBuf,
    root: PathBuf,
    children: Mutex<BTreeMap<String, Child>>,
}

impl DirectUnits {
    /// Managers started from `program` (this binary) for the fleet at `root`.
    pub fn new(program: PathBuf, root: PathBuf) -> Self {
        Self {
            program,
            root,
            children: Mutex::new(BTreeMap::new()),
        }
    }

    fn running(&self, name: &str) -> bool {
        self.children
            .lock()
            .ok()
            .and_then(|mut c| {
                c.get_mut(name)
                    .map(|child| child.try_wait().ok().flatten().is_none())
            })
            .unwrap_or(false)
    }
}

impl Units for DirectUnits {
    fn enable_now(&self, name: &str) -> Result<(), FleetError> {
        self.start(name)
    }

    fn disable_now(&self, name: &str) -> Result<(), FleetError> {
        self.stop(name)
    }

    fn start(&self, name: &str) -> Result<(), FleetError> {
        if self.running(name) {
            return Ok(());
        }
        let child = Command::new(&self.program)
            .args(["manager", "--instance", name, "--root"])
            .arg(&self.root)
            .env_remove("ROM_FLEET_LOGIN_TOKEN")
            .stdin(Stdio::null())
            .spawn()
            .map_err(|e| FleetError::Command(format!("the manager cannot start: {}", e.kind())))?;
        if let Ok(mut c) = self.children.lock() {
            c.insert(name.into(), child);
        }
        Ok(())
    }

    fn stop(&self, name: &str) -> Result<(), FleetError> {
        let Some(mut child) = self.children.lock().ok().and_then(|mut c| c.remove(name)) else {
            return Ok(());
        };
        if child.try_wait().ok().flatten().is_some() {
            return Ok(());
        }
        let _ = Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status();
        let until = Instant::now() + Duration::from_secs(90);
        while Instant::now() < until {
            if child.try_wait().ok().flatten().is_some() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
        Ok(())
    }

    fn restart(&self, name: &str) -> Result<(), FleetError> {
        self.stop(name)?;
        self.start(name)
    }

    fn set_limits(&self, _name: &str, _memory_max: u64, _cpu_quota: u32) -> Result<(), FleetError> {
        Ok(())
    }

    fn status(&self, name: &str) -> UnitStatus {
        UnitStatus {
            active: if self.running(name) {
                "active".into()
            } else {
                "inactive".into()
            },
            ..UnitStatus::default()
        }
    }

    fn journal(&self, _name: &str, _lines: usize) -> Vec<String> {
        vec!["(no journal without systemd: see the master's output)".into()]
    }
}

impl Drop for DirectUnits {
    fn drop(&mut self) {
        let names: Vec<String> = self
            .children
            .lock()
            .map(|c| c.keys().cloned().collect())
            .unwrap_or_default();
        for name in names {
            let _ = self.stop(&name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_output_is_read() {
        let s = parse_show(
            "ActiveState=active\nCPUUsageNSec=1234567\nMemoryCurrent=4096\n\
             MemoryPeak=18446744073709551615\n",
        );
        assert_eq!(s.active, "active");
        assert_eq!(s.cpu_nsec, Some(1_234_567));
        assert_eq!(s.memory, Some(4096));
        assert_eq!(s.memory_peak, None, "[not set]");
        assert_eq!(unit_name("main"), "ascension-manager@main.service");
    }
}
