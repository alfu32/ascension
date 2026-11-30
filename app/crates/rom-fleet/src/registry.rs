// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The fleet's records, `registry.sqlite` (`docs/server-fleet.md` section 6): the instances,
//! usage samples of each instance and of the host, and the audit of console actions. Only
//! digests of secrets are kept.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::FleetError;
use crate::layout::PORTS;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS instance (
  name        TEXT PRIMARY KEY CHECK (length(name) BETWEEN 1 AND 24),
  port        INTEGER UNIQUE,            -- 7401..7499 (an adopted server keeps its own); NULL when archived
  version     TEXT NOT NULL,
  state       TEXT NOT NULL CHECK (state IN ('running','stopped','archived','failed')),
  memory_max  INTEGER NOT NULL,          -- bytes
  cpu_quota   INTEGER NOT NULL,          -- percent of one core
  public      INTEGER NOT NULL DEFAULT 0,
  title       TEXT NOT NULL DEFAULT '',
  token_hash  TEXT NOT NULL,
  is_default  INTEGER NOT NULL DEFAULT 0,
  external    INTEGER NOT NULL DEFAULT 0, -- adopted: still run by its own service
  strip       INTEGER NOT NULL DEFAULT 0, -- the router takes /s/<name> off (a server at --path /)
  archived_as TEXT,                       -- the folder name under archive/
  created     TEXT NOT NULL,
  updated     TEXT NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS one_default ON instance (is_default) WHERE is_default = 1;
CREATE TABLE IF NOT EXISTS sample (
  name TEXT NOT NULL, at INTEGER NOT NULL, cpu_pct INTEGER, rss INTEGER, disk INTEGER,
  players INTEGER, tick INTEGER
);
CREATE INDEX IF NOT EXISTS sample_at ON sample (name, at);
CREATE TABLE IF NOT EXISTS host_sample (
  at INTEGER NOT NULL, cpu_pct INTEGER, mem_used INTEGER, mem_total INTEGER,
  disk_used INTEGER, disk_total INTEGER, load1 INTEGER
);
CREATE INDEX IF NOT EXISTS host_sample_at ON host_sample (at);
CREATE TABLE IF NOT EXISTS audit (at TEXT NOT NULL, who TEXT NOT NULL, action TEXT NOT NULL,
                                  target TEXT NOT NULL, outcome TEXT NOT NULL);
";

/// An instance's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Its manager runs.
    Running,
    /// Stopped by the owner.
    Stopped,
    /// Removed, its files kept under `archive/`.
    Archived,
    /// Its unit failed.
    Failed,
}

impl State {
    /// The name in the registry.
    pub fn key(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Stopped => "stopped",
            Self::Archived => "archived",
            Self::Failed => "failed",
        }
    }

    fn parse(text: &str) -> Self {
        match text {
            "running" => Self::Running,
            "archived" => Self::Archived,
            "failed" => Self::Failed,
            _ => Self::Stopped,
        }
    }
}

/// One instance's record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    /// `[a-z0-9-]{1,24}`.
    pub name: String,
    /// The game server's port; `None` when archived.
    pub port: Option<u16>,
    /// The game version.
    pub version: String,
    /// Its state.
    pub state: State,
    /// Memory limit, bytes.
    pub memory_max: u64,
    /// Processor limit, percent of one core.
    pub cpu_quota: u32,
    /// Listed at `/s/`.
    pub public: bool,
    /// Shown to players.
    pub title: String,
    /// SHA-256 of the access token, hex.
    pub token_hash: String,
    /// Answers the old `/ws` and `/status`.
    pub is_default: bool,
    /// Adopted, still run by its own service.
    pub external: bool,
    /// The router takes `/s/<name>` off the path.
    pub strip: bool,
    /// Its folder under `archive/` while archived.
    pub archived_as: Option<String>,
    /// UTC, when made.
    pub created: String,
    /// UTC, last changed.
    pub updated: String,
}

impl Instance {
    /// The manager's port.
    pub fn manager_port(&self) -> Option<u16> {
        self.port.map(|p| p + crate::layout::MANAGER_OFFSET)
    }
}

/// One usage sample of an instance.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    /// Unix seconds.
    pub at: i64,
    /// Percent of one core.
    pub cpu_pct: Option<i64>,
    /// Bytes of memory (the unit's cgroup).
    pub rss: Option<i64>,
    /// Bytes on disk.
    pub disk: Option<i64>,
    /// People connected.
    pub players: Option<i64>,
    /// The match's tick.
    pub tick: Option<i64>,
}

