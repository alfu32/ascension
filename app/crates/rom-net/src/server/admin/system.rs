// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! What the admin page shows of the machine and the process: UTC dates, the server's latest
//! log lines, memory and processor use from `/proc` with an hour of history, and setting a
//! match's state folder aside. Nothing here touches the match.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use super::super::{Log, ServerConfig};

/// Log lines kept for the page.
const LOG_LINES: usize = 500;
/// Seconds between two samples of memory and processor use.
pub(crate) const SAMPLE_SECONDS: u64 = 15;
/// Samples kept: an hour.
const SAMPLES: usize = 3600 / SAMPLE_SECONDS as usize;

/// Seconds since 1970, UTC, by this machine's clock.
pub(crate) fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs() as i64
}

/// The UTC date and time of `at` (seconds since 1970): year, month, day, hour, minute, second.
fn civil(at: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = at.div_euclid(86_400);
    let secs = at.rem_euclid(86_400);
    // Days to a proleptic Gregorian date (H. Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (
        year,
        month,
        day,
        (secs / 3600) as u32,
        (secs % 3600 / 60) as u32,
        (secs % 60) as u32,
    )
}

/// `2026-11-30 21:05:09` (UTC).
pub(crate) fn utc_text(at: i64) -> String {
    let (y, mo, d, h, mi, s) = civil(at);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}")
}

/// `2026-11-30_210509` (UTC): the name a set-aside match folder gets.
pub(crate) fn utc_stamp(at: i64) -> String {
    let (y, mo, d, h, mi, s) = civil(at);
    format!("{y:04}-{mo:02}-{d:02}_{h:02}{mi:02}{s:02}")
}

/// Moves the state folder `dir` into `archive` under a dated name and returns that name;
/// `None` when there was nothing to keep. A fresh `dir` is made by whoever opens it next.
pub(crate) fn set_aside(dir: &Path, archive: &Path) -> std::io::Result<Option<String>> {
    let empty = match std::fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if empty {
        return Ok(None);
    }
    std::fs::create_dir_all(archive)?;
    let stamp = utc_stamp(unix_now());
    let mut name = stamp.clone();
    let mut n = 2;
    while archive.join(&name).exists() {
        name = format!("{stamp}-{n}");
        n += 1;
    }
    std::fs::rename(dir, archive.join(&name))?;
    Ok(Some(name))
}

/// The folders kept in `archive`, newest first (names only).
pub(crate) fn archived(archive: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(archive) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort_unstable_by(|a, b| b.cmp(a));
    names.truncate(50);
    names
}

/// The server's latest log lines, in memory.
pub(crate) struct LogRing {
    lines: Mutex<VecDeque<String>>,
}

impl LogRing {
    /// Makes the ring and sends every line of `config.log` through it as well.
    pub(crate) fn wrap(config: &mut ServerConfig) -> Arc<Self> {
        let ring = Arc::new(Self {
            lines: Mutex::new(VecDeque::with_capacity(LOG_LINES)),
        });
        let inner = Arc::clone(&config.log);
        let kept = Arc::clone(&ring);
        let log: Log = Arc::new(move |line: &str| {
            inner(line);
            kept.push(line);
        });
        config.log = log;
        ring
    }

    /// Keeps a line, stamped with the UTC time.
    pub(crate) fn push(&self, line: &str) {
        if let Ok(mut lines) = self.lines.lock() {
            if lines.len() >= LOG_LINES {
                lines.pop_front();
            }
            lines.push_back(format!("{} {line}", utc_text(unix_now())));
        }
    }

    /// The kept lines, oldest first.
    pub(crate) fn lines(&self) -> Vec<String> {
        self.lines
            .lock()
            .map(|l| l.iter().cloned().collect())
            .unwrap_or_default()
    }
}

/// Hides what the page must not show in a log line: the given folders become a short name,
/// any other absolute path `[path]`, and anything shaped like a join key is masked.
pub(crate) fn scrub(line: &str, folders: &[(String, &str)]) -> String {
    let mut text = line.to_owned();
    for (folder, name) in folders {
        if !folder.is_empty() {
            text = text.replace(folder.as_str(), name);
        }
    }
    let words: Vec<String> = text
        .split(' ')
        .map(|word| {
            let bare = word.trim_matches(|c: char| "\"'(),;:".contains(c));
            // Two components at least: `/admin/` is the page's address, not a folder.
            if bare.starts_with('/')
                && bare
                    .trim_end_matches('/')
                    .get(1..)
                    .is_some_and(|rest| rest.contains('/'))
            {
                word.replace(bare, "[path]")
            } else if key_shaped(bare) {
                word.replace(bare, "XXXXXXXX-XXXXXXXX-XXXXXXXX-XXXXXXXX")
            } else {
                word.to_owned()
            }
        })
        .collect();
    words.join(" ")
}

