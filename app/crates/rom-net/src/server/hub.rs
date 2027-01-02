// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The hub: the one thread that owns the lobby, the seats, the connections' queues and the
//! leader. Every event is handled here in arrival order, and the match steps here between
//! events, so nothing is shared and nothing races.

use std::collections::{BTreeMap, VecDeque};
use std::net::IpAddr;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rom_match::{Input, MatchCore, Spec, save_match};
use rom_rules::Rules;
use rom_save::MatchInfo;
use rom_sim::{Command, PlayerId};
use serde::{Deserialize, Serialize};
use tungstenite::{Bytes, Message};

use super::{Admission, DisconnectPolicy, Event, MatchPlan, NewMatch, Operator, ServerConfig};
use crate::NetError;
use crate::adviser::{AwayAdvisers, AwaySeat};
use crate::keys;
use crate::protocol::{
    AwayAdviser, CHAT_LIMIT, Channel, ClientMessage, FreeSeat, HASH_EVERY, Lobby, MatchSetup,
    PROTOCOL, RefuseReason, SeatInfo, SeatKind, SeatPlayer, SeatState, ServerMessage, VERSION,
    encode, turn,
};
use crate::state::{Ban, KeyCheck, KeyCounts, MatchRow, NewBan, SeatRow, StateDb, Suspension};
use crate::transport::Out;

/// Hashes the leader keeps for comparison (one every [`HASH_EVERY`] ticks).
const HASHES_KEPT: usize = 64;

/// Ticks the leader may run back to back to catch up before it gives up the lost time.
const CATCH_UP: u32 = 20;

/// Ticks the server's recent tick times cover (task 262): one game minute.
const PERF_WINDOW: usize = 1_200;

/// The least time between two snapshots a client asks for.
const SNAPSHOT_GAP: Duration = Duration::from_secs(5);

/// The setting a save carries the match's setup under.
const SETUP_SETTING: &str = "net.setup";

/// The longest name a person may play under on an open or password server (task 263).
const NAME_LIMIT: usize = 24;
/// Names nobody may take on an open or password server, case ignored (task 263).
const RESERVED_NAMES: [&str; 3] = ["server", "admin", "host"];
/// Wrong join passwords allowed from one address in [`PASSWORD_WINDOW`], as for the admin
/// page's sign-in (task 263).
const PASSWORD_FAILURES: usize = 5;
/// The window wrong passwords are counted in.
const PASSWORD_WINDOW: Duration = Duration::from_secs(60);
/// The first wait after too many wrong passwords; it doubles each time, up to
/// [`PASSWORD_BLOCK_MAX`].
const PASSWORD_BLOCK: Duration = Duration::from_secs(30);
/// The longest wait.
const PASSWORD_BLOCK_MAX: Duration = Duration::from_secs(3600);
/// Addresses whose wrong passwords are remembered.
const PASSWORD_ADDRESSES: usize = 4096;

/// A server's state as `GET /status` shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// `ascension`.
    pub game: String,
    /// The application version.
    pub version: String,
    /// The protocol version.
    pub protocol: u32,
    /// The rules fingerprint.
    pub rules: String,
    /// `lobby`, `countdown`, `playing` or `stopped`.
    pub phase: String,
    /// Whether the match is stepping.
    pub running: bool,
    /// The leader's tick.
    pub tick: u64,
    /// Percent of 20 ticks a second.
    pub speed: u32,
    /// Who paused the match, while it is paused by someone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_by: Option<String>,
    /// The people the match waits for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waiting_for: Vec<String>,
    /// The seats.
    pub seats: Vec<SeatInfo>,
    /// Unused and used keys.
    pub keys: KeyCounts,
    /// Open WebSocket connections.
    pub connections: u32,
    /// Hash comparisons made.
    pub hash_checks: u64,
    /// Comparisons that differed (each repaired by a snapshot).
    pub desyncs: u64,
    /// Snapshots sent.
    pub snapshots_sent: u64,
    /// The latest save's file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_save: Option<String>,
    /// The disconnect policy.
    pub on_disconnect: String,
    /// The curfew roster (task 184), when the match has one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub curfew: String,
    /// Whether a curfew is in force.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub curfew_on: bool,
    /// The tick the match ended at (task 117), once it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_tick: Option<u64>,
    /// Why: `no_human_left`, `last_standing` or `ascended_victory`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_reason: Option<String>,
    /// The players ranked by the match report, once the match has ended.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranking: Vec<serde_json::Value>,
    /// A drop-in match (task 238): no lobby; people take free seats at any moment.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub drop_in: bool,
    /// The seats anyone with a key may take now (a drop-in match).
    #[serde(default)]
    pub free_seats: u32,
    /// Game ticks a seat's person must have been away before the admin may free the seat.
    #[serde(default)]
    pub seat_free_after: u64,
    /// An open world (task 260): free slots hold nothing until a person takes one, and the
    /// match never ends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open_world: bool,
    /// The players in the world now: neither free slots nor defeated (an open world counts
    /// its active slots; other matches every player not defeated).
    #[serde(default)]
    pub active_players: u32,
    /// How people without a key are admitted (task 263): `key`, `open` or `password`.
    #[serde(default = "key_admission")]
    pub admission: String,
    /// Slots people admitted without a key may hold from one network address; 0 for no limit.
    #[serde(default)]
    pub slots_per_address: u32,
    /// Bans in force.
    #[serde(default)]
    pub bans: u32,
    /// Suspensions in force (task 264).
    #[serde(default)]
    pub suspensions: u32,
    /// What the server's work costs (task 262).
    #[serde(default)]
    pub perf: ServerPerf,
}

/// What the server's work costs (task 262): the time it spends leading ticks and making
/// snapshots, for `rom bench-net` and operators.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerPerf {
    /// Ticks led since the server started.
    pub ticks: u64,
    /// Microseconds spent leading them (the step, the advisers, the turn sent out).
    pub lead_micros: u64,
    /// The mean of the last game minute's ticks, in microseconds, hashing left out.
    pub recent_mean_micros: u64,
    /// The longest of the last game minute's ticks, in microseconds, hashing left out.
    pub recent_max_micros: u64,
    /// Microseconds of `lead_micros` spent hashing the world for the clients to compare (every
    /// 100 ticks while anyone follows).
    pub hash_micros: u64,
    /// The latest hash's time, in microseconds.
    pub last_hash_micros: u64,
    /// Microseconds the hub thread was awake (ticks, messages, joins, snapshots).
    pub busy_micros: u64,
    /// The size of the latest snapshot made, in bytes.
    pub snapshot_bytes: u64,
    /// The time it took to make it, in microseconds.
    pub snapshot_micros: u64,
}

/// The server's running cost figures (task 262).
#[derive(Default)]
struct Perf {
    ticks: u64,
    lead_micros: u64,
    hash_micros: u64,
    /// The hash of the tick being led.
    hash: Duration,
    last_hash_micros: u64,
    /// The last game minute's ticks, hashing left out, oldest first.
    recent: VecDeque<u32>,
    /// Their sum.
    recent_sum: u64,
    /// The ticks of `recent` no later tick outlasts, as (tick number, micros), longest first:
    /// the window's longest at the front without a search on every status.
    longest: VecDeque<(u64, u32)>,
    busy_micros: u64,
    snapshot_bytes: u64,
    snapshot_micros: u64,
}

fn micros(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

impl Perf {
    fn hashed(&mut self, took: Duration) {
        self.hash = took;
        self.last_hash_micros = micros(took);
        self.hash_micros = self.hash_micros.saturating_add(micros(took));
    }

    fn led(&mut self, took: Duration) {
        self.ticks += 1;
        self.lead_micros = self.lead_micros.saturating_add(micros(took));
        if self.recent.len() == PERF_WINDOW
            && let Some(old) = self.recent.pop_front()
        {
            self.recent_sum -= u64::from(old);
        }
        let without_hash = micros(took.saturating_sub(std::mem::take(&mut self.hash)));
        let this = u32::try_from(without_hash).unwrap_or(u32::MAX);
        self.recent.push_back(this);
        self.recent_sum += u64::from(this);
        while self.longest.back().is_some_and(|&(_, m)| m <= this) {
            self.longest.pop_back();
        }
        self.longest.push_back((self.ticks, this));
        let first = self.ticks + 1 - self.recent.len() as u64;
        while self.longest.front().is_some_and(|&(t, _)| t < first) {
            self.longest.pop_front();
        }
    }

    fn view(&self) -> ServerPerf {
        let n = self.recent.len().max(1) as u64;
        ServerPerf {
            ticks: self.ticks,
            lead_micros: self.lead_micros,
            hash_micros: self.hash_micros,
            last_hash_micros: self.last_hash_micros,
            recent_mean_micros: self.recent_sum / n,
            recent_max_micros: self.longest.front().map_or(0, |&(_, m)| u64::from(m)),
            busy_micros: self.busy_micros,
            snapshot_bytes: self.snapshot_bytes,
            snapshot_micros: self.snapshot_micros,
        }
    }
}

fn key_admission() -> String {
    Admission::Key.key().into()
}

/// The person holding a human seat.
#[derive(Clone, Debug)]
struct Person {
    token_digest: String,
    name: String,
    host: bool,
    /// The salted digest of the address they were admitted from (task 263); never the address.
    address: Option<String>,
    /// An open world (task 261): what the server's adviser runs for them while they are away.
    adviser: AwayAdviser,
}

/// A seat of the match.
#[derive(Clone, Debug)]
struct Seat {
    index: u32,
    human: bool,
    /// A computer seat's profile and difficulty.
    spec: Spec,
    faction: String,
    person: Option<Person>,
    conn: Option<u64>,
    ready: bool,
    state: SeatState,
    wait_until: Option<Instant>,
    /// The leader's tick when its person's connection dropped during play (task 238).
    away_since: Option<u64>,
    /// A drop-in match (task 238): who gave the seat up or had it freed. Their token takes it
    /// back while nobody holds it; once someone does, it tells them the seat was taken.
    former: Option<Person>,
}

impl Seat {
    fn player(&self) -> PlayerId {
        PlayerId(self.index + 1)
    }

    fn name(&self) -> String {
        match &self.person {
            Some(person) => person.name.clone(),
            None if self.human => format!("Open seat {}", self.index),
            None => format!("Computer ({})", self.spec),
        }
    }
}

/// A WebSocket connection.
struct Conn {
    tx: Sender<Out>,
    ip: IpAddr,
    /// The salted digest of `ip` (task 263).
    address: String,
    seat: Option<u32>,
    /// Receives the turns.
    following: bool,
    last_seen: Instant,
    /// The newest tick it said it stands at (`Done`).
    done: u64,
    /// The tick of the last snapshot sent to it; older hashes are not compared.
    snapshot_tick: Option<u64>,
    last_snapshot: Option<Instant>,
}

/// Failed `Hello`s from one address.
#[derive(Default)]
struct Failures {
    count: u32,
    blocked_until: Option<Instant>,
}

/// What a `Hello` brings: a key or a seat token (or neither, task 263), the seat picked in a
/// drop-in match, and a password server's password.
struct Credential {
    key: Option<String>,
    token: Option<String>,
    pick: Option<u32>,
    password: Option<String>,
}

/// Wrong join passwords from one address (task 263), counted as the admin page counts failed
/// sign-ins.
#[derive(Default)]
struct Strikes {
    recent: Vec<Instant>,
    strikes: u32,
    blocked_until: Option<Instant>,
}

/// An input waiting for the next tick.
struct Pending {
    seat: u32,
    seq: u64,
    input: Input,
}

/// How often the server reads its suspensions and ends those that ran out (task 264).
const SUSPENSIONS_EVERY: Duration = Duration::from_secs(1);

/// The `seq` of an input the server gives itself (an open world's slot entries, task 260):
/// a refusal goes to the log, not to a client.
const SERVER_SEQ: u64 = u64::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Lobby,
    Countdown(Instant),
    Playing,
    Stopped,
}

pub(crate) struct Hub {
    config: ServerConfig,
    db: StateDb,
    rules: Arc<Rules>,
    status: Arc<Mutex<Status>>,
    phase: Phase,
    setup: MatchSetup,
    seats: Vec<Seat>,
    conns: BTreeMap<u64, Conn>,
    core: Option<MatchCore>,
    /// The world came from a save: everyone joining needs a snapshot.
    resumed: bool,
    inputs: Vec<Pending>,
    hashes: BTreeMap<u64, u64>,
    manual_pause: Option<String>,
    speed: u32,
    next_tick: Instant,
    failures: BTreeMap<IpAddr, Failures>,
    last_save: Instant,
    last_save_name: Option<String>,
    snapshot: Option<(u64, Bytes)>,
    hash_checks: u64,
    desyncs: u64,
    snapshots_sent: u64,
    key_counts: KeyCounts,
    key_counts_at: Option<Instant>,
    /// The end of the match (task 117) and the ranking of its report, once reached.
    finished: Option<(rom_sim::MatchEnd, Vec<serde_json::Value>)>,
    /// Seats of remaining humans that chose to keep playing after the end.
    keep_playing: std::collections::BTreeSet<u32>,
    /// The host locked the teams in the lobby (task 195).
    teams_locked: bool,
    /// An open world's ascended wins already announced (task 260).
    wins_announced: usize,
    /// An open world's seats whose defeated player has a reset queued (task 260).
    resetting: std::collections::BTreeSet<u32>,
    /// How people without a key are admitted (task 263).
    admission: Admission,
    /// The state folder's salt for address digests (task 263).
    salt: Vec<u8>,
    /// Wrong join passwords by address (task 263).
    password_strikes: BTreeMap<IpAddr, Strikes>,
    /// Bans in force, as last counted.
    ban_count: u32,
    /// The suspensions in force (task 264), as last read from `server.db`.
    suspensions: Vec<Suspension>,
    /// When they were last read and the world made to follow them.
    suspensions_at: Option<Instant>,
    /// An open world's away advisers (task 261), made at the first tick led.
    advisers: Option<AwayAdvisers>,
    /// What the work costs (task 262).
    perf: Perf,
}