/// One usage sample of the host.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostSample {
    /// Unix seconds.
    pub at: i64,
    /// Percent of all cores together (100 = every core busy).
    pub cpu_pct: Option<i64>,
    /// Bytes.
    pub mem_used: Option<i64>,
    /// Bytes.
    pub mem_total: Option<i64>,
    /// Bytes.
    pub disk_used: Option<i64>,
    /// Bytes.
    pub disk_total: Option<i64>,
    /// The one-minute load average, in hundredths.
    pub load1: Option<i64>,
}

/// One bucket of a sparkline.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Spark {
    /// The bucket's start, Unix seconds.
    pub at: i64,
    /// Processor, percent of one core, the bucket's mean.
    pub cpu: Option<i64>,
    /// Memory, bytes, the bucket's peak.
    pub mem: Option<i64>,
    /// People connected, the bucket's peak (instances only).
    pub players: Option<i64>,
}

fn spark_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Spark> {
    Ok(Spark {
        at: r.get(0)?,
        cpu: r.get::<_, Option<f64>>(1)?.map(|c| c.round() as i64),
        mem: r.get(2)?,
        players: r.get(3)?,
    })
}

/// One audit line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AuditLine {
    /// UTC.
    pub at: String,
    /// Who did it.
    pub who: String,
    /// What.
    pub action: String,
    /// On what.
    pub target: String,
    /// `ok` or the reason it was refused.
    pub outcome: String,
}

/// Samples kept at full rate: 24 hours.
pub const FULL_RATE: i64 = 24 * 3600;
/// Samples kept at all: 30 days, one per 5 minutes after the first day.
pub const KEPT: i64 = 30 * 24 * 3600;
/// The thinned rate.
pub const THIN: i64 = 300;

/// The registry.
pub struct Registry {
    conn: Connection,
}

const COLUMNS: &str = "name, port, version, state, memory_max, cpu_quota, public, title, \
                       token_hash, is_default, external, strip, archived_as, created, updated";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Instance> {
    Ok(Instance {
        name: r.get(0)?,
        port: r.get::<_, Option<i64>>(1)?.map(|p| p as u16),
        version: r.get(2)?,
        state: State::parse(&r.get::<_, String>(3)?),
        memory_max: r.get::<_, i64>(4)? as u64,
        cpu_quota: r.get::<_, i64>(5)? as u32,
        public: r.get::<_, i64>(6)? != 0,
        title: r.get(7)?,
        token_hash: r.get(8)?,
        is_default: r.get::<_, i64>(9)? != 0,
        external: r.get::<_, i64>(10)? != 0,
        strip: r.get::<_, i64>(11)? != 0,
        archived_as: r.get(12)?,
        created: r.get(13)?,
        updated: r.get(14)?,
    })
}