/// Whether `text` looks like a join key (`XXXXXXXX-XXXXXXXX-XXXXXXXX-XXXXXXXX`, base32).
fn key_shaped(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 4
        && groups.iter().all(|g| {
            g.len() == 8
                && g.bytes()
                    .all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b))
        })
}

/// One sample of memory and processor use.
#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Sample {
    /// UTC seconds since 1970.
    pub at: i64,
    /// This process's resident memory.
    pub memory_bytes: u64,
    /// This process's processor use since the last sample, in percent of one processor.
    pub cpu_percent: f64,
    /// Memory in use on the machine.
    pub system_memory_bytes: u64,
    /// The machine's processor use since the last sample, in percent of all processors.
    pub system_cpu_percent: f64,
}

/// Memory and processor use, sampled every [`SAMPLE_SECONDS`] on a thread of its own.
pub(crate) struct Metrics {
    history: Mutex<VecDeque<Sample>>,
}

/// What `/proc` says now.
#[derive(Clone, Copy, Default)]
struct Reading {
    process_ticks: u64,
    total_ticks: u64,
    idle_ticks: u64,
}

fn read_proc(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn reading() -> Reading {
    let process_ticks = read_proc("/proc/self/stat")
        .and_then(|text| {
            let fields: Vec<u64> = text
                .rsplit_once(')')?
                .1
                .split_whitespace()
                .skip(11)
                .take(2)
                .filter_map(|v| v.parse().ok())
                .collect();
            (fields.len() == 2).then(|| fields[0] + fields[1])
        })
        .unwrap_or(0);
    let (total_ticks, idle_ticks) = read_proc("/proc/stat")
        .and_then(|text| {
            let fields: Vec<u64> = text
                .lines()
                .next()?
                .split_whitespace()
                .skip(1)
                .filter_map(|v| v.parse().ok())
                .collect();
            let idle = fields.get(3).copied()? + fields.get(4).copied().unwrap_or(0);
            Some((fields.iter().sum(), idle))
        })
        .unwrap_or((0, 0));
    Reading {
        process_ticks,
        total_ticks,
        idle_ticks,
    }
}

/// A `kB` line's value in bytes from a `/proc` file in `key: value kB` form.
fn kb_line(text: &str, key: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))
        .and_then(|rest| rest.split_whitespace().next()?.parse::<u64>().ok())
        .map(|kb| kb * 1024)
}

/// This process's resident memory.
pub(crate) fn process_memory() -> u64 {
    read_proc("/proc/self/status")
        .and_then(|t| kb_line(&t, "VmRSS"))
        .unwrap_or(0)
}

/// The machine's memory: total and in use.
pub(crate) fn host_memory() -> (u64, u64) {
    let Some(text) = read_proc("/proc/meminfo") else {
        return (0, 0);
    };
    let total = kb_line(&text, "MemTotal").unwrap_or(0);
    let available = kb_line(&text, "MemAvailable").unwrap_or(0);
    (total, total.saturating_sub(available))
}

/// The one-minute load average.
pub(crate) fn load_average() -> Option<f64> {
    read_proc("/proc/loadavg")?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// Processors this process may use.
pub(crate) fn processors() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}