/// The playable factions' keys.
fn playable(rules: &Rules) -> Vec<String> {
    rom_match::start_age(rules)
        .map(|age| {
            rules
                .playable_start_factions(age)
                .into_iter()
                .map(|f| rules.key(f).to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The setup of a new match from its plan, every choice checked against the rules, and the
/// faction of each seat (the plan's, else the default mix).
fn setup_of(
    rules: &Rules,
    plan: &MatchPlan,
    takeover: &Spec,
) -> Result<(MatchSetup, Vec<String>), NetError> {
    let players = plan.humans + plan.ai.len() as u32;
    if plan.humans == 0 {
        return Err(NetError::Match("a network match needs a human seat".into()));
    }
    if let Some(style) = &plan.style
        && !rules
            .id_of(style)
            .is_some_and(|id| rules.map_styles.contains_key(&id))
    {
        return Err(NetError::Match(format!("unknown map style {style:?}")));
    }
    for spec in plan.ai.iter().chain([takeover]) {
        if !rules.ai_profiles.contains_key(&spec.profile)
            || !rules.ai_difficulties.contains_key(&spec.difficulty)
        {
            return Err(NetError::Match(format!("unknown computer player {spec}")));
        }
    }
    let playable = playable(rules);
    let defaults: Vec<String> = rom_match::default_factions(rules, players)
        .into_iter()
        .map(|f| rules.key(f).to_owned())
        .collect();
    let mut factions = Vec::new();
    for (seat, default) in defaults.into_iter().enumerate() {
        let faction = plan.factions.get(seat).cloned().unwrap_or(default);
        if !playable.contains(&faction) {
            return Err(NetError::Match(format!(
                "{faction:?} is not a playable faction"
            )));
        }
        factions.push(faction);
    }
    rom_match::check_teams(&plan.teams, players).map_err(NetError::Match)?;
    let setup = MatchSetup {
        seed: plan.seed,
        style: plan.style.clone(),
        factions: factions.clone(),
        map: plan.map,
        home_size: plan.home_size,
        start_placement: plan.start_placement.clone(),
        city_area: plan.city_area.clone(),
        elimination: plan.elimination.clone(),
        gather_rate: plan.pace.gather_rate,
        research_time: plan.pace.research_time,
        curfew: plan.curfew.text().to_owned(),
        cooperative_building: plan.cooperative_building,
        teams: {
            let mut teams = plan.teams.clone();
            while teams.last() == Some(&0) {
                teams.pop();
            }
            teams
        },
        fixed_teams: plan.fixed_teams,
        // An open world is always drop-in (task 260).
        drop_in: plan.drop_in || plan.open_world,
        open_world: plan.open_world,
        age: plan.age,
        script: plan.script.clone(),
        ai: plan.ai.iter().map(Spec::to_string).collect(),
        humans: (1..=plan.humans).collect(),
    };
    // Check the setup reads before anyone joins.
    setup.to_settings().map_err(NetError::Match)?;
    Ok((setup, factions))
}

/// Checks a new match's plan as setting it up would, without setting it up (the admin page).
pub(crate) fn check_plan(rules: &Rules, plan: &MatchPlan, takeover: &Spec) -> Result<(), NetError> {
    setup_of(rules, plan, takeover).map(|_| ())
}

fn log(config: &ServerConfig, line: &str) {
    (config.log)(line);
}

impl Hub {
    pub(crate) fn new(
        config: ServerConfig,
        db: StateDb,
        status: Arc<Mutex<Status>>,
        rules: Arc<Rules>,
    ) -> Result<Self, NetError> {
        let speed = config.speed.clamp(1, 10_000);
        let mut hub = Self {
            setup: MatchSetup {
                seed: 0,
                style: None,
                factions: Vec::new(),
                map: crate::MapSpec::Universe,
                home_size: None,
                start_placement: None,
                city_area: None,
                elimination: None,
                gather_rate: 100,
                research_time: 100,
                curfew: String::new(),
                cooperative_building: false,
                teams: Vec::new(),
                fixed_teams: false,
                drop_in: false,
                open_world: false,
                age: None,
                script: String::new(),
                ai: Vec::new(),
                humans: Vec::new(),
            },
            config,
            db,
            rules,
            status,
            phase: Phase::Lobby,
            seats: Vec::new(),
            conns: BTreeMap::new(),
            core: None,
            resumed: false,
            inputs: Vec::new(),
            hashes: BTreeMap::new(),
            manual_pause: None,
            speed,
            next_tick: Instant::now(),
            failures: BTreeMap::new(),
            last_save: Instant::now(),
            last_save_name: None,
            snapshot: None,
            hash_checks: 0,
            desyncs: 0,
            snapshots_sent: 0,
            key_counts: KeyCounts::default(),
            key_counts_at: None,
            finished: None,
            keep_playing: Default::default(),
            teams_locked: false,
            wins_announced: 0,
            resetting: Default::default(),
            admission: Admission::Key,
            salt: Vec::new(),
            password_strikes: BTreeMap::new(),
            ban_count: 0,
            suspensions: Vec::new(),
            suspensions_at: None,
            advisers: None,
            perf: Perf::default(),
        };
        hub.salt = hub.db.salt()?;
        if hub.config.resume && hub.db.match_row()?.is_some() {
            hub.resume()?;
        } else {
            if hub.config.resume {
                log(&hub.config, "nothing to resume: setting up a new match");
            }
            hub.plan()?;
        }
        // A drop-in match has no lobby (task 238): it starts as soon as it is set up.
        if hub.setup.drop_in && hub.core.is_none() {
            hub.begin();
        }
        hub.publish();
        Ok(hub)
    }

    /// Sets up the lobby of a new match from the plan.
    fn plan(&mut self) -> Result<(), NetError> {
        let plan = self.config.plan.clone();
        let players = plan.humans + plan.ai.len() as u32;
        let (setup, factions) = setup_of(&self.rules, &plan, &self.config.takeover)?;
        self.setup = setup;
        self.admission = plan
            .admission
            .unwrap_or_else(|| Admission::default_for(plan.open_world));
        self.seats = (0..players)
            .map(|index| {
                let human = index < plan.humans;
                Seat {
                    index,
                    human,
                    spec: if human {
                        self.config.takeover.clone()
                    } else {
                        plan.ai[(index - plan.humans) as usize].clone()
                    },
                    faction: factions[index as usize].clone(),
                    person: None,
                    conn: None,
                    ready: false,
                    state: if human {
                        SeatState::Open
                    } else {
                        SeatState::Computer
                    },
                    wait_until: None,
                    away_since: None,
                    former: None,
                }
            })
            .collect();
        self.db.clear_match()?;
        self.store()?;
        log(
            &self.config,
            &format!(
                "new match: seed {}, {} human seat(s), {} computer(s), style {}{}{}{}, admission {}",
                plan.seed,
                plan.humans,
                plan.ai.len(),
                plan.style.as_deref().unwrap_or("(default)"),
                if plan.open_world {
                    ", open world (no lobby, never ends)"
                } else if plan.drop_in {
                    ", drop-in (no lobby)"
                } else {
                    ""
                },
                if plan.curfew.is_empty() {
                    String::new()
                } else {
                    format!(", curfew {} UTC", plan.curfew)
                },
                if rom_match::any_team(&plan.teams) {
                    format!(", teams {}", rom_match::teams_text(&plan.teams))
                } else {
                    String::new()
                },
                self.admission.key()
            ),
        );
        self.warn_without_password();
        Ok(())
    }

    /// Continues the state folder's last match with its seats.
    fn resume(&mut self) -> Result<(), NetError> {
        let row = self.db.match_row()?.ok_or_else(|| {
            NetError::Match(format!("nothing to resume in {}", self.db.dir().display()))
        })?;
        self.setup = serde_json::from_str(&row.setup)
            .map_err(|e| NetError::Match(format!("the stored setup: {e}")))?;
        self.speed = row.speed.clamp(1, 10_000);
        // The match keeps its admission; one named at launch replaces it (task 263).
        self.admission = self
            .config
            .plan
            .admission
            .or_else(|| Admission::parse(&row.admission))
            .unwrap_or_else(|| Admission::default_for(self.setup.open_world));
        self.warn_without_password();
        let rows = self.db.seats()?;
        self.seats = rows
            .iter()
            .map(|row| Seat {
                index: row.seat,
                human: row.human,
                spec: if row.human {
                    self.config.takeover.clone()
                } else {
                    Spec::parse(&row.spec).unwrap_or_default()
                },
                faction: row.faction.clone(),
                person: row.token_digest.as_ref().map(|digest| Person {
                    token_digest: digest.clone(),
                    name: row.name.clone(),
                    host: row.host,
                    address: row.address_digest.clone(),
                    adviser: row.adviser,
                }),
                conn: None,
                ready: false,
                state: SeatState::Computer,
                wait_until: None,
                away_since: row.away_since,
                former: row.former_digest.as_ref().map(|digest| Person {
                    token_digest: digest.clone(),
                    name: row.former_name.clone(),
                    host: row.former_host,
                    address: None,
                    adviser: AwayAdviser::default(),
                }),
            })
            .collect();
        if !row.started {
            for seat in &mut self.seats {
                seat.state = if seat.human {
                    SeatState::Open
                } else {
                    SeatState::Computer
                };
            }
            log(&self.config, "resumed the lobby");
            return Ok(());
        }
        let settings = self.setup.to_settings().map_err(NetError::Match)?;
        let started = Instant::now();
        let built = settings.build().map_err(NetError::Match)?;
        let mut core = built.leader();
        if let Some(save) = &row.save {
            let path = self.db.saves().join(save);
            let rules = Arc::clone(core.world().rules());
            let (world, _, computers) =
                rom_match::load_match(&path, &rules).map_err(NetError::Match)?;
            let (_, _, universe) = core.into_parts();
            core = MatchCore::new(world, computers, universe);
            self.resumed = true;
            self.last_save_name = Some(save.clone());
        }
        log(
            &self.config,
            &format!(
                "resumed the match at tick {} ({} ms)",
                core.world().tick(),
                started.elapsed().as_millis()
            ),
        );
        self.wins_announced = core.world().open_world().wins.len();
        self.core = Some(core);
        self.phase = Phase::Playing;
        self.check_finished();
        // Task 264: the save holds the suspended players; the suspensions that ran out while
        // the server was down end now.
        self.follow_suspensions();
        for index in 0..self.seats.len() {
            let seat = &self.seats[index];
            if seat.human && seat.person.is_some() {
                self.dropped(index as u32);
            } else {
                self.seats[index].state = self.unheld_state(index);
            }
        }
        self.next_tick = Instant::now();
        Ok(())
    }

    /// The seats as the state database keeps them.
    fn seat_rows(&self) -> Vec<SeatRow> {
        self.seats
            .iter()
            .map(|seat| SeatRow {
                seat: seat.index,
                token_digest: seat.person.as_ref().map(|p| p.token_digest.clone()),
                name: seat
                    .person
                    .as_ref()
                    .map(|p| p.name.clone())
                    .unwrap_or_default(),
                host: seat.person.as_ref().is_some_and(|p| p.host),
                faction: seat.faction.clone(),
                human: seat.human,
                spec: seat.spec.to_string(),
                away_since: seat.away_since,
                former_digest: seat.former.as_ref().map(|p| p.token_digest.clone()),
                former_name: seat
                    .former
                    .as_ref()
                    .map(|p| p.name.clone())
                    .unwrap_or_default(),
                former_host: seat.former.as_ref().is_some_and(|p| p.host),
                address_digest: seat.person.as_ref().and_then(|p| p.address.clone()),
                adviser: seat.person.as_ref().map(|p| p.adviser).unwrap_or_default(),
            })
            .collect()
    }

    /// Says once that a password server has no password yet (task 263).
    fn warn_without_password(&self) {
        if self.admission == Admission::Password && !self.db.has_join_password().unwrap_or(false) {
            log(
                &self.config,
                "admission is password, but no join password is set (--password-file, \
                 ROM_JOIN_PASSWORD or the admin page): only keys and seat tokens admit",
            );
        }
    }

    /// Stores the seats and the match row.
    fn store(&self) -> Result<(), NetError> {
        self.db.save_seats(&self.seat_rows())?;
        self.db.save_match(&MatchRow {
            setup: encode(&self.setup),
            started: self.core.is_some(),
            save: self.last_save_name.clone(),
            tick: self.core.as_ref().map_or(0, |c| c.world().tick()),
            speed: self.speed,
            admission: self.admission.key().into(),
        })?;
        Ok(())
    }

    fn store_or_log(&self) {
        if let Err(error) = self.store() {
            log(
                &self.config,
                &format!("cannot store the server state: {error}"),
            );
        }
    }

    pub(crate) fn run(mut self, rx: Receiver<Event>) {
        loop {
            let timeout = self.next_wake();
            let received = rx.recv_timeout(timeout);
            let awake = Instant::now();
            match received {
                Ok(event) => {
                    self.handle(event);
                    while let Ok(event) = rx.try_recv() {
                        self.handle(event);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.stop();
                }
            }
            if self.phase == Phase::Stopped {
                self.publish();
                break;
            }
            self.housekeeping();
            self.step();
            self.perf.busy_micros = self
                .perf
                .busy_micros
                .saturating_add(micros(awake.elapsed()));
            self.publish();
        }
    }

    /// How long the hub may sleep.
    fn next_wake(&self) -> Duration {
        let now = Instant::now();
        let mut wake = Duration::from_millis(100);
        if self.running() && self.clients_done() {
            wake = wake.min(self.next_tick.saturating_duration_since(now));
        }
        if let Phase::Countdown(until) = self.phase {
            wake = wake.min(until.saturating_duration_since(now));
        }
        wake
    }

    /// Whether the match steps: after its end only while a remaining human who chose to keep
    /// playing is connected (task 117).
    fn running(&self) -> bool {
        self.phase == Phase::Playing
            && self.manual_pause.is_none()
            && !self.seats.iter().any(|s| s.state == SeatState::Waiting)
            && self.finished.as_ref().is_none_or(|_| {
                self.keep_playing
                    .iter()
                    .any(|seat| self.seats[*seat as usize].state == SeatState::Connected)
            })
    }

    /// Once the leader's world has reached its end (task 117): the finished phase, the
    /// report beside `server.db`, a save of the end, and everyone told. The server neither exits
    /// nor resets; a new match is started from the management page.
    fn check_finished(&mut self) {
        let Some(core) = self.core.as_ref() else {
            return;
        };
        let Some(end) = core.world().match_end() else {
            return;
        };
        if self.finished.is_some() {
            return;
        }
        let info = MatchInfo {
            seats: crate::report::seats_of(&self.seat_rows()),
            ..self.match_info()
        };
        let report = rom_match::MatchReport::of(core.world(), &info);
        let path = self.db.dir().join("report.json");
        let text =
            serde_json::to_string_pretty(&crate::report::report_json(&report)).unwrap_or_default();
        if let Err(error) = std::fs::write(&path, text) {
            log(
                &self.config,
                &format!("cannot write {}: {error}", path.display()),
            );
        }
        let line = report.end_line(None).unwrap_or_default();
        log(
            &self.config,
            &format!(
                "the match has ended at tick {}: {line} The report is in {}",
                end.tick,
                path.display()
            ),
        );
        self.finished = Some((end, crate::report::ranking(&report)));
        self.save(None);
        self.broadcast(&ServerMessage::Notice {
            text: format!("The match has ended. {line}"),
        });
    }

    /// A remaining human chose to keep playing after the end.
    fn keep_playing(&mut self, seat: u32) -> Result<(), &'static str> {
        let Some((end, _)) = self.finished else {
            return Err("the match has not ended");
        };
        let player = self.seats[seat as usize].player();
        let status = self
            .core
            .as_ref()
            .and_then(|core| core.world().player_status(player));
        // After the last standing a remaining material human keeps playing; after an ascended
        // victory (task 233) any human not defeated does.
        let may = match end.reason {
            rom_sim::EndReason::LastStanding { .. } => matches!(
                status,
                Some(rom_sim::PlayerStatus::Playing | rom_sim::PlayerStatus::Won)
            ),
            rom_sim::EndReason::AscendedVictory { .. } => {
                status.is_some_and(|s| s != rom_sim::PlayerStatus::Defeated)
            }
            rom_sim::EndReason::NoHumanLeft => false,
        };
        if !may {
            return Err("only a remaining human may keep playing");
        }
        let was_running = self.running();
        if self.keep_playing.insert(seat) {
            log(
                &self.config,
                &format!("{} keeps playing", self.seats[seat as usize].name()),
            );
        }
        self.after_change(was_running);
        Ok(())
    }

    /// In strict lockstep, whether every connected person's client stands at the leader's tick.
    fn clients_done(&self) -> bool {
        if !self.config.wait_for_clients {
            return true;
        }
        let tick = self.core.as_ref().map_or(0, |c| c.world().tick());
        self.conns.values().all(|conn| {
            !conn.following
                || conn
                    .seat
                    .is_none_or(|s| self.seats[s as usize].state != SeatState::Connected)
                || conn.done >= tick
        })
    }

    fn interval(&self) -> Duration {
        Duration::from_micros(5_000_000 / u64::from(self.speed.max(1)))
    }

    /// Leads the ticks that are due.
    fn step(&mut self) {
        let mut led = 0;
        while self.running() && self.clients_done() && Instant::now() >= self.next_tick {
            let began = Instant::now();
            self.lead();
            self.perf.led(began.elapsed());
            self.next_tick += self.interval();
            led += 1;
            if led >= CATCH_UP {
                break;
            }
        }
        let late = Instant::now().saturating_duration_since(self.next_tick);
        if late > self.interval() * CATCH_UP {
            // Too far behind: the lost time is not made up.
            self.next_tick = Instant::now();
        }
    }

    /// One tick of the leader: the inputs, the journal to everyone following, the hash.
    fn lead(&mut self) {
        let away = self.away_seats();
        let Some(core) = self.core.as_mut() else {
            return;
        };
        // An open world's away advisers give their orders first, as the players' own (task 261).
        if self.setup.open_world {
            let advisers = self.advisers.get_or_insert_with(|| {
                AwayAdvisers::new(Arc::clone(core.world().rules()), self.setup.seed)
            });
            let advice = advisers.advise(core.world_mut(), &away);
            for problem in advice.problems {
                log(&self.config, &problem);
            }
        }
        let mut pending = std::mem::take(&mut self.inputs);
        // Seat by seat, each in the order it arrived.
        pending.sort_by_key(|p| p.seat);
        let (meta, inputs): (Vec<(u32, u64)>, Vec<Input>) = pending
            .into_iter()
            .map(|p| ((p.seat, p.seq), p.input))
            .unzip();
        let outcome = core.lead(inputs);
        let mut refused_slots = Vec::new();
        for refusal in &outcome.refused {
            let (seat, seq) = meta[refusal.index];
            if seq == SERVER_SEQ {
                refused_slots.push((seat, refusal.reason.clone()));
                continue;
            }
            if let Some(id) = self.seats[seat as usize].conn {
                send(
                    &self.conns,
                    id,
                    &ServerMessage::Rejected {
                        seq,
                        reason: refusal.reason.clone(),
                    },
                );
            }
        }
        // What the people present ordered is left alone by their advisers for a minute.
        if let Some(advisers) = self.advisers.as_mut() {
            for entry in &outcome.journal.entries {
                if let rom_match::Entry::Order(command) = entry
                    && let Some(seat) = self.seats.get(command.player.0.wrapping_sub(1) as usize)
                    && seat.conn.is_some()
                {
                    advisers.heard(command, outcome.journal.tick);
                }
            }
        }
        let frame = Message::text(encode(&turn(&outcome.journal)));
        for conn in self.conns.values().filter(|c| c.following) {
            let _ = conn.tx.send(Out::Frame(frame.clone()));
        }
        let world = core.world();
        // Hashed for the clients to compare with: with nobody following, the hash of a big
        // universe would cost time for nothing (task 262).
        if world.tick().is_multiple_of(HASH_EVERY) && self.conns.values().any(|c| c.following) {
            let began = Instant::now();
            let hash = world.hash();
            self.perf.hashed(began.elapsed());
            self.hashes.insert(world.tick(), hash);
            while self.hashes.len() > HASHES_KEPT {
                self.hashes.pop_first();
            }
        }
        for problem in outcome.problems {
            log(
                &self.config,
                &format!("tick {}: {problem}", outcome.journal.tick),
            );
        }
        for (seat, reason) in refused_slots {
            self.slot_refused(seat, &reason);
        }
        if self.setup.open_world {
            self.open_world_tick();
        }
        self.check_finished();
    }

    /// An open world's held seats and their people's away advisers (task 261), in seat order.
    fn away_seats(&self) -> Vec<AwaySeat> {
        if !self.setup.open_world || self.phase != Phase::Playing {
            return Vec::new();
        }
        // A suspended player's domain is frozen: no adviser runs for it (task 264).
        let suspended = |s: &Seat| {
            self.core
                .as_ref()
                .is_some_and(|c| c.world().is_suspended(s.player()))
        };
        self.seats
            .iter()
            .filter(|s| s.human && !suspended(s))
            .filter_map(|s| {
                s.person.as_ref().map(|p| AwaySeat {
                    player: s.player(),
                    choice: p.adviser,
                    away: s.conn.is_none(),
                })
            })
            .collect()
    }

    /// How the seat lists show an open world's seat whose person is away (task 261).
    fn away_label(&self, seat: &Seat) -> String {
        if !self.setup.open_world || self.phase != Phase::Playing || seat.conn.is_some() {
            return String::new();
        }
        match &seat.person {
            Some(person) if person.adviser.any() => "away · adviser".into(),
            Some(_) => "away · idle".into(),
            None => String::new(),
        }
    }

    /// A person sets what the away adviser runs for them (task 261): kept with the seat (and in
    /// `server.db`), and told back to them.
    fn set_away_adviser(&mut self, id: u64, seat: u32, choice: AwayAdviser) -> Result<(), String> {
        if !self.setup.open_world {
            return Err("only an open world has the away adviser".into());
        }
        let index = seat as usize;
        let Some(person) = self.seats[index].person.as_mut() else {
            return Err("nobody holds this seat".into());
        };
        if person.adviser == choice {
            send(&self.conns, id, &ServerMessage::AwayAdviser(choice));
            return Ok(());
        }
        person.adviser = choice;
        let name = person.name.clone();
        log(
            &self.config,
            &format!("{name}'s away adviser: {}", choice.describe()),
        );
        send(&self.conns, id, &ServerMessage::AwayAdviser(choice));
        self.store_or_log();
        self.lobby_changed();
        Ok(())
    }

    /// The state of a seat nobody holds during play: a computer's, or in an open world
    /// (task 260) open while its slot is free and idle while it holds an abandoned domain.
    fn unheld_state(&self, index: usize) -> SeatState {
        let seat = &self.seats[index];
        if !self.setup.open_world || !seat.human {
            return SeatState::Computer;
        }
        let dormant = self
            .core
            .as_ref()
            .is_some_and(|core| core.world().is_dormant(seat.player()));
        if dormant {
            SeatState::Open
        } else {
            SeatState::Idle
        }
    }

    /// After every tick of an open world (task 260): a defeated player's person is ejected and
    /// the slot's reset queued for the next tick; a reset slot is offered again; an ascended
    /// win is announced while the world goes on.
    fn open_world_tick(&mut self) {
        let Some(core) = self.core.as_ref() else {
            return;
        };
        let world = core.world();
        let statuses: Vec<Option<rom_sim::PlayerStatus>> = self
            .seats
            .iter()
            .map(|s| world.player_status(s.player()))
            .collect();
        let wins: Vec<(PlayerId, Option<rom_sim::Side>)> = world.open_world().wins
            [self.wins_announced.min(world.open_world().wins.len())..]
            .iter()
            .map(|(player, _)| (*player, world.ascended_path(*player).map(|p| p.side)))
            .collect();
        for (index, status) in statuses.into_iter().enumerate() {
            let seat = index as u32;
            if !self.seats[index].human {
                continue;
            }
            match status {
                Some(rom_sim::PlayerStatus::Defeated) if !self.resetting.contains(&seat) => {
                    self.eject(seat);
                }
                Some(rom_sim::PlayerStatus::Dormant) if self.resetting.remove(&seat) => {
                    self.seats[index].state = SeatState::Open;
                    let text = format!("{} is free to take again: a fresh start", self.race(index));
                    log(&self.config, &text);
                    self.broadcast(&ServerMessage::Seat {
                        seat,
                        state: SeatState::Open,
                        wait_seconds: None,
                    });
                    self.lobby_changed();
                }
                _ => {}
            }
        }
        for (player, side) in wins {
            self.wins_announced += 1;
            let name = self
                .seats
                .iter()
                .find(|s| s.player() == player)
                .map_or_else(|| format!("Player {}", player.0), Seat::name);
            let side = match side {
                Some(side) => side.key().to_owned(),
                None => "ascended".to_owned(),
            };
            let text = format!("{name} has won as {side}. The world goes on.");
            log(&self.config, &text);
            self.broadcast(&ServerMessage::Notice { text });
        }
    }

    /// An open world's defeated player (task 260): its person is told and their session ends,
    /// the seat token is withdrawn, and the reset of the slot goes into the next tick.
    fn eject(&mut self, seat: u32) {
        let index = seat as usize;
        let name = self.seats[index].name();
        let race = self.race(index);
        if let Some(id) = self.seats[index].conn.take() {
            send(
                &self.conns,
                id,
                &ServerMessage::Bye {
                    reason: "You were defeated. Your slot is open again.".into(),
                },
            );
            close(&self.conns, id, "defeated");
            if let Some(conn) = self.conns.get_mut(&id) {
                conn.seat = None;
                conn.following = false;
            }
        }
        let held = self.seats[index].person.is_some();
        self.seats[index].person = None;
        self.seats[index].former = None;
        self.seats[index].away_since = None;
        self.seats[index].ready = false;
        self.seats[index].state = SeatState::Idle;
        self.resetting.insert(seat);
        self.inputs.push(Pending {
            seat,
            seq: SERVER_SEQ,
            input: Input::ResetSlot(self.seats[index].player()),
        });
        let text = if held {
            format!("{name} was defeated and leaves the world: {race} will be free to take")
        } else {
            format!("{race} was defeated: its slot will be free to take")
        };
        log(&self.config, &text);
        self.broadcast(&ServerMessage::Notice { text });
        self.store_or_log();
        self.lobby_changed();
    }

    /// An open world's slot entry the leader refused (task 260): a new start with no room
    /// sends its person away and frees the seat; anything else is logged.
    fn slot_refused(&mut self, seat: u32, reason: &str) {
        let index = seat as usize;
        log(
            &self.config,
            &format!("seat {seat}'s slot entry was refused: {reason}"),
        );
        let dormant = self
            .core
            .as_ref()
            .is_some_and(|core| core.world().is_dormant(self.seats[index].player()));
        if !dormant || self.resetting.contains(&seat) {
            return;
        }
        if let Some(id) = self.seats[index].conn.take() {
            send(
                &self.conns,
                id,
                &ServerMessage::Bye {
                    reason: reason.to_owned(),
                },
            );
            close(&self.conns, id, "no room");
            if let Some(conn) = self.conns.get_mut(&id) {
                conn.seat = None;
                conn.following = false;
            }
        }
        self.seats[index].person = None;
        self.seats[index].state = SeatState::Open;
        self.store_or_log();
        self.lobby_changed();
    }

    /// Countdown, waiting seats, silent connections, the autosave.
    fn housekeeping(&mut self) {
        let now = Instant::now();
        if let Phase::Countdown(until) = self.phase
            && now >= until
        {
            self.begin();
        }
        for index in 0..self.seats.len() {
            if self.seats[index].state == SeatState::Waiting
                && self.seats[index].wait_until.is_some_and(|t| now >= t)
            {
                let name = self.seats[index].name();
                log(
                    &self.config,
                    &format!("{name} did not return: a computer takes the seat"),
                );
                self.take_over(index as u32);
                if self.running() {
                    self.next_tick = Instant::now();
                }
            }
        }
        let idle: Vec<u64> = self
            .conns
            .iter()
            .filter(|(_, c)| now.duration_since(c.last_seen) > self.config.limits.idle_timeout)
            .map(|(id, _)| *id)
            .collect();
        for id in idle {
            close(&self.conns, id, "silent for too long");
        }
        self.follow_curfew_clock();
        if self
            .suspensions_at
            .is_none_or(|t| now.duration_since(t) >= SUSPENSIONS_EVERY)
        {
            self.follow_suspensions();
        }
        if self.phase == Phase::Playing
            && let Some(every) = self.config.autosave
            && now.duration_since(self.last_save) >= every
        {
            self.save(None);
        }
    }

    /// Switches the curfew when this machine's UTC clock says the roster calls for it (task
    /// 184), paused or not, and at once after a resume. The switch goes into the next turn's
    /// journal, so every follower switches with the leader.
    fn follow_curfew_clock(&mut self) {
        if self.phase != Phase::Playing {
            return;
        }
        let Some(core) = self.core.as_mut() else {
            return;
        };
        let Some(input) = core.curfew_due(rom_match::curfew::utc_now()) else {
            return;
        };
        let on = input == Input::Curfew(true);
        if let Err(error) = core.apply(input) {
            log(&self.config, &format!("the curfew's switch: {error}"));
            return;
        }
        let tick = core.world().tick();
        log(
            &self.config,
            &if on {
                format!("tick {tick}: the curfew starts: no attacks between players")
            } else {
                format!("tick {tick}: the curfew is over")
            },
        );
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Open { id, tx, ip } => {
                let address = keys::address_digest(&self.salt, ip);
                self.conns.insert(
                    id,
                    Conn {
                        tx,
                        ip,
                        address,
                        seat: None,
                        following: false,
                        last_seen: Instant::now(),
                        done: 0,
                        snapshot_tick: None,
                        last_snapshot: None,
                    },
                );
            }
            Event::Closed { id, why } => {
                let Some(conn) = self.conns.remove(&id) else {
                    return;
                };
                if let Some(seat) = conn.seat
                    && self.seats[seat as usize].conn == Some(id)
                {
                    log(
                        &self.config,
                        &format!("{} left ({why})", self.seats[seat as usize].name()),
                    );
                    self.seats[seat as usize].conn = None;
                    let was_running = self.running();
                    self.dropped(seat);
                    self.after_change(was_running);
                    self.store_or_log();
                    self.lobby_changed();
                }
            }
            Event::Message { id, message } => self.message(id, message),
            Event::Operator(operator) => self.operator(operator),
            Event::NewMatch { next, reply } => {
                let outcome = self.new_match(*next);
                let _ = reply.send(outcome);
            }
            Event::Curfew { roster, reply } => {
                let outcome = self.change_curfew(roster);
                let _ = reply.send(outcome);
            }
            Event::FreeSeat { seat, reply } => {
                let outcome = self.free_seat(seat, "the server");
                let _ = reply.send(outcome);
            }
            Event::Kick { seat, reply } => {
                let outcome = self.kick(seat);
                let _ = reply.send(outcome);
            }
            Event::Ban {
                seat,
                length,
                reason,
                reply,
            } => {
                let outcome = self.ban(seat, length, &reason);
                let _ = reply.send(outcome);
            }
            Event::Suspend {
                seat,
                length,
                reason,
                reply,
            } => {
                let outcome = self.suspend(seat, length, &reason);
                let _ = reply.send(outcome);
            }
            Event::Unsuspend { id, reply } => {
                let outcome = self.unsuspend(id);
                let _ = reply.send(outcome);
            }
        }
    }

    /// Replaces the curfew roster (the admin page, task 188); returns whether a curfew is in
    /// force under it. Before the start it is the setup's. During play it is a host entry in
    /// the next turn's journal, so followers, replays and saves hold it too, and the clock is
    /// looked at again at once: the new roster decides on or off before the next tick. The
    /// setup stays the one the world was built from.
    fn change_curfew(&mut self, roster: rom_match::Roster) -> Result<bool, String> {
        let shown = |text: &str| {
            if text.is_empty() {
                "none".to_owned()
            } else {
                format!("{text} UTC")
            }
        };
        match self.phase {
            Phase::Stopped => Err("the server is stopping".into()),
            Phase::Lobby | Phase::Countdown(_) => {
                if self.setup.curfew != roster.text() {
                    self.setup.curfew = roster.text().to_owned();
                    self.store_or_log();
                    log(
                        &self.config,
                        &format!("the curfew roster is now {}", shown(roster.text())),
                    );
                    self.lobby_changed();
                }
                Ok(false)
            }
            Phase::Playing => {
                let Some(core) = self.core.as_mut() else {
                    return Err("the match is not under way".into());
                };
                if core.world().curfew_roster() != roster.text() {
                    core.apply(Input::CurfewRoster(roster.text().to_owned()))?;
                    // A snapshot made before the change would not carry it.
                    self.snapshot = None;
                    log(
                        &self.config,
                        &format!(
                            "tick {}: the curfew roster is now {}",
                            core.world().tick(),
                            shown(roster.text())
                        ),
                    );
                }
                self.follow_curfew_clock();
                self.lobby_changed();
                Ok(self.core.as_ref().is_some_and(|c| c.world().curfew()))
            }
        }
    }

    /// The curfew roster in force: the world's during play (the operator may have replaced
    /// the setup's, task 188), else the setup's.
    fn curfew_roster(&self) -> String {
        self.core.as_ref().map_or_else(
            || self.setup.curfew.clone(),
            |core| core.world().curfew_roster().to_owned(),
        )
    }

    /// Ends this match and sets up another in its place (the admin page, task 187): the
    /// match is saved, everyone is told and disconnected, the state folder is set aside under
    /// a dated name in `next.archive_dir`, and a fresh folder gets the new match's lobby.
    /// Returns the name the old folder is kept under (never a path).
    fn new_match(&mut self, next: NewMatch) -> Result<Option<String>, String> {
        let mut config = self.config.clone();
        config.resume = false;
        config.plan = next.plan;
        config.speed = next.speed;
        config.on_disconnect = next.on_disconnect;
        config.wait = next.wait;
        config.takeover = next.takeover;
        config.autosave = next.autosave;
        config.countdown = next.countdown;
        config.seat_free_after = next.seat_free_after;
        setup_of(&self.rules, &config.plan, &config.takeover).map_err(|e| e.to_string())?;
        if std::fs::create_dir_all(&next.archive_dir).is_err() {
            log(
                &self.config,
                "a new match was asked for, but the folder for earlier matches cannot be made",
            );
            return Err("the folder for earlier matches cannot be made".into());
        }
        if self.core.is_some() {
            self.save(None);
        } else {
            self.store_or_log();
        }
        self.broadcast(&ServerMessage::Bye {
            reason: "a new match is being set up".into(),
        });
        for id in self.conns.keys() {
            close(&self.conns, *id, "a new match is being set up");
        }
        self.conns.clear();
        let dir = self.db.dir().to_owned();
        let kept = match super::admin::set_aside(&dir, &next.archive_dir) {
            Ok(kept) => kept,
            Err(error) => {
                log(
                    &self.config,
                    &format!("the match folder could not be set aside: {}", error.kind()),
                );
                return Err("the match folder could not be set aside; the match goes on".into());
            }
        };
        let fresh = StateDb::open(&dir).and_then(|db| {
            // Bans, the salt and the join password outlive the match (task 263).
            self.db.carry_over(&db)?;
            Hub::new(
                config,
                db,
                Arc::clone(&self.status),
                Arc::clone(&self.rules),
            )
        });
        match fresh {
            Ok(hub) => {
                *self = hub;
                log(
                    &self.config,
                    &format!(
                        "a new match was set up from the admin page; the previous one is kept as {}",
                        kept.as_deref().unwrap_or("nothing (it was empty)")
                    ),
                );
                Ok(kept)
            }
            Err(error) => {
                log(
                    &self.config,
                    &format!("the new match could not be set up: {error}; stopping"),
                );
                self.phase = Phase::Stopped;
                Err("the new match could not be set up; the server stops".into())
            }
        }
    }

    fn message(&mut self, id: u64, message: ClientMessage) {
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        conn.last_seen = Instant::now();
        let seat = conn.seat;
        if let ClientMessage::Hello {
            protocol,
            version,
            rules,
            name,
            key,
            seat_token,
            seat: pick,
            password,
        } = message
        {
            if seat.is_none() {
                let credential = Credential {
                    key,
                    token: seat_token,
                    pick,
                    password,
                };
                self.hello(id, protocol, &version, &rules, &name, credential);
            }
            return;
        }
        // A person choosing a seat (task 238) keeps the connection alive.
        if seat.is_none()
            && let ClientMessage::Ping { nonce } = message
        {
            send(&self.conns, id, &ServerMessage::Pong { nonce });
            return;
        }
        let Some(seat) = seat else {
            close(&self.conns, id, "say Hello first");
            return;
        };
        let index = seat as usize;
        let host = self.seats[index].person.as_ref().is_some_and(|p| p.host);
        let denied = |hub: &Self, action: &str, reason: &str| {
            send(
                &hub.conns,
                id,
                &ServerMessage::Denied {
                    action: action.into(),
                    reason: reason.into(),
                },
            );
        };
        let playing = self.phase == Phase::Playing;
        match message {
            ClientMessage::Hello { .. } => {}
            ClientMessage::Ping { nonce } => send(&self.conns, id, &ServerMessage::Pong { nonce }),
            ClientMessage::Pong { .. } => {}
            ClientMessage::Chat { channel, text } => self.chat(seat, channel, &text),
            ClientMessage::Choose { faction } => {
                if playing || self.phase == Phase::Stopped {
                    denied(self, "Choose", "the match has started");
                } else if !playable(&self.rules).contains(&faction) {
                    denied(
                        self,
                        "Choose",
                        &format!("{faction:?} is not a playable faction"),
                    );
                } else {
                    self.seats[index].faction = faction.clone();
                    if let Some(slot) = self.setup.factions.get_mut(index) {
                        *slot = faction;
                    }
                    self.store_or_log();
                    self.lobby_changed();
                }
            }
            ClientMessage::Team { team } => {
                if playing || self.phase == Phase::Stopped {
                    denied(self, "Team", "the match has started");
                } else if self.teams_locked {
                    denied(self, "Team", "the host locked the teams");
                } else if team > rom_match::MAX_TEAMS {
                    denied(
                        self,
                        "Team",
                        &format!(
                            "a team is none or a number from 1 to {}",
                            rom_match::MAX_TEAMS
                        ),
                    );
                } else {
                    self.set_team(index, team);
                    self.store_or_log();
                    self.lobby_changed();
                }
            }
            ClientMessage::LockTeams { locked } => {
                if !host {
                    denied(self, "LockTeams", "only the host locks the teams");
                } else if playing || self.phase == Phase::Stopped {
                    denied(self, "LockTeams", "the match has started");
                } else {
                    self.teams_locked = locked;
                    self.lobby_changed();
                }
            }
            ClientMessage::Ready { ready } => {
                if !playing {
                    self.seats[index].ready = ready;
                    self.check_countdown();
                    self.lobby_changed();
                }
            }
            ClientMessage::Start => {
                if !host {
                    denied(self, "Start", "only the host starts the match");
                } else if playing {
                    denied(self, "Start", "the match has started");
                } else {
                    log(
                        &self.config,
                        &format!("{} starts the match", self.seats[index].name()),
                    );
                    self.begin();
                }
            }
            ClientMessage::Order { seq, command } => {
                let command = Command {
                    player: self.seats[index].player(),
                    ..command.into()
                };
                self.input(id, seat, seq, Input::Order(command));
            }
            ClientMessage::Visit { seq, body } => {
                let player = self.seats[index].player();
                self.input(
                    id,
                    seat,
                    seq,
                    Input::Visit {
                        player,
                        body: rom_sim::BodyId(body),
                    },
                );
            }
            ClientMessage::Hash { tick, hash } => self.hash(id, seat, tick, hash),
            ClientMessage::Done { tick } => {
                if let Some(conn) = self.conns.get_mut(&id) {
                    conn.done = conn.done.max(tick);
                }
            }
            ClientMessage::NeedSnapshot => {
                let recent = self.conns[&id]
                    .last_snapshot
                    .is_some_and(|t| t.elapsed() < SNAPSHOT_GAP);
                if playing && !recent && self.conns[&id].following {
                    log(
                        &self.config,
                        &format!("{} asks for a snapshot", self.seats[index].name()),
                    );
                    self.send_snapshot(id);
                }
            }
            ClientMessage::KeepPlaying => {
                if let Err(reason) = self.keep_playing(seat) {
                    denied(self, "KeepPlaying", reason);
                }
            }
            ClientMessage::Vacate => {
                if let Err(reason) = self.vacate(id, seat) {
                    denied(self, "Vacate", &reason);
                }
            }
            ClientMessage::FreeSeat { seat: other } => {
                if !host {
                    denied(self, "FreeSeat", "only the host frees a seat");
                } else {
                    let by = self.seats[index].name();
                    match self.free_seat(other, &by) {
                        Ok(text) => send(&self.conns, id, &ServerMessage::Notice { text }),
                        Err(reason) => denied(self, "FreeSeat", &reason),
                    }
                }
            }
            ClientMessage::AwayAdviser(choice) => {
                if let Err(reason) = self.set_away_adviser(id, seat, choice) {
                    denied(self, "AwayAdviser", &reason);
                }
            }
            ClientMessage::Pause => {
                if playing {
                    self.pause(self.seats[index].name());
                } else {
                    denied(self, "Pause", "the match has not started");
                }
            }
            ClientMessage::Resume => {
                if playing {
                    self.resume_play(self.seats[index].name());
                } else {
                    denied(self, "Resume", "the match has not started");
                }
            }
            ClientMessage::Speed { pct } => {
                if host {
                    self.set_speed(pct, self.seats[index].name());
                } else {
                    denied(self, "Speed", "only the host sets the speed");
                }
            }
            ClientMessage::Save { name } => {
                if !host {
                    denied(
                        self,
                        "Save",
                        "only the host saves; the server saves on its own every few minutes",
                    );
                } else if let Some(file) = self.save(name) {
                    send(
                        &self.conns,
                        id,
                        &ServerMessage::Notice {
                            text: format!("saved {file}"),
                        },
                    );
                }
            }
        }
    }

    fn refuse(&mut self, id: u64, reason: RefuseReason, detail: String) {
        log(&self.config, &format!("refused a connection: {detail}"));
        send(&self.conns, id, &ServerMessage::Refused { reason, detail });
        close(&self.conns, id, "refused");
        if let Some(conn) = self.conns.get_mut(&id) {
            // Nothing more is read from it.
            conn.seat = None;
        }
    }

    /// Counts a failed attempt from `ip`; enough of them slow the address down.
    fn fail(&mut self, ip: IpAddr) {
        let limits = &self.config.limits;
        if self.failures.len() > 10_000 {
            let now = Instant::now();
            self.failures
                .retain(|_, f| f.blocked_until.is_some_and(|t| t > now));
        }
        let failures = self.failures.entry(ip).or_default();
        failures.count += 1;
        if failures.count >= limits.failures_allowed {
            let doubling = (failures.count - limits.failures_allowed).min(16);
            let wait = limits
                .slowdown
                .saturating_mul(1 << doubling)
                .min(limits.slowdown_max);
            failures.blocked_until = Some(Instant::now() + wait);
        }
    }

    /// The wait left for an address that gave too many wrong join passwords (task 263).
    fn password_blocked(&self, ip: IpAddr) -> Option<Duration> {
        let until = self.password_strikes.get(&ip)?.blocked_until?;
        let left = until.saturating_duration_since(Instant::now());
        (!left.is_zero()).then_some(left)
    }

    /// Counts a wrong join password from `ip`: five in a minute block the address for 30 s,
    /// doubling each time up to an hour, as the admin page's sign-in does.
    fn password_failed(&mut self, ip: IpAddr) {
        let now = Instant::now();
        if self.password_strikes.len() >= PASSWORD_ADDRESSES
            && !self.password_strikes.contains_key(&ip)
        {
            self.password_strikes.retain(|_, s| {
                s.blocked_until.is_some_and(|t| t > now)
                    || s.recent
                        .last()
                        .is_some_and(|t| now.duration_since(*t) < PASSWORD_WINDOW)
            });
            if self.password_strikes.len() >= PASSWORD_ADDRESSES
                && let Some(oldest) = self
                    .password_strikes
                    .iter()
                    .min_by_key(|(_, s)| s.recent.last().copied())
                    .map(|(ip, _)| *ip)
            {
                self.password_strikes.remove(&oldest);
            }
        }
        let entry = self.password_strikes.entry(ip).or_default();
        entry
            .recent
            .retain(|t| now.duration_since(*t) < PASSWORD_WINDOW);
        entry.recent.push(now);
        if entry.recent.len() >= PASSWORD_FAILURES {
            entry.strikes += 1;
            let wait = PASSWORD_BLOCK
                .saturating_mul(1 << (entry.strikes - 1).min(16))
                .min(PASSWORD_BLOCK_MAX);
            entry.blocked_until = Some(now + wait);
            entry.recent.clear();
        }
    }

    /// Why a person may not play under `name` on an open or password server (task 263): 1 to
    /// 24 printable characters, not another active player's name (`except` is the seat asking)
    /// and not a reserved one, case ignored.
    fn name_problem(&self, name: &str, except: Option<usize>) -> Option<(RefuseReason, String)> {
        let count = name.chars().count();
        if count == 0 || count > NAME_LIMIT || name.chars().any(char::is_control) {
            return Some((
                RefuseReason::NameNotAllowed,
                format!("name not allowed: a name has 1 to {NAME_LIMIT} printable characters"),
            ));
        }
        let lower = name.to_lowercase();
        if RESERVED_NAMES.contains(&lower.as_str()) {
            return Some((
                RefuseReason::NameNotAllowed,
                format!("name not allowed: \"{name}\" is kept for the server; choose another"),
            ));
        }
        let taken = self.seats.iter().enumerate().any(|(index, seat)| {
            Some(index) != except
                && seat
                    .person
                    .as_ref()
                    .is_some_and(|p| p.name.to_lowercase() == lower)
        });
        taken.then(|| {
            (
                RefuseReason::NameTaken,
                format!("name taken: another player is called \"{name}\"; choose another"),
            )
        })
    }

    /// Seats held by people admitted from this address (task 263).
    fn slots_from(&self, address: &str) -> usize {
        self.seats
            .iter()
            .filter(|s| {
                s.person
                    .as_ref()
                    .and_then(|p| p.address.as_deref())
                    .is_some_and(|a| a == address)
            })
            .count()
    }

    /// Checks a keyless `Hello` against the server's admission (task 263): an open server
    /// takes it, a password server wants its password, a key server refuses it.
    fn keyless_admitted(
        &mut self,
        ip: IpAddr,
        password: Option<&str>,
    ) -> Result<(), (RefuseReason, String)> {
        match self.admission {
            Admission::Key => Err((
                RefuseReason::BadHello,
                "a key or a seat token is needed: this server admits people with keys its host \
                 hands out"
                    .into(),
            )),
            Admission::Open => Ok(()),
            Admission::Password => {
                if let Some(left) = self.password_blocked(ip) {
                    return Err((
                        RefuseReason::TooManyAttempts,
                        format!(
                            "too many wrong passwords; try again in {} s",
                            left.as_secs().max(1)
                        ),
                    ));
                }
                let Some(given) = password.filter(|p| !p.is_empty()) else {
                    return Err((
                        RefuseReason::WrongPassword,
                        "this server needs a password".into(),
                    ));
                };
                match self.db.join_password_matches(given) {
                    Ok(Some(true)) => {
                        self.password_strikes.remove(&ip);
                        Ok(())
                    }
                    Ok(Some(false)) => {
                        self.password_failed(ip);
                        Err((RefuseReason::WrongPassword, "wrong password".into()))
                    }
                    Ok(None) => Err((
                        RefuseReason::WrongPassword,
                        "this server has no password yet; ask its operator".into(),
                    )),
                    Err(error) => Err((
                        RefuseReason::BadHello,
                        format!("the server cannot read its password: {error}"),
                    )),
                }
            }
        }
    }

    fn hello(
        &mut self,
        id: u64,
        protocol: u32,
        version: &str,
        rules: &str,
        name: &str,
        credential: Credential,
    ) {
        let Credential {
            key,
            token,
            pick,
            password,
        } = credential;
        if protocol != PROTOCOL {
            let detail = format!("different protocol: server {PROTOCOL}, you {protocol}");
            return self.refuse(id, RefuseReason::ProtocolMismatch, detail);
        }
        if version != VERSION {
            let detail = format!("different version: server {VERSION}, you {version}");
            return self.refuse(id, RefuseReason::VersionMismatch, detail);
        }
        let ours = crate::protocol::rules();
        if rules != ours {
            let detail = format!("different rules: server {ours}, you {rules}");
            return self.refuse(id, RefuseReason::RulesMismatch, detail);
        }
        let ip = self.conns[&id].ip;
        let address = self.conns[&id].address.clone();
        if let Some(until) = self.failures.get(&ip).and_then(|f| f.blocked_until) {
            let left = until.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                let detail = format!(
                    "too many failed attempts from {ip}; try again in {} s",
                    left.as_secs() + 1
                );
                return self.refuse(id, RefuseReason::TooManyAttempts, detail);
            }
        }
        // A banned seat token or address is refused, whatever else it brings (task 263).
        let token_digest = token.as_deref().map(keys::digest);
        match self.db.ban_on(token_digest.as_deref(), &address) {
            Ok(Some(ban)) => {
                self.fail(ip);
                return self.refuse(id, RefuseReason::Banned, banned_text(&ban));
            }
            Ok(None) => {}
            Err(error) => {
                let detail = format!("the server cannot read its bans: {error}");
                return self.refuse(id, RefuseReason::BadHello, detail);
            }
        }
        let keyless = self.admission.keyless();
        // The name as typed, for the rules of an open or password server; the name kept is
        // cleaned either way.
        let typed = name.trim().to_owned();
        let name = clean_name(name);
        if let Some(token) = token {
            let digest = keys::digest(&token);
            let held = |p: &Option<Person>| p.as_ref().is_some_and(|p| p.token_digest == digest);
            let Some(index) = self.seats.iter().position(|s| held(&s.person)) else {
                // A drop-in seat its person gave up or had freed (task 238): theirs again
                // while nobody holds it, else taken.
                if let Some(index) = self.seats.iter().position(|s| held(&s.former)) {
                    if self.seats[index].person.is_none() {
                        return self.reclaim(id, index, token, name);
                    }
                    let taker = self.seats[index].name();
                    let detail = format!(
                        "the seat you held is {taker}'s now; drop in again to take another free \
                         seat"
                    );
                    return self.refuse(id, RefuseReason::SeatTaken, detail);
                }
                self.fail(ip);
                let detail = "this seat token belongs to no seat of this server's match".into();
                return self.refuse(id, RefuseReason::UnknownToken, detail);
            };
            if let Some(old) = self.seats[index].conn.take() {
                send(
                    &self.conns,
                    old,
                    &ServerMessage::Bye {
                        reason: "this seat was joined from another connection".into(),
                    },
                );
                close(&self.conns, old, "replaced");
                if let Some(conn) = self.conns.get_mut(&old) {
                    conn.seat = None;
                    conn.following = false;
                }
            }
            // On an open or password server a new name must be allowed; one that is not
            // leaves the name the seat had.
            let allowed = !keyless || self.name_problem(&typed, Some(index)).is_none();
            if let Some(person) = self.seats[index].person.as_mut() {
                if !name.is_empty() && allowed {
                    person.name = name;
                }
                person.address = Some(address);
            }
            self.failures.remove(&ip);
            return self.admit(id, index as u32, token);
        }
        let host = match &key {
            Some(key) => match self.db.check_key(key) {
                Ok(KeyCheck::Fresh { host }) => host,
                Ok(KeyCheck::Used) => {
                    self.fail(ip);
                    let detail = "this key was used already; ask for a new one".into();
                    return self.refuse(id, RefuseReason::KeyUsed, detail);
                }
                Ok(KeyCheck::Unknown) => {
                    self.fail(ip);
                    let detail = "unknown key".into();
                    return self.refuse(id, RefuseReason::UnknownKey, detail);
                }
                Err(error) => {
                    let detail = format!("the server cannot read its keys: {error}");
                    return self.refuse(id, RefuseReason::BadHello, detail);
                }
            },
            // Neither key nor token (task 263): the admission decides, then the name and the
            // slots this address holds.
            None => {
                if let Err((reason, detail)) = self.keyless_admitted(ip, password.as_deref()) {
                    return self.refuse(id, reason, detail);
                }
                if let Some((reason, detail)) = self.name_problem(&typed, None) {
                    return self.refuse(id, reason, detail);
                }
                let limit = self.config.limits.slots_per_address as usize;
                let held = self.slots_from(&address);
                if limit > 0 && held >= limit {
                    let detail = format!(
                        "too many slots from your address: it holds {held}, the most this server \
                         allows"
                    );
                    return self.refuse(id, RefuseReason::TooManySlots, detail);
                }
                false
            }
        };
        let drop_in = self.setup.drop_in && self.phase == Phase::Playing;
        let index = if drop_in {
            // A drop-in match (task 238): the person picks one of the free seats; with one,
            // the pick is skipped. The key is used only once a seat is taken.
            let free = self.free_seats();
            let only = (free.len() == 1).then(|| free[0].seat);
            match pick.filter(|s| free.iter().any(|f| f.seat == *s)).or(only) {
                Some(seat) if pick.is_none_or(|p| p == seat) => {
                    // An open world's fresh slot needs room for a new start (task 260).
                    if let Err(detail) = self.room_for(seat as usize) {
                        return self.refuse(id, RefuseReason::NoRoom, detail);
                    }
                    seat as usize
                }
                _ if free.is_empty() => {
                    let detail = "match full: no seat is free to take".into();
                    return self.refuse(id, RefuseReason::MatchFull, detail);
                }
                _ => {
                    send(&self.conns, id, &ServerMessage::Seats { seats: free });
                    return;
                }
            }
        } else {
            let Some(index) = self
                .seats
                .iter()
                .position(|s| s.human && s.person.is_none())
            else {
                let detail = "every seat is taken".into();
                return self.refuse(id, RefuseReason::MatchFull, detail);
            };
            index
        };
        if let Some(key) = &key {
            match self.db.use_key(key) {
                Ok(true) => {}
                Ok(false) => {
                    self.fail(ip);
                    let detail = "this key was used already; ask for a new one".into();
                    return self.refuse(id, RefuseReason::KeyUsed, detail);
                }
                Err(error) => {
                    let detail = format!("the server cannot use the key: {error}");
                    return self.refuse(id, RefuseReason::BadHello, detail);
                }
            }
        }
        let token = match keys::new_token() {
            Ok(token) => token,
            Err(error) => {
                let detail = format!("the server cannot make a seat token: {error}");
                return self.refuse(id, RefuseReason::BadHello, detail);
            }
        };
        self.seats[index].person = Some(Person {
            token_digest: keys::digest(&token),
            name: if name.is_empty() {
                format!("Player {}", index + 1)
            } else {
                name
            },
            host,
            address: Some(address),
            adviser: AwayAdviser::default(),
        });
        // A new person: the last one's away adviser goes with them (task 261).
        if let Some(advisers) = self.advisers.as_mut() {
            advisers.forget(self.seats[index].player());
        }
        // A suspension carried over from an earlier match holds the same person's new seat
        // (task 264).
        self.rebind_suspensions(index);
        self.seats[index].ready = false;
        self.seats[index].away_since = None;
        self.failures.remove(&ip);
        let fresh = self.setup.open_world
            && self
                .core
                .as_ref()
                .is_some_and(|core| core.world().is_dormant(self.seats[index].player()));
        self.admit(id, index as u32, token);
        if fresh {
            self.enter_world(index);
        } else if drop_in {
            self.announce_join(index);
        }
    }

    /// Whether an open world's free slot has room for a new start (task 260): always for an
    /// abandoned domain and in other matches.
    fn room_for(&self, index: usize) -> Result<(), String> {
        let Some(core) = self.core.as_ref() else {
            return Ok(());
        };
        let player = self.seats[index].player();
        if !self.setup.open_world || !core.world().is_dormant(player) {
            return Ok(());
        }
        core.world().open_start_site(player).map(|_| ())
    }

    /// A person takes a fresh slot of an open world (task 260): the slot wakes at the next
    /// tick (a journal entry every follower applies) and everyone reads
    /// "<name> enters the world as <race>".
    fn enter_world(&mut self, index: usize) {
        let player = self.seats[index].player();
        self.inputs.push(Pending {
            seat: index as u32,
            seq: SERVER_SEQ,
            input: Input::TakeSlot(player),
        });
        let text = format!(
            "{} enters the world as {}",
            self.seats[index].name(),
            self.race(index)
        );
        log(&self.config, &text);
        self.broadcast(&ServerMessage::Notice { text });
    }

    /// A drop-in seat taken back by the token of the person who gave it up or had it freed
    /// (task 238).
    fn reclaim(&mut self, id: u64, index: usize, token: String, name: String) {
        let ip = self.conns[&id].ip;
        let address = self.conns[&id].address.clone();
        let mut person = self.seats[index].former.take();
        // A name another active player has, or one an open server does not allow, leaves the
        // name the seat had.
        let allowed = !self.admission.keyless() || self.name_problem(&name, Some(index)).is_none();
        if let Some(person) = person.as_mut() {
            if !name.is_empty() && allowed {
                person.name = name;
            }
            person.address = Some(address);
        }
        self.seats[index].person = person;
        self.seats[index].away_since = None;
        self.failures.remove(&ip);
        self.admit(id, index as u32, token);
        self.announce_join(index);
    }

    /// Tells everyone a person dropped in: "<name> joins as <race>".
    fn announce_join(&mut self, index: usize) {
        let text = format!("{} joins as {}", self.seats[index].name(), self.race(index));
        log(&self.config, &text);
        self.broadcast(&ServerMessage::Notice { text });
    }

    /// The name of a seat's faction (its race or nation), as the world has it.
    fn race(&self, index: usize) -> String {
        let player = self.seats[index].player();
        let faction = self
            .core
            .as_ref()
            .and_then(|core| core.world().players().find(|p| p.id == player))
            .map(|p| p.faction)
            .or_else(|| self.rules.id_of(&self.seats[index].faction));
        faction.map_or_else(
            || self.seats[index].faction.clone(),
            |id| self.rules.def(id).name.clone(),
        )
    }

    /// The leader's tick (0 before the match is built).
    fn tick(&self) -> u64 {
        self.core.as_ref().map_or(0, |c| c.world().tick())
    }

    /// Whether anyone with a key may take the seat now: a drop-in match under way, a human
    /// seat nobody holds, its player neither defeated nor ascended (task 238).
    fn is_free(&self, index: usize) -> bool {
        let seat = &self.seats[index];
        self.setup.drop_in
            && self.phase == Phase::Playing
            && seat.human
            && seat.person.is_none()
            && !self.resetting.contains(&seat.index)
            && self.core.as_ref().is_some_and(|core| {
                // An open world's free slot is dormant (task 260).
                let status = core.world().player_status(seat.player());
                status == Some(rom_sim::PlayerStatus::Playing)
                    || (self.setup.open_world && status == Some(rom_sim::PlayerStatus::Dormant))
            })
    }

    /// The seats free to take, as the seat pick shows them.
    fn free_seats(&self) -> Vec<FreeSeat> {
        let Some(core) = self.core.as_ref() else {
            return Vec::new();
        };
        let world = core.world();
        (0..self.seats.len())
            .filter(|index| self.is_free(*index))
            .map(|index| {
                let player = self.seats[index].player();
                let age = world.players().find(|p| p.id == player).map(|p| p.age);
                FreeSeat {
                    seat: index as u32,
                    player: player.0,
                    faction: self.seats[index].faction.clone(),
                    race: self.race(index),
                    age: age.map_or_else(String::new, |id| self.rules.def(id).name.clone()),
                    age_ordinal: age
                        .and_then(|id| self.rules.ages.get(&id))
                        .map_or(0, |a| a.ordinal),
                    score: world.score(player),
                    cities: world.cities(player).len() as u32,
                    fresh: world.is_dormant(player),
                    home: if self.setup.open_world {
                        world
                            .slot_home(player)
                            .and_then(|b| world.body(b))
                            .map(|b| b.name.clone())
                            .unwrap_or_default()
                    } else {
                        String::new()
                    },
                }
            })
            .collect()
    }

    /// Game ticks a seat's person has been disconnected during play, if they are.
    fn away_ticks(&self, seat: &Seat) -> Option<u64> {
        if self.phase != Phase::Playing || seat.person.is_none() || seat.conn.is_some() {
            return None;
        }
        seat.away_since.map(|t| self.tick().saturating_sub(t))
    }

    /// A drop-in seat's person gives it up at once (task 238): a computer plays it, anyone may
    /// take it, and their token takes it back while nobody has.
    fn vacate(&mut self, id: u64, seat: u32) -> Result<(), String> {
        let index = seat as usize;
        if !self.setup.drop_in {
            return Err("only a drop-in match lets a player leave the seat".into());
        }
        if self.phase != Phase::Playing {
            return Err("the match is not under way".into());
        }
        // A suspended domain waits for its person (task 264).
        if self.seat_suspension(index).is_some() {
            return Err(
                "you are suspended: your seat stays yours until the suspension ends".into(),
            );
        }
        let was_running = self.running();
        let name = self.seats[index].name();
        let race = self.race(index);
        self.seats[index].former = self.seats[index].person.take().map(forget_address);
        self.seats[index].conn = None;
        self.seats[index].away_since = None;
        self.seats[index].ready = false;
        send(
            &self.conns,
            id,
            &ServerMessage::Bye {
                reason: "you left your seat; it is free to take".into(),
            },
        );
        close(&self.conns, id, "left the seat");
        if let Some(conn) = self.conns.get_mut(&id) {
            conn.seat = None;
            conn.following = false;
        }
        if self.setup.open_world {
            // An open world's domain stays idle under nobody (task 260).
            self.idle(seat);
        } else if self.seats[index].state != SeatState::Computer {
            self.take_over(seat);
        }
        let text = format!("{name} left the seat: {race} is free to take");
        log(&self.config, &text);
        self.broadcast(&ServerMessage::Notice { text });
        self.after_change(was_running);
        self.store_or_log();
        self.lobby_changed();
        Ok(())
    }

    /// The admin frees a drop-in seat whose person has been disconnected for at least
    /// `seat_free_after` game ticks (task 238); before that it is refused with the time still
    /// to wait. A computer plays the seat and anyone may take it; the person's token takes it
    /// back while nobody has.
    fn free_seat(&mut self, seat: u32, by: &str) -> Result<String, String> {
        let index = seat as usize;
        if !self.setup.drop_in {
            return Err("only a drop-in match frees seats".into());
        }
        if self.phase != Phase::Playing {
            return Err("the match is not under way".into());
        }
        let Some(held) = self.seats.get(index) else {
            return Err(format!("there is no seat {seat}"));
        };
        if held.person.is_none() {
            return Err(format!("nobody holds seat {seat}"));
        }
        let name = held.name();
        if held.conn.is_some() {
            return Err(format!("{name} is connected: seat {seat} stays theirs"));
        }
        // A suspended seat is not freed: its person comes back to it (task 264).
        if self.seat_suspension(index).is_some() {
            return Err(format!(
                "{name} is suspended: seat {seat} stays theirs until the suspension ends"
            ));
        }
        let away = self.away_ticks(held).unwrap_or(0);
        let after = self.config.seat_free_after;
        if away < after {
            return Err(format!(
                "{name} has been away for {}; seat {seat} may be freed in {} more",
                game_minutes(away),
                game_minutes(after - away)
            ));
        }
        let was_running = self.running();
        let race = self.race(index);
        self.seats[index].former = self.seats[index].person.take().map(forget_address);
        self.seats[index].away_since = None;
        self.seats[index].ready = false;
        if self.setup.open_world {
            self.idle(seat);
        } else if self.seats[index].state != SeatState::Computer {
            self.take_over(seat);
        }
        let text = format!(
            "{by} freed {name}'s seat after {} away: {race} is free to take",
            game_minutes(away)
        );
        log(&self.config, &text);
        self.broadcast(&ServerMessage::Notice { text: text.clone() });
        self.after_change(was_running);
        self.store_or_log();
        self.lobby_changed();
        Ok(text)
    }

    /// Ends the session of a seat's person (task 263): told why, disconnected, the seat stays
    /// theirs and is played as away (the disconnect policy; in an open world, nothing plays
    /// it). Their seat token brings them back.
    fn kick(&mut self, seat: u32) -> Result<String, String> {
        let index = seat as usize;
        let Some(held) = self.seats.get(index) else {
            return Err(format!("there is no seat {seat}"));
        };
        if held.person.is_none() {
            return Err(format!("nobody holds seat {seat}"));
        }
        let name = held.name();
        let Some(id) = held.conn else {
            return Err(format!("{name} is not connected"));
        };
        let was_running = self.running();
        self.seats[index].conn = None;
        send(
            &self.conns,
            id,
            &ServerMessage::Bye {
                reason: "the admin ended your session; your seat stays yours".into(),
            },
        );
        close(&self.conns, id, "kicked");
        if let Some(conn) = self.conns.get_mut(&id) {
            conn.seat = None;
            conn.following = false;
        }
        let text = format!("{name}'s session was ended by the admin; seat {seat} stays theirs");
        log(&self.config, &text);
        self.dropped(seat);
        self.after_change(was_running);
        self.store_or_log();
        self.lobby_changed();
        Ok(text)
    }

    /// Bans a seat's person (task 263): the ban (their seat token's and address's digests,
    /// their name, the reason, how long) goes into `server.db`, the token is withdrawn, the
    /// person is told and sent away, and the seat is freed as if vacated: in an open world its
    /// domain stays idle until someone takes it.
    fn ban(&mut self, seat: u32, length: Option<Duration>, reason: &str) -> Result<String, String> {
        let index = seat as usize;
        let Some(held) = self.seats.get(index) else {
            return Err(format!("there is no seat {seat}"));
        };
        let Some(person) = held.person.clone() else {
            return Err(format!("nobody holds seat {seat}"));
        };
        let address = person.address.clone().or_else(|| {
            held.conn
                .and_then(|id| self.conns.get(&id))
                .map(|c| c.address.clone())
        });
        let id = self
            .db
            .add_ban(&NewBan {
                token_digest: Some(person.token_digest.clone()),
                address_digest: address,
                name: person.name.clone(),
                reason: reason.to_owned(),
                length,
            })
            .map_err(|e| format!("the ban could not be stored: {e}"))?;
        let was_running = self.running();
        let race = self.race(index);
        if let Some(conn) = self.seats[index].conn.take() {
            send(
                &self.conns,
                conn,
                &ServerMessage::Bye {
                    reason: if reason.is_empty() {
                        "You were banned from this server.".into()
                    } else {
                        format!("You were banned from this server: {reason}")
                    },
                },
            );
            close(&self.conns, conn, "banned");
            if let Some(conn) = self.conns.get_mut(&conn) {
                conn.seat = None;
                conn.following = false;
            }
        }
        self.seats[index].person = None;
        self.seats[index].away_since = None;
        self.seats[index].ready = false;
        match self.phase {
            Phase::Playing if self.setup.open_world => self.idle(seat),
            Phase::Playing => {
                if self.seats[index].state != SeatState::Computer {
                    self.take_over(seat);
                }
            }
            Phase::Lobby | Phase::Countdown(_) => {
                self.seats[index].state = SeatState::Open;
                self.check_countdown();
            }
            Phase::Stopped => {}
        }
        let lasting = match length {
            Some(length) => format!("for {} h", length.as_secs().div_ceil(3600)),
            None => "for good".into(),
        };
        let text = if self.setup.drop_in && self.phase == Phase::Playing {
            format!(
                "{} was banned {lasting} (ban {id}): {race} is free to take",
                person.name
            )
        } else {
            format!("{} was banned {lasting} (ban {id})", person.name)
        };
        log(&self.config, &text);
        self.broadcast(&ServerMessage::Notice {
            text: format!("{} was banned by the admin", person.name),
        });
        self.after_change(was_running);
        self.store_or_log();
        self.lobby_changed();
        Ok(text)
    }

    /// The suspension in force on a seat's person (task 264), as last read.
    fn seat_suspension(&self, index: usize) -> Option<&Suspension> {
        let person = self.seats.get(index)?.person.as_ref()?;
        self.suspensions
            .iter()
            .find(|s| s.token_digest.as_deref() == Some(person.token_digest.as_str()))
    }

    /// What a seat's person is told of their suspension while it lasts (task 264).
    fn suspension_message(&self, index: usize) -> Option<ServerMessage> {
        let suspension = self.seat_suspension(index)?;
        let suspended = self
            .core
            .as_ref()
            .is_some_and(|c| c.world().is_suspended(self.seats[index].player()));
        suspended.then(|| ServerMessage::Suspension {
            suspended: true,
            until: suspension.until,
            reason: suspension.reason.clone(),
        })
    }

    /// Suspends a seat's person (task 264): the suspension (their seat token's and address's
    /// digests, their name, the reason, how long) goes into `server.db`, and during play the
    /// world is told at once: the entry is in the next turn's journal. They keep their seat and
    /// may watch.
    fn suspend(
        &mut self,
        seat: u32,
        length: Option<Duration>,
        reason: &str,
    ) -> Result<String, String> {
        let index = seat as usize;
        let Some(held) = self.seats.get(index) else {
            return Err(format!("there is no seat {seat}"));
        };
        let Some(person) = held.person.clone() else {
            return Err(format!("nobody holds seat {seat}"));
        };
        if let Some(already) = self.seat_suspension(index) {
            return Err(format!(
                "{} is suspended already (suspension {})",
                person.name, already.id
            ));
        }
        let address = person.address.clone().or_else(|| {
            held.conn
                .and_then(|id| self.conns.get(&id))
                .map(|c| c.address.clone())
        });
        let id = self
            .db
            .add_suspension(&NewBan {
                token_digest: Some(person.token_digest.clone()),
                address_digest: address,
                name: person.name.clone(),
                reason: reason.to_owned(),
                length,
            })
            .map_err(|e| format!("the suspension could not be stored: {e}"))?;
        let lasting = match length {
            Some(length) => format!("for {} h", length.as_secs().div_ceil(3600)),
            None => "until lifted".into(),
        };
        let text = format!("{} was suspended {lasting} (suspension {id})", person.name);
        log(&self.config, &text);
        self.follow_suspensions();
        Ok(text)
    }

    /// Lifts a suspension by its number, or every one (task 264); during play the world is
    /// told at once.
    fn unsuspend(&mut self, id: Option<i64>) -> Result<String, String> {
        let failed = |e: NetError| format!("the suspensions could not be changed: {e}");
        let text = match id {
            Some(id) => {
                if !self.db.remove_suspension(id).map_err(failed)? {
                    return Err(format!("no suspension {id}"));
                }
                format!("lifted suspension {id}")
            }
            None => {
                let lifted = self.db.remove_all_suspensions().map_err(failed)?;
                format!("lifted {lifted} suspension(s)")
            }
        };
        log(&self.config, &text);
        self.follow_suspensions();
        Ok(text)
    }

    /// Reads the suspensions in force (forgetting those that ran out) and, during play, makes
    /// the world follow them (task 264): a held seat whose person is suspended is suspended in
    /// the world, any other player is not. Each change is the server's entry in the next turn's
    /// journal; everyone reads a notice with the player's name (never the reason), and the
    /// person is told.
    fn follow_suspensions(&mut self) {
        self.suspensions_at = Some(Instant::now());
        match self.db.suspensions() {
            Ok(rows) => self.suspensions = rows,
            Err(error) => {
                log(
                    &self.config,
                    &format!("the suspensions cannot be read: {error}"),
                );
                return;
            }
        }
        if self.phase != Phase::Playing {
            return;
        }
        let wanted: std::collections::BTreeSet<PlayerId> = (0..self.seats.len())
            .filter(|i| self.seats[*i].human && self.seat_suspension(*i).is_some())
            .map(|i| self.seats[i].player())
            .collect();
        let Some(core) = self.core.as_mut() else {
            return;
        };
        let now_suspended: Vec<PlayerId> = core.world().suspended_players().collect();
        let mut changes = Vec::new();
        for player in now_suspended {
            if !wanted.contains(&player) {
                changes.push((player, core.apply(Input::Unsuspend(player)), false));
            }
        }
        for player in &wanted {
            if !core.world().is_suspended(*player) {
                changes.push((*player, core.apply(Input::Suspend(*player)), true));
            }
        }
        if changes.is_empty() {
            return;
        }
        let tick = core.world().tick();
        for (player, outcome, on) in changes {
            let index = self
                .seats
                .iter()
                .position(|s| s.player() == player)
                .unwrap_or(usize::MAX);
            let name = self
                .seats
                .get(index)
                .map_or_else(|| format!("Player {}", player.0), Seat::name);
            if let Err(error) = outcome {
                log(
                    &self.config,
                    &format!("tick {tick}: {name}'s suspension could not change: {error}"),
                );
                continue;
            }
            let text = if on {
                format!("{name} was suspended by the admin")
            } else {
                format!("{name} is no longer suspended")
            };
            log(&self.config, &format!("tick {tick}: {text}"));
            self.broadcast(&ServerMessage::Notice { text });
            let Some(seat) = self.seats.get_mut(index) else {
                continue;
            };
            // Time suspended does not count as away time: the away clock starts afresh.
            if !on && seat.person.is_some() && seat.conn.is_none() {
                seat.away_since = Some(tick);
            }
            let message = if on {
                self.suspension_message(index)
            } else {
                Some(ServerMessage::Suspension {
                    suspended: false,
                    until: None,
                    reason: String::new(),
                })
            };
            if let (Some(id), Some(message)) = (self.seats[index].conn, message) {
                send(&self.conns, id, &message);
            }
        }
        self.store_or_log();
        self.lobby_changed();
    }

    /// A new person in a seat takes over the suspensions made from their address whose seat
    /// token nobody here holds (task 264: a suspension carried over from an earlier match).
    fn rebind_suspensions(&mut self, index: usize) {
        let Some(person) = self.seats[index].person.as_ref() else {
            return;
        };
        let Some(address) = person.address.clone() else {
            return;
        };
        let token = person.token_digest.clone();
        let held: Vec<&str> = self
            .seats
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .filter_map(|(_, s)| s.person.as_ref().map(|p| p.token_digest.as_str()))
            .collect();
        match self.db.rebind_suspensions(&address, &token, &held) {
            Ok(true) => self.follow_suspensions(),
            Ok(false) => {}
            Err(error) => log(
                &self.config,
                &format!("the suspensions cannot be read: {error}"),
            ),
        }
    }

    /// Seats an admitted connection and, during play, brings it into the match.
    fn admit(&mut self, id: u64, seat: u32, token: String) {
        let index = seat as usize;
        if let Some(conn) = self.conns.get_mut(&id) {
            conn.seat = Some(seat);
        }
        self.seats[index].conn = Some(id);
        let host = self.seats[index].person.as_ref().is_some_and(|p| p.host);
        log(
            &self.config,
            &format!(
                "{} took seat {seat} (player {}){}",
                self.seats[index].name(),
                seat + 1,
                if host { ", host" } else { "" }
            ),
        );
        send(
            &self.conns,
            id,
            &ServerMessage::Welcome {
                seat,
                seat_token: token,
                host,
                lobby: self.lobby(),
            },
        );
        self.store_or_log();
        if self.phase == Phase::Playing {
            self.join(id, seat);
        } else {
            self.check_countdown();
        }
        self.lobby_changed();
    }

    /// A person joins (or rejoins) the match under way: the setup, a snapshot if the world is
    /// not the one built from it, then the turns.
    fn join(&mut self, id: u64, seat: u32) {
        let index = seat as usize;
        let was_running = self.running();
        let Some(core) = self.core.as_mut() else {
            return;
        };
        if self.seats[index].state == SeatState::Computer {
            core.computers_mut()
                .release_seat(self.seats[index].player());
        }
        self.seats[index].state = SeatState::Connected;
        self.seats[index].wait_until = None;
        self.seats[index].away_since = None;
        let snapshot = self.resumed || core.world().tick() > 0;
        send(&self.conns, id, &self.start_message(snapshot));
        if snapshot {
            self.send_snapshot(id);
        }
        if let Some(conn) = self.conns.get_mut(&id) {
            conn.following = true;
            conn.done = 0;
        }
        // An open world (task 261): the away adviser's affairs kept for this person.
        if self.setup.open_world
            && let Some(person) = &self.seats[index].person
        {
            send(&self.conns, id, &ServerMessage::AwayAdviser(person.adviser));
        }
        // A suspended person watches (task 264): they are told so as they come in.
        if let Some(message) = self.suspension_message(index) {
            send(&self.conns, id, &message);
        }
        self.broadcast(&ServerMessage::Seat {
            seat,
            state: SeatState::Connected,
            wait_seconds: None,
        });
        self.after_change(was_running);
    }

    fn start_message(&self, snapshot: bool) -> ServerMessage {
        ServerMessage::Start {
            setup: self.setup.clone(),
            seat_players: self
                .seats
                .iter()
                .map(|s| SeatPlayer {
                    seat: s.index,
                    player: s.player().0,
                })
                .collect(),
            speed: self.speed,
            wait_for_clients: self.config.wait_for_clients,
            snapshot,
        }
    }

    /// A person's connection is gone.
    fn dropped(&mut self, seat: u32) {
        let index = seat as usize;
        match self.phase {
            Phase::Lobby | Phase::Countdown(_) => {
                self.seats[index].ready = false;
                self.check_countdown();
            }
            Phase::Playing if self.seats[index].person.is_none() => {}
            Phase::Playing => {
                let tick = self.tick();
                self.seats[index].away_since.get_or_insert(tick);
                self.drop_policy(seat);
            }
            Phase::Stopped => {}
        }
    }

    /// What the disconnect policy does to a seat whose person dropped during play.
    fn drop_policy(&mut self, seat: u32) {
        let index = seat as usize;
        // In an open world nothing plays an away person's side (task 260).
        if self.setup.open_world {
            self.idle(seat);
            return;
        }
        match self.config.on_disconnect {
            DisconnectPolicy::PauseThenComputer => {
                self.seats[index].state = SeatState::Waiting;
                self.seats[index].wait_until = Some(Instant::now() + self.config.wait);
                log(
                    &self.config,
                    &format!(
                        "waiting up to {} s for {}",
                        wait_seconds(self.config.wait),
                        self.seats[index].name()
                    ),
                );
                self.broadcast(&ServerMessage::Seat {
                    seat,
                    state: SeatState::Waiting,
                    wait_seconds: Some(wait_seconds(self.config.wait)),
                });
            }
            DisconnectPolicy::Idle => {
                self.seats[index].state = SeatState::Idle;
                self.broadcast(&ServerMessage::Seat {
                    seat,
                    state: SeatState::Idle,
                    wait_seconds: None,
                });
            }
            DisconnectPolicy::Computer => self.take_over(seat),
        }
    }

    /// Nothing plays the seat: its units only do what the simulation does by itself (an open
    /// world, task 260).
    fn idle(&mut self, seat: u32) {
        let index = seat as usize;
        self.seats[index].wait_until = None;
        self.seats[index].state = SeatState::Idle;
        self.broadcast(&ServerMessage::Seat {
            seat,
            state: SeatState::Idle,
            wait_seconds: None,
        });
    }

    /// A computer plays the seat until its person returns.
    fn take_over(&mut self, seat: u32) {
        let index = seat as usize;
        let Some(core) = self.core.as_mut() else {
            return;
        };
        let rules = Arc::clone(core.world().rules());
        let player = self.seats[index].player();
        self.seats[index].wait_until = None;
        match core
            .computers_mut()
            .take_seat(&rules, player, &self.config.takeover, self.setup.seed)
        {
            Ok(()) => self.seats[index].state = SeatState::Computer,
            Err(error) => {
                log(
                    &self.config,
                    &format!("no computer for seat {seat}: {error}"),
                );
                self.seats[index].state = SeatState::Idle;
            }
        }
        let state = self.seats[index].state;
        self.broadcast(&ServerMessage::Seat {
            seat,
            state,
            wait_seconds: None,
        });
    }

    /// Restarts the clock when the match starts running again.
    fn after_change(&mut self, was_running: bool) {
        if !was_running && self.running() {
            self.next_tick = Instant::now();
        }
    }

    /// Starts the countdown when every human seat is taken, connected and ready, and stops it
    /// when that is no longer so.
    fn check_countdown(&mut self) {
        let ready = self
            .seats
            .iter()
            .filter(|s| s.human)
            .all(|s| s.person.is_some() && s.conn.is_some() && s.ready);
        match self.phase {
            Phase::Lobby if ready => {
                if self.config.countdown.is_zero() {
                    self.begin();
                } else {
                    log(
                        &self.config,
                        &format!(
                            "everyone is ready: starting in {} s",
                            self.config.countdown.as_secs()
                        ),
                    );
                    self.phase = Phase::Countdown(Instant::now() + self.config.countdown);
                }
            }
            Phase::Countdown(_) if !ready => {
                log(&self.config, "the countdown is cancelled");
                self.phase = Phase::Lobby;
            }
            _ => {}
        }
    }

    /// Puts a seat in a team (task 195), keeping the setup's list one entry per seat at most,
    /// without trailing nones.
    fn set_team(&mut self, seat: usize, team: u32) {
        let teams = &mut self.setup.teams;
        if teams.len() <= seat {
            teams.resize(seat + 1, 0);
        }
        teams[seat] = team;
        while teams.last() == Some(&0) {
            teams.pop();
        }
    }

    /// A seat as the lobby and the status show it, with its team.
    fn seat_info(&self, seat: &Seat) -> SeatInfo {
        SeatInfo {
            team: self
                .setup
                .teams
                .get(seat.index as usize)
                .copied()
                .unwrap_or(0),
            away_ticks: self.away_ticks(seat),
            free: self.is_free(seat.index as usize),
            away_label: self.away_label(seat),
            suspended: self.seat_suspension(seat.index as usize).is_some(),
            ..seat_info(seat)
        }
    }

    /// Builds the match and starts it; human seats nobody took are played by computers.
    fn begin(&mut self) {
        if matches!(self.phase, Phase::Playing | Phase::Stopped) {
            return;
        }
        // An open world's human seats are its slots, held or not (task 260): nothing plays them.
        let open_world = self.setup.open_world;
        let person = |s: &Seat| s.human && (open_world || s.person.is_some());
        self.setup.humans = self
            .seats
            .iter()
            .filter(|s| person(s))
            .map(|s| s.player().0)
            .collect();
        self.setup.ai = self
            .seats
            .iter()
            .filter(|s| !person(s))
            .map(|s| s.spec.to_string())
            .collect();
        self.setup.factions = self.seats.iter().map(|s| s.faction.clone()).collect();
        log(&self.config, "building the match …");
        let started = Instant::now();
        let built = self
            .setup
            .to_settings()
            .and_then(|settings| settings.build());
        let built = match built {
            Ok(built) => built,
            Err(error) => {
                log(
                    &self.config,
                    &format!("the match could not be built: {error}"),
                );
                self.broadcast(&ServerMessage::Notice {
                    text: format!("the match could not be built: {error}"),
                });
                self.phase = Phase::Lobby;
                return;
            }
        };
        self.core = Some(built.leader());
        self.resumed = false;
        self.phase = Phase::Playing;
        self.last_save = Instant::now();
        for index in 0..self.seats.len() {
            let seat = &self.seats[index];
            if !person(seat) {
                self.seats[index].state = SeatState::Computer;
            } else if seat.person.is_none() {
                self.seats[index].state = self.unheld_state(index);
            } else if seat.conn.is_some() {
                self.seats[index].state = SeatState::Connected;
            } else {
                self.dropped(index as u32);
            }
        }
        self.store_or_log();
        let start = self.start_message(false);
        let ids: Vec<u64> = self
            .conns
            .iter()
            .filter(|(_, c)| c.seat.is_some())
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            send(&self.conns, id, &start);
            if let Some(conn) = self.conns.get_mut(&id) {
                conn.following = true;
                conn.done = 0;
            }
        }
        log(
            &self.config,
            &format!(
                "the match starts ({} ms to build): {} person(s), {} computer(s)",
                started.elapsed().as_millis(),
                self.setup.humans.len(),
                self.setup.ai.len()
            ),
        );
        self.next_tick = Instant::now();
        // Suspensions made in the lobby hold from the first tick (task 264).
        self.follow_suspensions();
        self.lobby_changed();
    }

    /// An order or a visit for the next tick.
    fn input(&mut self, id: u64, seat: u32, seq: u64, input: Input) {
        if self.phase == Phase::Playing && self.seats[seat as usize].state == SeatState::Connected {
            self.inputs.push(Pending { seat, seq, input });
        } else {
            send(
                &self.conns,
                id,
                &ServerMessage::Rejected {
                    seq,
                    reason: "the match is not under way".into(),
                },
            );
        }
    }

    /// Compares a client's hash with the leader's; a snapshot repairs a difference.
    fn hash(&mut self, id: u64, seat: u32, tick: u64, hash: u64) {
        let Some(conn) = self.conns.get(&id) else {
            return;
        };
        if conn.snapshot_tick.is_some_and(|s| tick <= s) {
            return;
        }
        let Some(&ours) = self.hashes.get(&tick) else {
            return;
        };
        self.hash_checks += 1;
        if ours != hash {
            self.desyncs += 1;
            log(
                &self.config,
                &format!(
                    "{} is out of step at tick {tick}: server {ours:016x}, client {hash:016x}; sending a snapshot",
                    self.seats[seat as usize].name()
                ),
            );
            self.send_snapshot(id);
        }
    }

    fn match_info(&self) -> MatchInfo {
        MatchInfo {
            seed: self.setup.seed,
            map_style: self.setup.style.clone().unwrap_or_default(),
            speed_pct: self.speed,
            settings: [(SETUP_SETTING.to_owned(), encode(&self.setup))].into(),
            seats: Vec::new(),
        }
    }

    /// A save of the leader's world now, as bytes.
    fn make_snapshot(&mut self) -> Result<Bytes, String> {
        let began = Instant::now();
        let core = self.core.as_ref().ok_or("no match")?;
        let path = self.db.dir().join("snapshot.rom");
        save_match(&path, core.world(), &self.match_info(), core.computers())?;
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&path);
        self.perf.snapshot_bytes = bytes.len() as u64;
        self.perf.snapshot_micros = micros(began.elapsed());
        Ok(Bytes::from(bytes))
    }

    /// Sends a snapshot of the leader's world; turns from its tick on follow it.
    fn send_snapshot(&mut self, id: u64) {
        let Some(tick) = self.core.as_ref().map(|c| c.world().tick()) else {
            return;
        };
        let bytes = match &self.snapshot {
            Some((at, bytes)) if *at == tick => bytes.clone(),
            _ => match self.make_snapshot() {
                Ok(bytes) => {
                    self.snapshot = Some((tick, bytes.clone()));
                    bytes
                }
                Err(error) => {
                    log(&self.config, &format!("cannot make a snapshot: {error}"));
                    return;
                }
            },
        };
        send(
            &self.conns,
            id,
            &ServerMessage::Snapshot {
                tick,
                bytes: bytes.len() as u64,
            },
        );
        if let Some(conn) = self.conns.get_mut(&id) {
            let _ = conn.tx.send(Out::Frame(Message::Binary(bytes)));
            conn.snapshot_tick = Some(tick);
            conn.last_snapshot = Some(Instant::now());
        }
        self.snapshots_sent += 1;
    }

    /// Saves the match under `name` (the autosave's when `None`); returns the file's name.
    fn save(&mut self, name: Option<String>) -> Option<String> {
        let Some(core) = self.core.as_ref() else {
            log(&self.config, "nothing to save before the match starts");
            return None;
        };
        let file = match name {
            Some(name) => format!("{}.rom", clean_file_name(&name)),
            None => "autosave.rom".to_owned(),
        };
        let path = self.db.saves().join(&file);
        let tick = core.world().tick();
        match save_match(&path, core.world(), &self.match_info(), core.computers()) {
            Ok(()) => {
                self.last_save_name = Some(file.clone());
                self.last_save = Instant::now();
                self.store_or_log();
                log(&self.config, &format!("saved {file} at tick {tick}"));
                Some(file)
            }
            Err(error) => {
                log(&self.config, &format!("cannot save {file}: {error}"));
                None
            }
        }
    }

    fn pause(&mut self, by: String) {
        if self.manual_pause.is_none() {
            log(&self.config, &format!("{by} paused the match"));
            self.broadcast(&ServerMessage::Pause { by: by.clone() });
            self.manual_pause = Some(by);
        }
    }

    fn resume_play(&mut self, by: String) {
        if self.manual_pause.is_some() {
            let was_running = self.running();
            self.manual_pause = None;
            log(&self.config, &format!("{by} resumed the match"));
            self.broadcast(&ServerMessage::Resume { by });
            self.after_change(was_running);
        }
    }

    fn set_speed(&mut self, pct: u32, by: String) {
        self.speed = pct.clamp(1, 10_000);
        log(
            &self.config,
            &format!("{by} set the speed to {} %", self.speed),
        );
        self.broadcast(&ServerMessage::Speed {
            pct: self.speed,
            by,
        });
        self.store_or_log();
        self.lobby_changed();
    }

    fn chat(&mut self, seat: u32, channel: Channel, text: &str) {
        let text: String = text
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(CHAT_LIMIT)
            .collect();
        if text.is_empty() {
            return;
        }
        let from = self.seats[seat as usize].name();
        let team = |s: u32| {
            self.core.as_ref().and_then(|core| {
                core.world()
                    .players()
                    .find(|p| p.id == PlayerId(s + 1))
                    .map(|p| p.team)
            })
        };
        let sender_team = team(seat);
        match channel {
            Channel::All => log(&self.config, &format!("chat {from}: {text}")),
            Channel::Allies => log(&self.config, &format!("chat to allies from {from}")),
        }
        let frame = Message::text(encode(&ServerMessage::Chat {
            channel,
            text,
            from,
            seat: Some(seat),
        }));
        for conn in self.conns.values() {
            let Some(to) = conn.seat else { continue };
            let allowed = match channel {
                Channel::All => true,
                Channel::Allies => to == seat || (sender_team.is_some() && team(to) == sender_team),
            };
            if allowed {
                let _ = conn.tx.send(Out::Frame(frame.clone()));
            }
        }
    }

    fn operator(&mut self, operator: Operator) {
        let by = "the server".to_owned();
        match operator {
            Operator::Start => {
                if self.phase == Phase::Playing {
                    log(&self.config, "the match has started already");
                } else {
                    log(&self.config, "the operator starts the match");
                    self.begin();
                }
            }
            Operator::Pause => {
                if self.phase == Phase::Playing {
                    self.pause(by);
                }
            }
            Operator::Resume => self.resume_play(by),
            Operator::Speed(pct) => self.set_speed(pct, by),
            Operator::Save(name) => {
                self.save(name);
            }
            Operator::Stop => self.stop(),
        }
    }

    /// Saves, says goodbye to everyone and ends.
    fn stop(&mut self) {
        if self.phase == Phase::Stopped {
            return;
        }
        if self.core.is_some() {
            self.save(None);
        } else {
            self.store_or_log();
        }
        self.broadcast(&ServerMessage::Bye {
            reason: "the server stopped".into(),
        });
        for id in self.conns.keys() {
            close(&self.conns, *id, "the server stopped");
        }
        self.phase = Phase::Stopped;
        log(&self.config, "stopped");
    }

    /// Sends a message to every seated connection.
    fn broadcast(&self, message: &ServerMessage) {
        let frame = Message::text(encode(message));
        for conn in self.conns.values().filter(|c| c.seat.is_some()) {
            let _ = conn.tx.send(Out::Frame(frame.clone()));
        }
    }

    fn lobby_changed(&self) {
        self.broadcast(&ServerMessage::Lobby(self.lobby()));
    }

    fn phase_name(&self) -> &'static str {
        match self.phase {
            Phase::Lobby => "lobby",
            Phase::Countdown(_) => "countdown",
            Phase::Playing if self.finished.is_some() => "finished",
            Phase::Playing => "playing",
            Phase::Stopped => "stopped",
        }
    }

    fn lobby(&self) -> Lobby {
        Lobby {
            // The roster shown is the one in force; the setup a follower builds from is the
            // `Start` message's.
            settings: MatchSetup {
                curfew: self.curfew_roster(),
                ..self.setup.clone()
            },
            seats: self.seats.iter().map(|s| self.seat_info(s)).collect(),
            phase: self.phase_name().into(),
            countdown: match self.phase {
                Phase::Countdown(until) => Some(
                    until
                        .saturating_duration_since(Instant::now())
                        .as_secs_f64()
                        .ceil() as u32,
                ),
                _ => None,
            },
            speed: self.speed,
            teams_locked: self.teams_locked,
        }
    }

    /// Updates what `GET /status` shows.
    fn publish(&mut self) {
        if self
            .key_counts_at
            .is_none_or(|t| t.elapsed() > Duration::from_secs(1))
        {
            if let Ok(counts) = self.db.key_counts() {
                self.key_counts = counts;
            }
            // Counting also forgets the bans that have run out (task 263).
            if let Ok(bans) = self.db.bans() {
                self.ban_count = bans.len() as u32;
            }
            self.key_counts_at = Some(Instant::now());
        }
        let status = Status {
            game: "ascension".into(),
            version: VERSION.into(),
            protocol: PROTOCOL,
            rules: crate::protocol::rules(),
            phase: self.phase_name().into(),
            running: self.running(),
            tick: self.core.as_ref().map_or(0, |c| c.world().tick()),
            speed: self.speed,
            paused_by: self.manual_pause.clone(),
            waiting_for: self
                .seats
                .iter()
                .filter(|s| s.state == SeatState::Waiting)
                .map(Seat::name)
                .collect(),
            seats: self.seats.iter().map(|s| self.seat_info(s)).collect(),
            keys: self.key_counts,
            connections: self.conns.len() as u32,
            hash_checks: self.hash_checks,
            desyncs: self.desyncs,
            snapshots_sent: self.snapshots_sent,
            last_save: self.last_save_name.clone(),
            on_disconnect: self.config.on_disconnect.key().into(),
            curfew: self.curfew_roster(),
            curfew_on: self.core.as_ref().is_some_and(|c| c.world().curfew()),
            end_tick: self.finished.as_ref().map(|(end, _)| end.tick),
            end_reason: self
                .finished
                .as_ref()
                .map(|(end, _)| crate::report::end_key(end.reason).to_owned()),
            ranking: self
                .finished
                .as_ref()
                .map(|(_, ranking)| ranking.clone())
                .unwrap_or_default(),
            drop_in: self.setup.drop_in,
            free_seats: (0..self.seats.len()).filter(|i| self.is_free(*i)).count() as u32,
            seat_free_after: self.config.seat_free_after,
            open_world: self.setup.open_world,
            active_players: self.core.as_ref().map_or(0, |core| {
                let world = core.world();
                world
                    .players()
                    .filter(|p| {
                        p.id != PlayerId(0)
                            && !matches!(
                                world.player_status(p.id),
                                Some(
                                    rom_sim::PlayerStatus::Dormant
                                        | rom_sim::PlayerStatus::Defeated
                                )
                            )
                    })
                    .count() as u32
            }),
            admission: self.admission.key().into(),
            slots_per_address: self.config.limits.slots_per_address,
            bans: self.ban_count,
            suspensions: self.suspensions.len() as u32,
            perf: self.perf.view(),
        };
        if let Ok(mut shared) = self.status.lock() {
            *shared = status;
        }
    }
}