impl Registry {
    /// Opens (or makes) the registry file.
    pub fn open(path: &Path) -> Result<Self, FleetError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        Self::with(conn)
    }

    /// A registry in memory (tests).
    pub fn in_memory() -> Result<Self, FleetError> {
        Self::with(Connection::open_in_memory()?)
    }

    fn with(conn: Connection) -> Result<Self, FleetError> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    /// Every instance, by name.
    pub fn instances(&self) -> Result<Vec<Instance>, FleetError> {
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT {COLUMNS} FROM instance ORDER BY name"))?;
        let rows = stmt.query_map([], row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// One instance.
    pub fn instance(&self, name: &str) -> Result<Option<Instance>, FleetError> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM instance WHERE name = ?1"),
                [name],
                row,
            )
            .optional()?)
    }

    /// Adds an instance.
    pub fn insert(&self, i: &Instance) -> Result<(), FleetError> {
        self.conn.execute(
            &format!(
                "INSERT INTO instance ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, \
                 ?10, ?11, ?12, ?13, ?14, ?15)"
            ),
            params![
                i.name,
                i.port.map(i64::from),
                i.version,
                i.state.key(),
                i.memory_max as i64,
                i64::from(i.cpu_quota),
                i64::from(i.public),
                i.title,
                i.token_hash,
                i64::from(i.is_default),
                i64::from(i.external),
                i64::from(i.strip),
                i.archived_as,
                i.created,
                i.updated,
            ],
        )?;
        Ok(())
    }

    /// Writes every field of an instance back.
    pub fn update(&self, i: &Instance) -> Result<(), FleetError> {
        let n = self.conn.execute(
            "UPDATE instance SET port = ?2, version = ?3, state = ?4, memory_max = ?5, \
             cpu_quota = ?6, public = ?7, title = ?8, token_hash = ?9, is_default = ?10, \
             external = ?11, strip = ?12, archived_as = ?13, updated = ?14 WHERE name = ?1",
            params![
                i.name,
                i.port.map(i64::from),
                i.version,
                i.state.key(),
                i.memory_max as i64,
                i64::from(i.cpu_quota),
                i64::from(i.public),
                i.title,
                i.token_hash,
                i64::from(i.is_default),
                i64::from(i.external),
                i64::from(i.strip),
                i.archived_as,
                crate::utc_now(),
            ],
        )?;
        if n == 0 {
            return Err(FleetError::NotFound(i.name.clone()));
        }
        Ok(())
    }

    /// Sets an instance's state.
    pub fn set_state(&self, name: &str, state: State) -> Result<(), FleetError> {
        self.conn.execute(
            "UPDATE instance SET state = ?2, updated = ?3 WHERE name = ?1",
            params![name, state.key(), crate::utc_now()],
        )?;
        Ok(())
    }

    /// Makes `name` the default instance, or none.
    pub fn set_default(&self, name: Option<&str>) -> Result<(), FleetError> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE instance SET is_default = 0 WHERE is_default = 1",
            [],
        )?;
        if let Some(name) = name {
            let n = tx.execute(
                "UPDATE instance SET is_default = 1, updated = ?2 WHERE name = ?1",
                params![name, crate::utc_now()],
            )?;
            if n == 0 {
                return Err(FleetError::NotFound(name.to_owned()));
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Deletes an instance's record and its samples.
    pub fn remove(&self, name: &str) -> Result<(), FleetError> {
        self.conn
            .execute("DELETE FROM instance WHERE name = ?1", [name])?;
        self.conn
            .execute("DELETE FROM sample WHERE name = ?1", [name])?;
        Ok(())
    }

    /// The lowest free game port in 7401–7499.
    pub fn free_port(&self) -> Result<Option<u16>, FleetError> {
        self.free_port_in(PORTS)
    }

    /// The lowest free game port in a range.
    pub fn free_port_in(&self, range: (u16, u16)) -> Result<Option<u16>, FleetError> {
        let used: Vec<u16> = self.instances()?.iter().filter_map(|i| i.port).collect();
        Ok((range.0..=range.1).find(|p| !used.contains(p)))
    }

    /// Adds an instance's sample.
    pub fn add_sample(&self, name: &str, s: &Sample) -> Result<(), FleetError> {
        self.conn.execute(
            "INSERT INTO sample (name, at, cpu_pct, rss, disk, players, tick) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![name, s.at, s.cpu_pct, s.rss, s.disk, s.players, s.tick],
        )?;
        Ok(())
    }

    /// An instance's samples since `since`, oldest first.
    pub fn samples(&self, name: &str, since: i64) -> Result<Vec<Sample>, FleetError> {
        let mut stmt = self.conn.prepare(
            "SELECT at, cpu_pct, rss, disk, players, tick FROM sample \
             WHERE name = ?1 AND at >= ?2 ORDER BY at",
        )?;
        let rows = stmt.query_map(params![name, since], |r| {
            Ok(Sample {
                at: r.get(0)?,
                cpu_pct: r.get(1)?,
                rss: r.get(2)?,
                disk: r.get(3)?,
                players: r.get(4)?,
                tick: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// An instance's latest sample.
    pub fn latest_sample(&self, name: &str) -> Result<Option<Sample>, FleetError> {
        Ok(self
            .conn
            .query_row(
                "SELECT at, cpu_pct, rss, disk, players, tick FROM sample \
                 WHERE name = ?1 ORDER BY at DESC LIMIT 1",
                [name],
                |r| {
                    Ok(Sample {
                        at: r.get(0)?,
                        cpu_pct: r.get(1)?,
                        rss: r.get(2)?,
                        disk: r.get(3)?,
                        players: r.get(4)?,
                        tick: r.get(5)?,
                    })
                },
            )
            .optional()?)
    }

    /// An instance's samples since `since` in buckets of `bucket` seconds, for the console's
    /// sparklines: the processor's mean and the memory's peak in each.
    pub fn spark(&self, name: &str, since: i64, bucket: i64) -> Result<Vec<Spark>, FleetError> {
        let mut stmt = self.conn.prepare(
            "SELECT at / ?3 * ?3, avg(cpu_pct), max(rss), max(players) FROM sample \
             WHERE name = ?1 AND at >= ?2 GROUP BY 1 ORDER BY 1",
        )?;
        let rows = stmt.query_map(params![name, since, bucket.max(1)], spark_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The host's samples as [`Registry::spark`]: processor mean, memory used at its peak.
    pub fn host_spark(&self, since: i64, bucket: i64) -> Result<Vec<Spark>, FleetError> {
        let mut stmt = self.conn.prepare(
            "SELECT at / ?2 * ?2, avg(cpu_pct), max(mem_used), NULL FROM host_sample \
             WHERE at >= ?1 GROUP BY 1 ORDER BY 1",
        )?;
        let rows = stmt.query_map(params![since, bucket.max(1)], spark_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Adds a host sample.
    pub fn add_host_sample(&self, s: &HostSample) -> Result<(), FleetError> {
        self.conn.execute(
            "INSERT INTO host_sample (at, cpu_pct, mem_used, mem_total, disk_used, disk_total, \
             load1) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                s.at,
                s.cpu_pct,
                s.mem_used,
                s.mem_total,
                s.disk_used,
                s.disk_total,
                s.load1
            ],
        )?;
        Ok(())
    }

    /// The host's samples since `since`, oldest first.
    pub fn host_samples(&self, since: i64) -> Result<Vec<HostSample>, FleetError> {
        let mut stmt = self.conn.prepare(
            "SELECT at, cpu_pct, mem_used, mem_total, disk_used, disk_total, load1 \
             FROM host_sample WHERE at >= ?1 ORDER BY at",
        )?;
        let rows = stmt.query_map([since], |r| {
            Ok(HostSample {
                at: r.get(0)?,
                cpu_pct: r.get(1)?,
                mem_used: r.get(2)?,
                mem_total: r.get(3)?,
                disk_used: r.get(4)?,
                disk_total: r.get(5)?,
                load1: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Keeps every sample of the last 24 hours, one per 5 minutes up to 30 days, and none
    /// older.
    pub fn prune(&self, now: i64) -> Result<(), FleetError> {
        let (day, month) = (now - FULL_RATE, now - KEPT);
        for table in ["sample", "host_sample"] {
            self.conn.execute(
                &format!("DELETE FROM {table} WHERE at < ?1 OR (at < ?2 AND at % ?3 >= 10)"),
                params![month, day, THIN],
            )?;
        }
        Ok(())
    }

    /// Records a console action.
    pub fn audit(
        &self,
        who: &str,
        action: &str,
        target: &str,
        outcome: &str,
    ) -> Result<(), FleetError> {
        self.conn.execute(
            "INSERT INTO audit (at, who, action, target, outcome) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![crate::utc_now(), who, action, target, outcome],
        )?;
        Ok(())
    }

    /// The last `n` audit lines, newest first.
    pub fn audit_lines(&self, n: usize) -> Result<Vec<AuditLine>, FleetError> {
        let mut stmt = self.conn.prepare(
            "SELECT at, who, action, target, outcome FROM audit ORDER BY rowid DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([n as i64], |r| {
            Ok(AuditLine {
                at: r.get(0)?,
                who: r.get(1)?,
                action: r.get(2)?,
                target: r.get(3)?,
                outcome: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn instance(name: &str, port: u16) -> Instance {
        Instance {
            name: name.into(),
            port: Some(port),
            version: "0.166.0".into(),
            state: State::Running,
            memory_max: crate::layout::DEFAULT_MEMORY,
            cpu_quota: 100,
            public: false,
            title: String::new(),
            token_hash: "00".repeat(32),
            is_default: false,
            external: false,
            strip: false,
            archived_as: None,
            created: crate::utc_now(),
            updated: crate::utc_now(),
        }
    }

    #[test]
    fn instances_ports_and_the_default() {
        let r = Registry::in_memory().unwrap();
        assert_eq!(r.free_port().unwrap(), Some(7401));
        r.insert(&instance("alpha", 7401)).unwrap();
        r.insert(&instance("beta", 7402)).unwrap();
        assert_eq!(r.free_port().unwrap(), Some(7403));
        // Ports and names are unique.
        assert!(r.insert(&instance("gamma", 7401)).is_err());
        assert!(r.insert(&instance("alpha", 7403)).is_err());
        r.set_default(Some("alpha")).unwrap();
        r.set_default(Some("beta")).unwrap();
        let defaults: Vec<String> = r
            .instances()
            .unwrap()
            .into_iter()
            .filter(|i| i.is_default)
            .map(|i| i.name)
            .collect();
        assert_eq!(defaults, ["beta"]);
        // The index holds even against a direct write.
        assert!(
            r.conn
                .execute(
                    "UPDATE instance SET is_default = 1 WHERE name = 'alpha'",
                    []
                )
                .is_err()
        );
        r.set_default(None).unwrap();
        assert!(r.instances().unwrap().iter().all(|i| !i.is_default));
        // An archived instance frees its port and keeps its name.
        let mut a = r.instance("alpha").unwrap().unwrap();
        a.port = None;
        a.state = State::Archived;
        r.update(&a).unwrap();
        assert_eq!(r.free_port().unwrap(), Some(7401));
        let mut b = r.instance("beta").unwrap().unwrap();
        b.port = None;
        b.state = State::Archived;
        r.update(&b).unwrap();
        assert!(r.insert(&instance("alpha", 7401)).is_err());
    }

    #[test]
    fn samples_are_thinned_after_a_day_and_dropped_after_thirty() {
        let r = Registry::in_memory().unwrap();
        let now = 100 * 24 * 3600;
        for at in (now - 40 * 24 * 3600..=now).step_by(10) {
            if at % 3600 == 0 || at > now - 3600 {
                r.add_sample(
                    "a",
                    &Sample {
                        at,
                        ..Sample::default()
                    },
                )
                .unwrap();
            }
        }
        for at in [now - 2 * 24 * 3600, now - 2 * 24 * 3600 + 10] {
            r.add_host_sample(&HostSample {
                at,
                ..HostSample::default()
            })
            .unwrap();
        }
        r.prune(now).unwrap();
        let kept = r.samples("a", 0).unwrap();
        assert!(kept.iter().all(|s| s.at >= now - KEPT));
        assert!(
            kept.iter()
                .filter(|s| s.at < now - FULL_RATE)
                .all(|s| s.at % THIN == 0)
        );
        assert_eq!(kept.iter().filter(|s| s.at > now - 3600).count(), 360);
        assert_eq!(r.host_samples(0).unwrap().len(), 1);
    }

    #[test]
    fn sparklines_take_the_mean_processor_and_the_peak_memory() {
        let r = Registry::in_memory().unwrap();
        for (at, cpu, rss) in [(900, 10, 5), (910, 30, 9), (1800, 50, 7), (100, 99, 99)] {
            r.add_sample(
                "a",
                &Sample {
                    at,
                    cpu_pct: Some(cpu),
                    rss: Some(rss),
                    players: Some(1),
                    ..Sample::default()
                },
            )
            .unwrap();
        }
        let spark = r.spark("a", 900, 900).unwrap();
        assert_eq!(spark.len(), 2);
        assert_eq!(
            (spark[0].at, spark[0].cpu, spark[0].mem),
            (900, Some(20), Some(9))
        );
        assert_eq!(
            (spark[1].at, spark[1].cpu, spark[1].mem),
            (1800, Some(50), Some(7))
        );
        r.add_host_sample(&HostSample {
            at: 1000,
            cpu_pct: Some(40),
            mem_used: Some(3),
            ..HostSample::default()
        })
        .unwrap();
        let host = r.host_spark(0, 900).unwrap();
        assert_eq!(
            (host[0].at, host[0].cpu, host[0].mem),
            (900, Some(40), Some(3))
        );
        assert!(r.spark("b", 0, 900).unwrap().is_empty());
    }

    #[test]
    fn the_audit_keeps_the_newest_first() {
        let r = Registry::in_memory().unwrap();
        r.audit("owner", "create", "alpha", "ok").unwrap();
        r.audit("owner", "stop", "alpha", "ok").unwrap();
        let lines = r.audit_lines(500).unwrap();
        assert_eq!(lines[0].action, "stop");
        assert_eq!(lines.len(), 2);
    }
}