impl Metrics {
    /// Starts sampling until `stop` is set.
    pub(crate) fn start(stop: Arc<AtomicBool>) -> Arc<Self> {
        let metrics = Arc::new(Self {
            history: Mutex::new(VecDeque::with_capacity(SAMPLES)),
        });
        let sampling = Arc::clone(&metrics);
        // Without a thread the page simply shows no history.
        let _ = std::thread::Builder::new()
            .name("rom-net admin metrics".into())
            .spawn(move || {
                let mut previous = reading();
                'run: loop {
                    for _ in 0..SAMPLE_SECONDS * 4 {
                        if stop.load(Ordering::SeqCst) {
                            break 'run;
                        }
                        std::thread::sleep(Duration::from_millis(250));
                    }
                    let now = reading();
                    sampling.record(previous, now);
                    previous = now;
                }
            });
        metrics
    }

    fn record(&self, before: Reading, now: Reading) {
        let span = now.total_ticks.saturating_sub(before.total_ticks);
        let (cpu, system_cpu) = if span == 0 {
            (0.0, 0.0)
        } else {
            let span = span as f64;
            let idle = now.idle_ticks.saturating_sub(before.idle_ticks) as f64;
            let process = now.process_ticks.saturating_sub(before.process_ticks) as f64;
            (
                100.0 * process / span * processors() as f64,
                (100.0 * (span - idle) / span).max(0.0),
            )
        };
        let sample = Sample {
            at: unix_now(),
            memory_bytes: process_memory(),
            cpu_percent: cpu,
            system_memory_bytes: host_memory().1,
            system_cpu_percent: system_cpu,
        };
        if let Ok(mut history) = self.history.lock() {
            if history.len() >= SAMPLES {
                history.pop_front();
            }
            history.push_back(sample);
        }
    }

    /// The samples of the last hour, oldest first.
    pub(crate) fn history(&self) -> Vec<Sample> {
        self.history
            .lock()
            .map(|h| h.iter().copied().collect())
            .unwrap_or_default()
    }

    /// The latest sample's processor use of this process.
    pub(crate) fn latest_cpu(&self) -> Option<f64> {
        self.history
            .lock()
            .ok()
            .and_then(|h| h.back().map(|s| s.cpu_percent))
    }
}

/// Folders as they may appear in log lines, longest first, each with the name the page shows.
pub(crate) fn folder_names<'a>(folders: &[(&Path, &'a str)]) -> Vec<(String, &'a str)> {
    let mut out: Vec<(String, &str)> = Vec::new();
    for (path, name) in folders {
        let mut forms: Vec<PathBuf> = vec![path.to_path_buf()];
        if let Ok(full) = std::fs::canonicalize(path) {
            forms.push(full);
        }
        if let Ok(cwd) = std::env::current_dir() {
            forms.push(cwd.join(path));
        }
        for form in forms {
            let text = form.display().to_string();
            if !text.is_empty() && text != "." && text != "/" {
                out.push((text, name));
            }
        }
    }
    out.sort_by_key(|(text, _)| std::cmp::Reverse(text.len()));
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_utc() {
        assert_eq!(utc_text(0), "1970-01-01 00:00:00");
        // Monday 2026-11-23 00:00 UTC (rom-match curfew tests).
        assert_eq!(utc_text(1_795_392_000), "2026-11-23 00:00:00");
        assert_eq!(utc_stamp(1_795_392_000 + 3_723), "2026-11-23_010203");
        assert_eq!(utc_text(951_782_400), "2000-02-29 00:00:00");
    }

    #[test]
    fn log_lines_hide_paths_and_keys() {
        let folders = vec![("/srv/state".to_owned(), "<state>")];
        assert_eq!(
            scrub("cannot write /srv/state/report.json: denied", &folders),
            "cannot write <state>/report.json: denied"
        );
        assert_eq!(
            scrub("nothing to resume in /home/someone/x", &folders),
            "nothing to resume in [path]"
        );
        assert_eq!(
            scrub("key: ABCDEFGH-IJKLMNOP-QRSTUVWX-YZ234567", &folders),
            "key: XXXXXXXX-XXXXXXXX-XXXXXXXX-XXXXXXXX"
        );
        assert_eq!(
            scrub("tick 1200: 3/4 done", &folders),
            "tick 1200: 3/4 done"
        );
        assert_eq!(scrub("/ and //", &folders), "/ and //");
        assert_eq!(
            scrub("(WebSocket: /ws, admin page: /admin/)", &folders),
            "(WebSocket: /ws, admin page: /admin/)"
        );
    }

    #[test]
    fn a_folder_is_set_aside_under_a_dated_name() {
        let root = std::env::temp_dir().join(format!("rom-net-aside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (dir, archive) = (root.join("state"), root.join("kept"));
        assert_eq!(set_aside(&dir, &archive).unwrap(), None);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(set_aside(&dir, &archive).unwrap(), None);
        std::fs::write(dir.join("server.db"), b"x").unwrap();
        let first = set_aside(&dir, &archive).unwrap().unwrap();
        assert!(!dir.exists());
        assert!(archive.join(&first).join("server.db").is_file());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("server.db"), b"y").unwrap();
        let second = set_aside(&dir, &archive).unwrap().unwrap();
        assert_ne!(first, second);
        assert_eq!(archived(&archive).len(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }
}