fn seat_info(seat: &Seat) -> SeatInfo {
    SeatInfo {
        seat: seat.index,
        player: seat.player().0,
        kind: if seat.human {
            SeatKind::Human
        } else {
            SeatKind::Computer
        },
        name: seat.name(),
        faction: seat.faction.clone(),
        ready: seat.ready,
        connected: seat.conn.is_some(),
        state: seat.state,
        host: seat.person.as_ref().is_some_and(|p| p.host),
        team: 0,
        away_ticks: None,
        free: false,
        held: seat.person.is_some(),
        away_label: String::new(),
        suspended: false,
    }
}

/// A person who gave up a seat: their address is not kept a moment longer (task 263).
fn forget_address(person: Person) -> Person {
    Person {
        address: None,
        ..person
    }
}

/// A ban as its person is told: the reason and when it ends.
fn banned_text(ban: &Ban) -> String {
    let mut text = "banned: the admin banned you from this server".to_owned();
    if !ban.reason.is_empty() {
        text.push_str(&format!(" ({})", ban.reason));
    }
    match ban.until {
        Some(until) => {
            let left = until.saturating_sub(crate::state::unix_now()).max(0) as u64;
            let hours = left.div_ceil(3600).max(1);
            text.push_str(&format!(
                "; it ends in {hours} hour{}",
                if hours == 1 { "" } else { "s" }
            ));
        }
        None => text.push_str("; it does not end"),
    }
    text
}

