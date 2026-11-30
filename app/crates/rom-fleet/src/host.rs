// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The host's figures (`docs/server-fleet.md` sections 7 and 8): memory from `/proc/meminfo`,
//! processor time from `/proc/stat`, the load from `/proc/loadavg`, disk use from `df` (an
//! argument list, no shell), and the admission check of a new or starting instance.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The disk may be at most this full for a create or a start.
pub const DISK_LIMIT_PCT: u64 = 85;

/// The host as the fleet reads it.
pub trait Probe: Send + Sync {
    /// Total and available memory, bytes.
    fn memory(&self) -> Option<(u64, u64)>;
    /// Used and total bytes of the file system holding `path`.
    fn disk(&self, path: &Path) -> Option<(u64, u64)>;
    /// Busy and total processor ticks since boot, all processors.
    fn cpu_ticks(&self) -> Option<(u64, u64)>;
    /// The one-minute load average, in hundredths.
    fn load1(&self) -> Option<u64>;
}

/// The real host.
pub struct ProcProbe;

/// Reads `/proc/meminfo`: total and available, bytes.
pub fn parse_meminfo(text: &str) -> Option<(u64, u64)> {
    let field = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(name))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|n| n.parse::<u64>().ok())
            .map(|kib| kib * 1024)
    };
    Some((field("MemTotal:")?, field("MemAvailable:")?))
}

/// Reads the `cpu` line of `/proc/stat`: busy and total ticks.
pub fn parse_stat(text: &str) -> Option<(u64, u64)> {
    let line = text.lines().find(|l| l.starts_with("cpu "))?;
    let n: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|v| v.parse().ok())
        .collect();
    if n.len() < 4 {
        return None;
    }
    let total: u64 = n.iter().take(8).sum();
    let idle = n[3] + n.get(4).copied().unwrap_or(0);
    Some((total - idle, total))
}

/// Reads `df -B1 --output=used,size` output: used and total bytes.
pub fn parse_df(text: &str) -> Option<(u64, u64)> {
    let line = text.lines().nth(1)?;
    let mut n = line.split_whitespace().map(|v| v.parse::<u64>().ok());
    Some((n.next()??, n.next()??))
}

impl Probe for ProcProbe {
    fn memory(&self) -> Option<(u64, u64)> {
        parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
    }

    fn disk(&self, path: &Path) -> Option<(u64, u64)> {
        let output = Command::new("df")
            .args(["-B1", "--output=used,size"])
            .arg(path)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        parse_df(&String::from_utf8_lossy(&output.stdout))
    }

    fn cpu_ticks(&self) -> Option<(u64, u64)> {
        parse_stat(&std::fs::read_to_string("/proc/stat").ok()?)
    }

    fn load1(&self) -> Option<u64> {
        let text = std::fs::read_to_string("/proc/loadavg").ok()?;
        let first: f64 = text.split_whitespace().next()?.parse().ok()?;
        Some((first * 100.0).round() as u64)
    }
}

/// A host for tests, with figures to set.
#[derive(Clone, Debug)]
pub struct FakeProbe {
    /// Total memory.
    pub mem_total: u64,
    /// Available memory.
    pub mem_available: u64,
    /// Used disk.
    pub disk_used: u64,
    /// Total disk.
    pub disk_total: u64,
}

impl Default for FakeProbe {
    fn default() -> Self {
        Self {
            mem_total: 16 << 30,
            mem_available: 12 << 30,
            disk_used: 10 << 30,
            disk_total: 40 << 30,
        }
    }
}

impl Probe for std::sync::Mutex<FakeProbe> {
    fn memory(&self) -> Option<(u64, u64)> {
        self.lock().ok().map(|p| (p.mem_total, p.mem_available))
    }

    fn disk(&self, _path: &Path) -> Option<(u64, u64)> {
        self.lock().ok().map(|p| (p.disk_used, p.disk_total))
    }

    fn cpu_ticks(&self) -> Option<(u64, u64)> {
        Some((100, 400))
    }

    fn load1(&self) -> Option<u64> {
        Some(25)
    }
}

/// Another instance that holds memory: its limit and what it uses now.
#[derive(Clone, Copy, Debug)]
pub struct Holder {
    /// Its memory limit.
    pub memory_max: u64,
    /// What it uses now.
    pub memory_now: u64,
}

/// Whether an instance with this memory limit may start: refused when the host's available
/// memory minus the other running instances' unused limits is below it, or when the disk is
/// over 85 % full. The answer names the limit that stopped it.
pub fn admit(
    probe: &dyn Probe,
    folder: &Path,
    others: &[Holder],
    memory_max: u64,
) -> Result<(), String> {
    if let Some((used, total)) = probe.disk(folder)
        && total > 0
        && used * 100 / total > DISK_LIMIT_PCT
    {
        return Err(format!(
            "the disk is {} % full; instances start only below {DISK_LIMIT_PCT} %",
            used * 100 / total
        ));
    }
    let Some((_, available)) = probe.memory() else {
        return Err("the host's memory cannot be read".into());
    };
    let reserved: u64 = others
        .iter()
        .map(|o| o.memory_max.saturating_sub(o.memory_now))
        .sum();
    let free = available.saturating_sub(reserved);
    if free < memory_max {
        return Err(format!(
            "not enough memory: {} MiB free after the other instances' limits, {} MiB needed",
            free >> 20,
            memory_max >> 20
        ));
    }
    Ok(())
}

/// The size of a folder's files (links not followed).
pub fn folder_size(path: &Path) -> u64 {
    let mut total = 0;
    let mut stack: Vec<PathBuf> = vec![path.to_owned()];
    let mut seen = 0_u32;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > 1_000_000 {
                return total;
            }
            let Ok(meta) = entry.path().symlink_metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                total += meta.len();
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_files_are_read() {
        assert_eq!(
            parse_meminfo("MemTotal:       16000 kB\nMemFree: 1 kB\nMemAvailable:    8000 kB\n"),
            Some((16000 * 1024, 8000 * 1024))
        );
        assert_eq!(
            parse_stat("cpu  100 0 100 700 100 0 0 0 0 0\ncpu0 1 2 3 4\n"),
            Some((200, 1000))
        );
        assert_eq!(
            parse_df("     Used     1B-blocks\n 1000 4000\n"),
            Some((1000, 4000))
        );
        assert!(ProcProbe.memory().is_some());
        assert!(ProcProbe.cpu_ticks().is_some());
    }

    #[test]
    fn admission_names_the_limit() {
        let probe = std::sync::Mutex::new(FakeProbe {
            mem_available: 5 << 30,
            ..FakeProbe::default()
        });
        let two = 2 << 30;
        let holder = Holder {
            memory_max: two,
            memory_now: 0,
        };
        assert!(admit(&probe, Path::new("/"), &[holder], two).is_ok());
        let refused = admit(&probe, Path::new("/"), &[holder, holder], two).unwrap_err();
        assert!(refused.contains("memory"), "{refused}");
        probe.lock().unwrap().disk_used = 36 << 30;
        let refused = admit(&probe, Path::new("/"), &[], two).unwrap_err();
        assert!(refused.contains("90 % full"), "{refused}");
    }
}
