// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The server fleet (task 189, `app/docs/server-fleet.md`): many game servers on one host.
//!
//! - `rom-fleet master`, one per host: the registry, the managers' systemd units, the router
//!   (`/s/<name>/…` to each instance, `/ws` and `/status` to the default one), the console API
//!   (`/fleet/api/v1/`), usage figures, versions, the audit and short-lived admin tickets.
//! - `rom-fleet manager --instance <name>`, one per instance: runs its `rom serve` as a child
//!   process, serves that instance's admin page (task 187's files) at `/s/<name>/admin/`, does
//!   the process actions itself and forwards the live ones to the game with its token.
//!
//! Plain threads and blocking sockets; no async runtime. Nothing here touches a simulation.

// pub mod auth;
// pub mod console;
// pub mod game;
// pub mod host;
// pub mod http;
pub mod layout;
// pub mod manager;
// pub mod master;
// pub mod options;
pub mod registry;
// pub mod router;
pub mod secret;
// pub mod systemd;
// pub mod versions;

/// Everything that can go wrong in the fleet.
#[derive(Debug, thiserror::Error)]
pub enum FleetError {
    /// A file or socket failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The registry failed.
    #[error("registry: {0}")]
    Sql(#[from] rusqlite::Error),
    /// The operating system gave no random bytes.
    #[error("random bytes: {0}")]
    Random(String),
    /// A value that cannot be used.
    #[error("{0}")]
    Invalid(String),
    /// No such instance or version.
    #[error("no such instance or version: {0}")]
    NotFound(String),
    /// An action refused in the instance's present state, or by a limit.
    #[error("{0}")]
    Refused(String),
    /// systemd or another command failed.
    #[error("{0}")]
    Command(String),
}

/// Seconds since 1970, UTC.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The date of a day number since 1970 (proleptic Gregorian).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// `2026-11-30T21:05:09Z`.
pub fn utc_text(secs: u64) -> String {
    let secs = secs as i64;
    let (y, m, d) = civil(secs.div_euclid(86_400));
    let t = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        t / 3600,
        t % 3600 / 60,
        t % 60
    )
}

/// `2026-11-30_210509`, for folder names.
pub fn utc_stamp(secs: u64) -> String {
    utc_text(secs)
        .trim_end_matches('Z')
        .replace('T', "_")
        .replace(':', "")
}

/// Now, as [`utc_text`].
pub fn utc_now() -> String {
    utc_text(unix_now())
}

/// A log line on standard output (the unit's journal), with the UTC time.
pub fn log(line: &str) {
    println!("{} {line}", utc_now());
}

/// A fresh folder for a unit test, under the build's target folder.
#[cfg(test)]
pub(crate) fn test_dir(name: &str) -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp/rom-fleet-unit")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("test folder");
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_dates() {
        assert_eq!(utc_text(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_text(1_796_072_709), "2026-11-30T21:05:09Z");
        assert_eq!(utc_stamp(1_796_072_709), "2026-11-30_210509");
        assert_eq!(utc_text(951_782_400), "2000-02-29T00:00:00Z");
    }
}
