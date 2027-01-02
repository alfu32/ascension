// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! A server's state folder: `server.db` (SQLite: key and seat-token digests, seats, the match
//! setup, the current save's name; task 263: the admission mode, the join password's salted
//! digest, bans, and salted digests of the network addresses of seats held and of bans; task
//! 264: suspensions) and `saves/`. It is the server's own bookkeeping, not the game database: no rules or simulation
//! state live here.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use crate::NetError;
use crate::keys;
use crate::protocol::AwayAdviser;

const TABLES: &str = "
CREATE TABLE IF NOT EXISTS net_key (
    digest TEXT PRIMARY KEY,
    created INTEGER NOT NULL,
    used INTEGER,
    host INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS net_seat (
    seat INTEGER PRIMARY KEY,
    token_digest TEXT,
    name TEXT NOT NULL,
    host INTEGER NOT NULL DEFAULT 0,
    faction TEXT NOT NULL,
    human INTEGER NOT NULL,
    spec TEXT NOT NULL,
    away_since INTEGER,
    former_digest TEXT,
    former_name TEXT NOT NULL DEFAULT '',
    former_host INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS net_match (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    setup TEXT NOT NULL,
    started INTEGER NOT NULL,
    save TEXT,
    tick INTEGER NOT NULL DEFAULT 0,
    speed INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS net_setting (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS net_ban (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    token_digest TEXT,
    address_digest TEXT,
    name TEXT NOT NULL DEFAULT '',
    reason TEXT NOT NULL DEFAULT '',
    created INTEGER NOT NULL,
    until INTEGER
);
CREATE TABLE IF NOT EXISTS net_suspension (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    token_digest TEXT,
    address_digest TEXT,
    name TEXT NOT NULL DEFAULT '',
    reason TEXT NOT NULL DEFAULT '',
    created INTEGER NOT NULL,
    until INTEGER
);
";

/// The setting that keeps the salt of address and password digests (task 263).
const SALT: &str = "salt";
/// The setting that keeps the join password's salted digest (task 263).
const JOIN_PASSWORD: &str = "join_password";
/// The fewest characters of a join password.
pub const PASSWORD_MIN: usize = 6;
/// The most bytes of a join password.
pub const PASSWORD_MAX: usize = 256;

/// The state folder's database.
pub struct StateDb {
    conn: Connection,
    dir: PathBuf,
}

/// What a key admits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyCheck {
    /// Unused: it admits one person (a host when `host`).
    Fresh {
        /// The key also makes its seat the host.
        host: bool,
    },
    /// Used already.
    Used,
    /// Never issued.
    Unknown,
}

/// Unused and used keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeyCounts {
    /// Keys nobody has used yet.
    pub unused: u64,
    /// Keys that admitted someone.
    pub used: u64,
}

/// A seat as the state database keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatRow {
    /// The seat.
    pub seat: u32,
    /// Its person's token digest; none while nobody holds it.
    pub token_digest: Option<String>,
    /// Its person's name.
    pub name: String,
    /// May start and set the speed.
    pub host: bool,
    /// The faction's key.
    pub faction: String,
    /// A person's seat (a computer holds it while nobody does).
    pub human: bool,
    /// The computer player's `profile:difficulty` for it.
    pub spec: String,
    /// The leader's tick when its person's connection dropped (task 238); none while connected
    /// or held by nobody.
    pub away_since: Option<u64>,
    /// A drop-in match (task 238): the token digest of the person who gave up the seat or had it
    /// freed; their token takes it back while nobody holds it.
    pub former_digest: Option<String>,
    /// That person's name.
    pub former_name: String,
    /// Whether that person was the host.
    pub former_host: bool,
    /// The salted digest of the network address its person was admitted from (task 263): kept
    /// while they hold the seat, for the limit of slots per address; never the address.
    pub address_digest: Option<String>,
    /// An open world (task 261): what the server's adviser runs for its person while they are
    /// away.
    pub adviser: AwayAdviser,
}

/// The match as the state database keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchRow {
    /// The `MatchSetup`, as JSON.
    pub setup: String,
    /// Whether the match has started.
    pub started: bool,
    /// The latest save's file name in `saves/`.
    pub save: Option<String>,
    /// The tick of that save.
    pub tick: u64,
    /// Percent of 20 ticks a second.
    pub speed: u32,
    /// How strangers are admitted (task 263): `key`, `open` or `password`.
    pub admission: String,
}