/// Game time of `ticks` in words: "12 game minutes".
fn game_minutes(ticks: u64) -> String {
    let minutes = ticks / (60 * 20);
    if minutes == 0 {
        format!("{} game seconds", ticks / 20)
    } else if minutes == 1 {
        "1 game minute".into()
    } else {
        format!("{minutes} game minutes")
    }
}

/// Whole seconds of a wait, rounded up.
fn wait_seconds(wait: Duration) -> u32 {
    wait.as_secs_f64().ceil() as u32
}

/// A person's name as shown: trimmed, without control characters, at most 32 characters.
fn clean_name(name: &str) -> String {
    name.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(32)
        .collect()
}

/// A save's name as a file name: letters, digits, `-` and `_`, at most 40 characters.
fn clean_file_name(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(40)
        .collect();
    if name.is_empty() { "save".into() } else { name }
}

/// Queues a message for one connection.
fn send(conns: &BTreeMap<u64, Conn>, id: u64, message: &ServerMessage) {
    if let Some(conn) = conns.get(&id) {
        let _ = conn.tx.send(Out::Frame(Message::text(encode(message))));
    }
}

/// Closes one connection.
fn close(conns: &BTreeMap<u64, Conn>, id: u64, reason: &str) {
    if let Some(conn) = conns.get(&id) {
        let _ = conn.tx.send(Out::Close(reason.into()));
    }
}

#[cfg(test)]
mod perf_tests {
    use super::{PERF_WINDOW, Perf};
    use std::time::Duration;

    /// The recent mean and longest tick follow the window as it moves (task 262).
    #[test]
    fn the_recent_figures_cover_the_last_window() {
        let mut perf = Perf::default();
        let ms = |m: u64| Duration::from_millis(m);
        perf.led(ms(9));
        for _ in 1..PERF_WINDOW {
            perf.led(ms(1));
        }
        let view = perf.view();
        assert_eq!(view.recent_max_micros, 9_000);
        assert_eq!(view.ticks, PERF_WINDOW as u64);
        // The 9 ms tick leaves the window; a hashed tick counts without its hash.
        perf.hashed(ms(50));
        perf.led(ms(52));
        let view = perf.view();
        assert_eq!(view.recent_max_micros, 2_000);
        assert_eq!(
            view.recent_mean_micros,
            (2_000 + 1_000 * (PERF_WINDOW as u64 - 1)) / PERF_WINDOW as u64
        );
        assert_eq!(view.hash_micros, 50_000);
        assert_eq!(
            view.lead_micros,
            9_000 + 1_000 * (PERF_WINDOW as u64 - 1) + 52_000
        );
    }
}