/// A ban as the admin sees it (task 263): never its digests.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Ban {
    /// Its number, to lift it.
    pub id: i64,
    /// The name the banned person played under.
    pub name: String,
    /// The admin's reason; empty for none.
    pub reason: String,
    /// When it was made, in Unix seconds.
    pub created: i64,
    /// When it ends, in Unix seconds; `None` for never.
    pub until: Option<i64>,
}

/// What a new ban withdraws (task 263): the seat token's and the address's digests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewBan {
    /// The seat token's digest.
    pub token_digest: Option<String>,
    /// The network address's salted digest.
    pub address_digest: Option<String>,
    /// The name the person played under.
    pub name: String,
    /// The admin's reason.
    pub reason: String,
    /// How long it lasts; `None` for ever.
    pub length: Option<Duration>,
}

/// A suspension as the admin sees it (task 264): never its digests.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Suspension {
    /// Its number, to lift it.
    pub id: i64,
    /// The name the suspended person played under.
    pub name: String,
    /// The admin's reason; empty for none.
    pub reason: String,
    /// When it was made, in Unix seconds.
    pub created: i64,
    /// When it ends, in Unix seconds; `None` until lifted.
    pub until: Option<i64>,
    /// The seat token's digest of the person it holds.
    #[serde(skip)]
    pub(crate) token_digest: Option<String>,
}

/// Unix seconds now.
pub fn unix_now() -> i64 {
    now()
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs() as i64
}

impl StateDb {
    /// Opens (making it if needed) the state folder `dir`, its `saves/` and `server.db`.
    pub fn open(dir: &Path) -> Result<Self, NetError> {
        std::fs::create_dir_all(dir.join("saves"))?;
        let conn = Connection::open(dir.join("server.db"))?;
        // `rom keys add` writes while the server runs.
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch(TABLES)?;
        // Task 238's, 261's and 263's columns, for a folder made before them.
        for (table, column, kind) in [
            ("net_seat", "away_since", "INTEGER"),
            ("net_seat", "former_digest", "TEXT"),
            ("net_seat", "former_name", "TEXT NOT NULL DEFAULT ''"),
            ("net_seat", "former_host", "INTEGER NOT NULL DEFAULT 0"),
            ("net_seat", "address_digest", "TEXT"),
            ("net_seat", "adviser_civilian", "INTEGER NOT NULL DEFAULT 0"),
            ("net_seat", "adviser_defence", "INTEGER NOT NULL DEFAULT 0"),
            ("net_seat", "adviser_cities", "INTEGER NOT NULL DEFAULT 0"),
            ("net_match", "admission", "TEXT NOT NULL DEFAULT 'key'"),
        ] {
            let present: bool = conn.query_row(
                "SELECT COUNT(*) > 0 FROM pragma_table_info(?1) WHERE name = ?2",
                params![table, column],
                |row| row.get(0),
            )?;
            if !present {
                conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"))?;
            }
        }
        Ok(Self {
            conn,
            dir: dir.to_owned(),
        })
    }

    /// The state folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The folder saves go to.
    pub fn saves(&self) -> PathBuf {
        self.dir.join("saves")
    }

    /// Makes `n` new keys, stores their digests and returns them: the only time they are seen.
    pub fn add_keys(&self, n: u32, host: bool) -> Result<Vec<String>, NetError> {
        let mut out = Vec::new();
        for _ in 0..n {
            let key = keys::new_key()?;
            self.conn.execute(
                "INSERT INTO net_key(digest, created, host) VALUES (?1, ?2, ?3)",
                params![keys::digest(&key), now(), host],
            )?;
            out.push(key);
        }
        Ok(out)
    }

    /// Unused and used keys.
    pub fn key_counts(&self) -> Result<KeyCounts, NetError> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) - COUNT(used), COUNT(used) FROM net_key",
            [],
            |row| {
                Ok(KeyCounts {
                    unused: row.get::<_, i64>(0)? as u64,
                    used: row.get::<_, i64>(1)? as u64,
                })
            },
        )?)
    }

    /// Deletes the keys nobody has used yet (lost or exposed ones; the server reads keys at every
    /// `Hello`, so they stop working at once) and returns how many. Used keys stay: their seats
    /// are held by seat tokens, not keys.
    pub fn withdraw_unused_keys(&self) -> Result<usize, NetError> {
        Ok(self
            .conn
            .execute("DELETE FROM net_key WHERE used IS NULL", [])?)
    }

    /// What `key` admits, without using it.
    pub fn check_key(&self, key: &str) -> Result<KeyCheck, NetError> {
        let row: Option<(Option<i64>, bool)> = self
            .conn
            .query_row(
                "SELECT used, host FROM net_key WHERE digest = ?1",
                params![keys::digest(key)],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        Ok(match row {
            None => KeyCheck::Unknown,
            Some((Some(_), _)) => KeyCheck::Used,
            Some((None, host)) => KeyCheck::Fresh { host },
        })
    }

    /// Uses `key`: true when it was unused (and now is used).
    pub fn use_key(&self, key: &str) -> Result<bool, NetError> {
        let changed = self.conn.execute(
            "UPDATE net_key SET used = ?1 WHERE digest = ?2 AND used IS NULL",
            params![now(), keys::digest(key)],
        )?;
        Ok(changed == 1)
    }

    /// Replaces the stored seats.
    pub fn save_seats(&self, seats: &[SeatRow]) -> Result<(), NetError> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM net_seat", [])?;
        for seat in seats {
            tx.execute(
                "INSERT INTO net_seat(seat, token_digest, name, host, faction, human, spec, \
                 away_since, former_digest, former_name, former_host, address_digest, \
                 adviser_civilian, adviser_defence, adviser_cities) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                params![
                    seat.seat,
                    seat.token_digest,
                    seat.name,
                    seat.host,
                    seat.faction,
                    seat.human,
                    seat.spec,
                    seat.away_since.map(|t| t as i64),
                    seat.former_digest,
                    seat.former_name,
                    seat.former_host,
                    seat.address_digest,
                    seat.adviser.civilian,
                    seat.adviser.defence,
                    seat.adviser.new_cities
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The stored seats, in order.
    pub fn seats(&self) -> Result<Vec<SeatRow>, NetError> {
        let mut statement = self.conn.prepare(
            "SELECT seat, token_digest, name, host, faction, human, spec, away_since, \
             former_digest, former_name, former_host, address_digest, adviser_civilian, \
             adviser_defence, adviser_cities FROM net_seat ORDER BY seat",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(SeatRow {
                seat: row.get(0)?,
                token_digest: row.get(1)?,
                name: row.get(2)?,
                host: row.get(3)?,
                faction: row.get(4)?,
                human: row.get(5)?,
                spec: row.get(6)?,
                away_since: row.get::<_, Option<i64>>(7)?.map(|t| t as u64),
                former_digest: row.get(8)?,
                former_name: row.get(9)?,
                former_host: row.get(10)?,
                address_digest: row.get(11)?,
                adviser: AwayAdviser {
                    civilian: row.get(12)?,
                    defence: row.get(13)?,
                    new_cities: row.get(14)?,
                },
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Stores the match.
    pub fn save_match(&self, row: &MatchRow) -> Result<(), NetError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO net_match(id, setup, started, save, tick, speed, admission) \
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                row.setup,
                row.started,
                row.save,
                row.tick as i64,
                row.speed,
                row.admission
            ],
        )?;
        Ok(())
    }

    /// The stored match, if any.
    pub fn match_row(&self) -> Result<Option<MatchRow>, NetError> {
        Ok(self
            .conn
            .query_row(
                "SELECT setup, started, save, tick, speed, admission FROM net_match WHERE id = 1",
                [],
                |row| {
                    Ok(MatchRow {
                        setup: row.get(0)?,
                        started: row.get(1)?,
                        save: row.get(2)?,
                        tick: row.get::<_, i64>(3)? as u64,
                        speed: row.get(4)?,
                        admission: row.get(5)?,
                    })
                },
            )
            .optional()?)
    }

    /// Forgets the match and its seats (a new match in this folder); keys, bans, the salt and
    /// the join password stay.
    pub fn clear_match(&self) -> Result<(), NetError> {
        self.conn
            .execute_batch("DELETE FROM net_match; DELETE FROM net_seat;")?;
        Ok(())
    }

    fn setting(&self, key: &str) -> Result<Option<String>, NetError> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM net_setting WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?)
    }

    fn set_setting(&self, key: &str, value: &str) -> Result<(), NetError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO net_setting(key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
        Ok(())
    }

    /// The folder's salt (task 263): 32 random bytes from the operating system, made the first
    /// time and kept, so a digest made today is found tomorrow.
    pub fn salt(&self) -> Result<Vec<u8>, NetError> {
        if let Some(hex) = self.setting(SALT)?
            && let Some(bytes) = keys::from_hex(&hex)
        {
            return Ok(bytes);
        }
        let mut bytes = vec![0_u8; 32];
        getrandom::fill(&mut bytes).map_err(|e| NetError::Random(e.to_string()))?;
        self.set_setting(SALT, &keys::hex(&bytes))?;
        Ok(bytes)
    }

    /// Sets the join password of a password server (task 263): only its salted digest is kept.
    pub fn set_join_password(&self, password: &str) -> Result<(), NetError> {
        let password = password.trim_end_matches(['\r', '\n']);
        if password.chars().count() < PASSWORD_MIN || password.len() > PASSWORD_MAX {
            return Err(NetError::Match(format!(
                "a join password has {PASSWORD_MIN} to {PASSWORD_MAX} characters"
            )));
        }
        let salt = self.salt()?;
        self.set_setting(
            JOIN_PASSWORD,
            &keys::salted_digest(&salt, password.as_bytes()),
        )
    }

    /// Whether a join password is set.
    pub fn has_join_password(&self) -> Result<bool, NetError> {
        Ok(self.setting(JOIN_PASSWORD)?.is_some())
    }

    /// Whether `given` is the join password, compared in constant time; `None` while none is
    /// set.
    pub fn join_password_matches(&self, given: &str) -> Result<Option<bool>, NetError> {
        let Some(stored) = self.setting(JOIN_PASSWORD)? else {
            return Ok(None);
        };
        if given.len() > PASSWORD_MAX {
            return Ok(Some(false));
        }
        let salt = self.salt()?;
        let digest = keys::salted_digest(&salt, given.as_bytes());
        Ok(Some(keys::same_text(&digest, &stored)))
    }

    /// The salted digest of a network address (task 263): a lookup works, the address cannot
    /// be read back.
    pub fn address_digest(&self, ip: IpAddr) -> Result<String, NetError> {
        Ok(keys::address_digest(&self.salt()?, ip))
    }

    /// Records a ban and returns its number.
    pub fn add_ban(&self, ban: &NewBan) -> Result<i64, NetError> {
        let created = now();
        let until = ban
            .length
            .map(|d| created.saturating_add(d.as_secs().min(i64::MAX as u64) as i64));
        self.conn.execute(
            "INSERT INTO net_ban(token_digest, address_digest, name, reason, created, until) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                ban.token_digest,
                ban.address_digest,
                ban.name,
                ban.reason,
                created,
                until
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Forgets the bans that have run out: their digests are not kept a moment longer.
    fn prune_bans(&self) -> Result<(), NetError> {
        self.conn.execute(
            "DELETE FROM net_ban WHERE until IS NOT NULL AND until <= ?1",
            params![now()],
        )?;
        Ok(())
    }

    /// The bans in force, oldest first.
    pub fn bans(&self) -> Result<Vec<Ban>, NetError> {
        self.prune_bans()?;
        let mut statement = self
            .conn
            .prepare("SELECT id, name, reason, created, until FROM net_ban ORDER BY id")?;
        let rows = statement.query_map([], |row| {
            Ok(Ban {
                id: row.get(0)?,
                name: row.get(1)?,
                reason: row.get(2)?,
                created: row.get(3)?,
                until: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The ban in force on this seat token's digest or this address's digest, if any.
    pub fn ban_on(
        &self,
        token_digest: Option<&str>,
        address_digest: &str,
    ) -> Result<Option<Ban>, NetError> {
        self.prune_bans()?;
        Ok(self
            .conn
            .query_row(
                "SELECT id, name, reason, created, until FROM net_ban \
                 WHERE address_digest = ?1 OR (?2 IS NOT NULL AND token_digest = ?2) \
                 ORDER BY until IS NOT NULL, until DESC LIMIT 1",
                params![address_digest, token_digest],
                |row| {
                    Ok(Ban {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        reason: row.get(2)?,
                        created: row.get(3)?,
                        until: row.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    /// Lifts a ban; false when there is none with that number.
    pub fn remove_ban(&self, id: i64) -> Result<bool, NetError> {
        Ok(self
            .conn
            .execute("DELETE FROM net_ban WHERE id = ?1", params![id])?
            == 1)
    }

    /// Lifts every ban; returns how many.
    pub fn remove_all_bans(&self) -> Result<usize, NetError> {
        Ok(self.conn.execute("DELETE FROM net_ban", [])?)
    }

    /// Records a suspension (task 264; the same fields as a ban) and returns its number.
    pub fn add_suspension(&self, suspension: &NewBan) -> Result<i64, NetError> {
        let created = now();
        let until = suspension
            .length
            .map(|d| created.saturating_add(d.as_secs().min(i64::MAX as u64) as i64));
        self.conn.execute(
            "INSERT INTO net_suspension(token_digest, address_digest, name, reason, created, \
             until) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                suspension.token_digest,
                suspension.address_digest,
                suspension.name,
                suspension.reason,
                created,
                until
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Forgets the suspensions that have run out.
    fn prune_suspensions(&self) -> Result<(), NetError> {
        self.conn.execute(
            "DELETE FROM net_suspension WHERE until IS NOT NULL AND until <= ?1",
            params![now()],
        )?;
        Ok(())
    }

    /// The suspensions in force, oldest first (task 264).
    pub fn suspensions(&self) -> Result<Vec<Suspension>, NetError> {
        self.prune_suspensions()?;
        let mut statement = self.conn.prepare(
            "SELECT id, name, reason, created, until, token_digest FROM net_suspension ORDER BY id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Suspension {
                id: row.get(0)?,
                name: row.get(1)?,
                reason: row.get(2)?,
                created: row.get(3)?,
                until: row.get(4)?,
                token_digest: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Lifts a suspension; false when there is none with that number.
    pub fn remove_suspension(&self, id: i64) -> Result<bool, NetError> {
        Ok(self
            .conn
            .execute("DELETE FROM net_suspension WHERE id = ?1", params![id])?
            == 1)
    }

    /// Lifts every suspension; returns how many.
    pub fn remove_all_suspensions(&self) -> Result<usize, NetError> {
        Ok(self.conn.execute("DELETE FROM net_suspension", [])?)
    }

    /// A new person admitted from `address_digest` with the seat token `token_digest` takes
    /// over the suspensions made from that address whose token nobody in this match holds (a
    /// suspension carried over from an earlier match, task 264). Returns whether any did.
    pub fn rebind_suspensions(
        &self,
        address_digest: &str,
        token_digest: &str,
        held: &[&str],
    ) -> Result<bool, NetError> {
        self.prune_suspensions()?;
        let mut statement = self.conn.prepare(
            "SELECT id, token_digest FROM net_suspension WHERE address_digest = ?1 ORDER BY id",
        )?;
        let rows: Vec<(i64, Option<String>)> = statement
            .query_map(params![address_digest], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<Result<_, _>>()?;
        let mut any = false;
        for (id, token) in rows {
            if token.as_deref().is_some_and(|t| held.contains(&t)) {
                continue;
            }
            self.conn.execute(
                "UPDATE net_suspension SET token_digest = ?1 WHERE id = ?2",
                params![token_digest, id],
            )?;
            any = true;
        }
        Ok(any)
    }

    /// Copies the salt, the join password, the bans and the suspensions in force into another
    /// state folder's database (a new match set up from the admin page, which starts a fresh
    /// folder): they outlive the match.
    pub fn carry_over(&self, to: &StateDb) -> Result<(), NetError> {
        self.prune_bans()?;
        self.prune_suspensions()?;
        for key in [SALT, JOIN_PASSWORD] {
            if let Some(value) = self.setting(key)? {
                to.set_setting(key, &value)?;
            }
        }
        let mut statement = self.conn.prepare(
            "SELECT token_digest, address_digest, name, reason, created, until FROM net_ban",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, Option<i64>>(5)?,
            ))
        })?;
        for row in rows {
            let (token, address, name, reason, created, until) = row?;
            to.conn.execute(
                "INSERT INTO net_ban(token_digest, address_digest, name, reason, created, until) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![token, address, name, reason, created, until],
            )?;
        }
        // Task 264: suspensions, taken over by their person's next seat from the same address.
        let mut statement = self.conn.prepare(
            "SELECT token_digest, address_digest, name, reason, created, until \
             FROM net_suspension ORDER BY id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, Option<i64>>(5)?,
            ))
        })?;
        for row in rows {
            let (token, address, name, reason, created, until) = row?;
            to.conn.execute(
                "INSERT INTO net_suspension(token_digest, address_digest, name, reason, \
                 created, until) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![token, address, name, reason, created, until],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rom-net-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_key_is_used_once_and_only_its_digest_is_stored() {
        let dir = folder("keys");
        let db = StateDb::open(&dir).unwrap();
        let keys = db.add_keys(2, false).unwrap();
        assert_eq!(db.key_counts().unwrap(), KeyCounts { unused: 2, used: 0 });
        assert_eq!(
            db.check_key(&keys[0]).unwrap(),
            KeyCheck::Fresh { host: false }
        );
        assert!(db.use_key(&keys[0].to_lowercase()).unwrap());
        assert!(!db.use_key(&keys[0]).unwrap());
        assert_eq!(db.check_key(&keys[0]).unwrap(), KeyCheck::Used);
        assert_eq!(db.check_key("NOPE").unwrap(), KeyCheck::Unknown);
        assert_eq!(db.key_counts().unwrap(), KeyCounts { unused: 1, used: 1 });
        assert_eq!(db.withdraw_unused_keys().unwrap(), 1);
        assert_eq!(db.key_counts().unwrap(), KeyCounts { unused: 0, used: 1 });
        assert_eq!(db.check_key(&keys[1]).unwrap(), KeyCheck::Unknown);
        let host = db.add_keys(1, true).unwrap();
        assert_eq!(
            db.check_key(&host[0]).unwrap(),
            KeyCheck::Fresh { host: true }
        );
        // A second connection (another process: `rom keys add`) sees and adds keys.
        let other = StateDb::open(&dir).unwrap();
        other.add_keys(1, false).unwrap();
        assert_eq!(db.key_counts().unwrap().unused, 2);
        let stored: String = db
            .conn
            .query_row("SELECT group_concat(digest) FROM net_key", [], |r| r.get(0))
            .unwrap();
        assert!(!stored.contains(&keys::normalise(&keys[1])));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_folder_from_before_task_238_gains_the_seat_columns() {
        let dir = folder("old-seats");
        std::fs::create_dir_all(&dir).unwrap();
        let old = Connection::open(dir.join("server.db")).unwrap();
        old.execute_batch(
            "CREATE TABLE net_seat (seat INTEGER PRIMARY KEY, token_digest TEXT, \
             name TEXT NOT NULL, host INTEGER NOT NULL DEFAULT 0, faction TEXT NOT NULL, \
             human INTEGER NOT NULL, spec TEXT NOT NULL); \
             INSERT INTO net_seat VALUES (0, 'abc', 'Ada', 0, 'nation.a', 1, 'balanced:moderate');",
        )
        .unwrap();
        drop(old);
        let db = StateDb::open(&dir).unwrap();
        let seats = db.seats().unwrap();
        assert_eq!(seats.len(), 1);
        assert_eq!(
            (seats[0].away_since, seats[0].former_digest.clone()),
            (None, None)
        );
        drop(db);
        // Opening it again changes nothing.
        StateDb::open(&dir).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bans_the_password_and_address_digests_keep_no_address_or_password() {
        let dir = folder("bans");
        let db = StateDb::open(&dir).unwrap();
        let ip: IpAddr = "203.0.113.7".parse().unwrap();
        let digest = db.address_digest(ip).unwrap();
        // The same address gives the same digest, also once the folder is opened again; an
        // IPv4 address seen as IPv6 is the same address.
        assert_eq!(digest, db.address_digest(ip).unwrap());
        let mapped: IpAddr = "::ffff:203.0.113.7".parse().unwrap();
        assert_eq!(digest, db.address_digest(mapped).unwrap());
        assert_ne!(
            digest,
            db.address_digest("203.0.113.8".parse().unwrap()).unwrap()
        );
        assert!(!digest.contains("203"));
        // Another folder has another salt.
        let other_dir = folder("bans-other");
        let other = StateDb::open(&other_dir).unwrap();
        assert_ne!(digest, other.address_digest(ip).unwrap());
        // The join password: none, then a digest only.
        assert_eq!(db.join_password_matches("secret-1").unwrap(), None);
        assert!(db.set_join_password("short").is_err());
        db.set_join_password("secret-1\n").unwrap();
        assert_eq!(db.join_password_matches("secret-1").unwrap(), Some(true));
        assert_eq!(db.join_password_matches("secret-2").unwrap(), Some(false));
        let stored: String = db
            .conn
            .query_row("SELECT group_concat(value) FROM net_setting", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(!stored.contains("secret"));
        // Bans: by token or by address; a ban that ran out is forgotten.
        let id = db
            .add_ban(&NewBan {
                token_digest: Some("tok".into()),
                address_digest: Some(digest.clone()),
                name: "Mallory".into(),
                reason: "griefing".into(),
                length: None,
            })
            .unwrap();
        db.add_ban(&NewBan {
            token_digest: Some("old".into()),
            address_digest: None,
            name: "Old".into(),
            reason: String::new(),
            length: Some(Duration::ZERO),
        })
        .unwrap();
        assert_eq!(db.bans().unwrap().len(), 1, "the one that ran out is gone");
        assert_eq!(db.ban_on(None, &digest).unwrap().unwrap().id, id);
        assert_eq!(db.ban_on(Some("tok"), "elsewhere").unwrap().unwrap().id, id);
        assert_eq!(db.ban_on(Some("old"), "elsewhere").unwrap(), None);
        assert_eq!(db.ban_on(None, "elsewhere").unwrap(), None);
        // A new match's fresh folder keeps the salt, the password and the bans.
        db.carry_over(&other).unwrap();
        assert_eq!(other.address_digest(ip).unwrap(), digest);
        assert_eq!(other.join_password_matches("secret-1").unwrap(), Some(true));
        assert_eq!(other.bans().unwrap().len(), 1);
        assert!(db.remove_ban(id).unwrap());
        assert!(!db.remove_ban(id).unwrap());
        assert_eq!(db.ban_on(None, &digest).unwrap(), None);
        assert_eq!(other.remove_all_bans().unwrap(), 1);
        drop((db, other));
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(other_dir).unwrap();
    }

    #[test]
    fn suspensions_end_by_themselves_carry_over_and_pass_to_the_next_seat() {
        let dir = folder("suspensions");
        let db = StateDb::open(&dir).unwrap();
        let suspension = |token: &str, address: &str, length| NewBan {
            token_digest: Some(token.into()),
            address_digest: Some(address.into()),
            name: "Mallory".into(),
            reason: "spamming chat".into(),
            length,
        };
        let id = db
            .add_suspension(&suspension("tok", "addr", Some(Duration::from_secs(3_600))))
            .unwrap();
        db.add_suspension(&suspension("old", "addr", Some(Duration::ZERO)))
            .unwrap();
        let kept = db.suspensions().unwrap();
        assert_eq!(kept.len(), 1, "the one that ran out is gone");
        assert_eq!((kept[0].id, kept[0].reason.as_str()), (id, "spamming chat"));
        assert_eq!(kept[0].until, Some(kept[0].created + 3_600));
        assert_eq!(kept[0].token_digest.as_deref(), Some("tok"));
        // The digest never leaves the server.
        let json = serde_json::to_string(&kept[0]).unwrap();
        assert!(!json.contains("tok"), "{json}");
        // A new match's fresh folder keeps it; there the next person from the address takes it
        // over, unless the old token is still held.
        let other_dir = folder("suspensions-other");
        let other = StateDb::open(&other_dir).unwrap();
        db.carry_over(&other).unwrap();
        assert!(!other.rebind_suspensions("addr", "new", &["tok"]).unwrap());
        assert!(!other.rebind_suspensions("elsewhere", "new", &[]).unwrap());
        assert!(other.rebind_suspensions("addr", "new", &[]).unwrap());
        let moved = other.suspensions().unwrap();
        assert_eq!(moved[0].token_digest.as_deref(), Some("new"));
        // Lifted one by one or all at once.
        assert!(db.remove_suspension(id).unwrap());
        assert!(!db.remove_suspension(id).unwrap());
        assert_eq!(other.remove_all_suspensions().unwrap(), 1);
        assert!(other.suspensions().unwrap().is_empty());
        drop((db, other));
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(other_dir).unwrap();
    }

    #[test]
    fn seats_and_the_match_are_kept() {
        let dir = folder("seats");
        let db = StateDb::open(&dir).unwrap();
        assert_eq!(db.match_row().unwrap(), None);
        let seats = vec![
            SeatRow {
                seat: 0,
                token_digest: Some("abc".into()),
                name: "Ada".into(),
                host: true,
                faction: "nation.a".into(),
                human: true,
                spec: "balanced:moderate".into(),
                away_since: Some(36_500),
                former_digest: Some("def".into()),
                former_name: "Bo".into(),
                former_host: false,
                address_digest: Some("ad".into()),
                adviser: AwayAdviser {
                    civilian: true,
                    defence: false,
                    new_cities: true,
                },
            },
            SeatRow {
                seat: 1,
                token_digest: None,
                name: String::new(),
                host: false,
                faction: "nation.b".into(),
                human: false,
                spec: "builder:tough".into(),
                away_since: None,
                former_digest: None,
                former_name: String::new(),
                former_host: false,
                address_digest: None,
                adviser: AwayAdviser::default(),
            },
        ];
        db.save_seats(&seats).unwrap();
        let row = MatchRow {
            setup: "{}".into(),
            started: true,
            save: Some("autosave.rom".into()),
            tick: 1200,
            speed: 150,
            admission: "open".into(),
        };
        db.save_match(&row).unwrap();
        drop(db);
        let db = StateDb::open(&dir).unwrap();
        assert_eq!(db.seats().unwrap(), seats);
        assert_eq!(db.match_row().unwrap(), Some(row));
        db.clear_match().unwrap();
        assert!(db.seats().unwrap().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
