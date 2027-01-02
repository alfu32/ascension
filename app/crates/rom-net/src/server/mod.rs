// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The game server: one match per process. A hub thread owns the lobby, the seats and the
//! leader `MatchCore`, and steps the match at its speed; one thread per connection carries
//! frames between its socket and the hub. `GET <path>status` answers JSON; `<path>ws` is the
//! WebSocket; `<path>admin/` is the operator's page when a password or a token is set (task
//! 187). Behind a proxy that takes `<path>` off, the same addresses answer without it (task 188).
//! Task 263: how strangers are admitted ([`Admission`]), limits per network address, kicks and
//! bans. Task 264: suspensions.

mod admin;
mod hub;

use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rom_match::Spec;
use tungstenite::Message;
use tungstenite::protocol::WebSocketConfig;

use crate::NetError;
use crate::protocol::{ClientMessage, MapSpec, decode_client};
use crate::state::{KeyCounts, StateDb};
use crate::transport::{self, Out, Prefixed};

pub(crate) use admin::utc_text;
pub use admin::{AdminConfig, AdminSecret, check_curfew, page_file as admin_page_file};
pub use hub::{ServerPerf, Status};

/// How long a seat's person must have been disconnected before the admin may free the seat
/// (task 238): 30 game minutes, in ticks; it follows the game's speed.
pub const SEAT_FREE_AFTER: u64 = 30 * 60 * 20;

/// How a server admits people who have neither a key nor a seat token (task 263). A key and a
/// seat token admit in every mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Admission {
    /// One-time keys only.
    #[default]
    Key,
    /// Anyone may take a free slot; the seat token they get brings them back.
    Open,
    /// Like open, with the password the operator set.
    Password,
}

impl Admission {
    /// Reads `key`, `open` or `password`.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "key" => Some(Self::Key),
            "open" => Some(Self::Open),
            "password" => Some(Self::Password),
            _ => None,
        }
    }

    /// The name [`Admission::parse`] reads.
    pub fn key(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Open => "open",
            Self::Password => "password",
        }
    }

    /// The mode a match takes when none is chosen: open for an open world, keys otherwise.
    pub fn default_for(open_world: bool) -> Self {
        if open_world { Self::Open } else { Self::Key }
    }

    /// Whether people may come in without a key.
    pub fn keyless(self) -> bool {
        self != Self::Key
    }
}

/// A join password as the operator gives it (task 263): never printed; the server keeps only
/// its salted digest.
#[derive(Clone, PartialEq, Eq)]
pub struct JoinPassword(String);

impl JoinPassword {
    /// A password of [`crate::state::PASSWORD_MIN`] characters or more, without its line end.
    pub fn new(text: &str) -> Result<Self, String> {
        let text = text.trim_end_matches(['\r', '\n']);
        if text.chars().count() < crate::state::PASSWORD_MIN
            || text.len() > crate::state::PASSWORD_MAX
        {
            return Err(format!(
                "a join password has {} to {} characters",
                crate::state::PASSWORD_MIN,
                crate::state::PASSWORD_MAX
            ));
        }
        Ok(Self(text.to_owned()))
    }

    /// The password's text.
    pub fn text(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for JoinPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JoinPassword(hidden)")
    }
}

/// What happens to a person's seat when their connection drops during play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DisconnectPolicy {
    /// Everyone waits (the match pauses) up to the wait time, then a computer holds the seat
    /// until the person returns.
    #[default]
    PauseThenComputer,
    /// The match goes on; the seat's units stay idle.
    Idle,
    /// A computer takes the seat at once.
    Computer,
}

impl DisconnectPolicy {
    /// Reads `pause-then-computer`, `idle` or `computer`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "pause-then-computer" => Some(Self::PauseThenComputer),
            "idle" => Some(Self::Idle),
            "computer" => Some(Self::Computer),
            _ => None,
        }
    }

    /// The name [`DisconnectPolicy::parse`] reads.
    pub fn key(self) -> &'static str {
        match self {
            Self::PauseThenComputer => "pause-then-computer",
            Self::Idle => "idle",
            Self::Computer => "computer",
        }
    }
}

/// The match a new server sets up: seats for people and computers and how the world is
/// made. Factions are chosen in the lobby.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchPlan {
    /// The map seed.
    pub seed: u64,
    /// The map style's key (`map.many_worlds` is Cluster); the rules' default when `None`.
    pub style: Option<String>,
    /// Universe (the game), sphere or flat map.
    pub map: MapSpec,
    /// The home planet's face size in a universe.
    pub home_size: Option<u32>,
    /// `separate` or `together`.
    pub start_placement: Option<String>,
    /// `on` (the city area limits building, the default) or `off` (task 158).
    pub city_area: Option<String>,
    /// `conquest` (the default), `capital` (capital hold) or `sudden_death` (task 221).
    pub elimination: Option<String>,
    /// The economy's pace (task 159).
    pub pace: rom_sim::EconomyPace,
    /// The curfew roster (task 184); empty for none.
    pub curfew: rom_match::Roster,
    /// Whether builders may build in an ally's territory, for the ally (task 192).
    pub cooperative_building: bool,
    /// The team of each seat chosen beforehand (task 195): 0 for none, otherwise 1 to
    /// [`rom_match::MAX_TEAMS`]; people may change theirs in the lobby.
    pub teams: Vec<u32>,
    /// Whether the setup forbids switching teams during the match (task 196).
    pub fixed_teams: bool,
    /// A drop-in match (task 238): no lobby; the match starts at once, computers play every
    /// human seat nobody holds, and people take free seats at any moment.
    pub drop_in: bool,
    /// An open world (task 260), which implies drop-in: free seats hold nothing until a person
    /// takes one, nothing plays an away person's side, a defeated person is ejected and the
    /// slot reset, and the match never ends.
    pub open_world: bool,
    /// How people without a key are admitted (task 263); `None` takes
    /// [`Admission::default_for`] the match.
    pub admission: Option<Admission>,
    /// Every player starts in the age of this ordinal.
    pub age: Option<i64>,
    /// Script setup lines (tests).
    pub script: String,
    /// Seats for people: players 1 to `humans`.
    pub humans: u32,
    /// Computer players after them, one per spec.
    pub ai: Vec<Spec>,
    /// Faction keys chosen beforehand, by seat; the rest get the default factions.
    pub factions: Vec<String>,
}

impl Default for MatchPlan {
    fn default() -> Self {
        Self {
            seed: 1,
            style: Some("map.many_worlds".into()),
            map: MapSpec::Universe,
            home_size: None,
            start_placement: None,
            city_area: None,
            elimination: None,
            pace: rom_sim::EconomyPace::default(),
            curfew: rom_match::Roster::default(),
            cooperative_building: false,
            teams: Vec::new(),
            fixed_teams: false,
            drop_in: false,
            open_world: false,
            admission: None,
            age: None,
            script: String::new(),
            humans: 2,
            ai: Vec::new(),
            factions: Vec::new(),
        }
    }
}

/// Admission and traffic limits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Failed `Hello`s from one address before it is slowed down.
    pub failures_allowed: u32,
    /// The first wait after that; it doubles with every further failure.
    pub slowdown: Duration,
    /// The longest wait.
    pub slowdown_max: Duration,
    /// A connection silent this long is dropped (clients ping every few seconds).
    pub idle_timeout: Duration,
    /// Largest message a client may send, in bytes.
    pub max_message: usize,
    /// Messages a client may send per second on average.
    pub messages_per_second: u32,
    /// Messages a client may send in one burst.
    pub burst: u32,
    /// Connections open at once.
    pub max_connections: usize,
    /// Slots people admitted without a key may hold from one network address (task 263); 0
    /// for no limit.
    pub slots_per_address: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            failures_allowed: 3,
            slowdown: Duration::from_secs(2),
            slowdown_max: Duration::from_secs(300),
            idle_timeout: Duration::from_secs(30),
            max_message: 64 * 1024,
            messages_per_second: 200,
            burst: 2_000,
            // Every seat's connection, as many again joining, refused or watching the status.
            max_connections: 2 * rom_match::MAX_SEATS as usize + 16,
            slots_per_address: 2,
        }
    }
}

/// A line for the operator's log.
pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

/// Everything a server is started with.
#[derive(Clone)]
pub struct ServerConfig {
    /// The address to listen on (`127.0.0.1` behind nginx).
    pub bind: IpAddr,
    /// The port; 0 picks a free one (tests).
    pub port: u16,
    /// The path the server answers under, beginning and ending with `/`.
    pub path: String,
    /// The state folder: `server.db` and `saves/`.
    pub state_dir: PathBuf,
    /// Continue the folder's last match (lobby or play) with its seats instead of setting up
    /// `plan`; a folder without one gets `plan`. Without it, the folder's match is replaced.
    pub resume: bool,
    /// The match to set up.
    pub plan: MatchPlan,
    /// Percent of 20 ticks a second.
    pub speed: u32,
    /// What a dropped connection does to its seat.
    pub on_disconnect: DisconnectPolicy,
    /// How long the match waits for a dropped person.
    pub wait: Duration,
    /// The computer player that holds a dropped person's seat, and plays empty human seats.
    pub takeover: Spec,
    /// Time between autosaves while the match is played; `None` for none.
    pub autosave: Option<Duration>,
    /// Time between "everyone ready" and the start.
    pub countdown: Duration,
    /// A drop-in match (task 238): game ticks a seat's person must have been disconnected
    /// before the admin may free the seat ([`SEAT_FREE_AFTER`] by default).
    pub seat_free_after: u64,
    /// Strict lockstep: the leader steps only when every connected person's client has said
    /// it stands at that tick (`Done`). Tests use it to make a networked match repeatable;
    /// real matches leave it off and the leader waits for no one.
    pub wait_for_clients: bool,
    /// Admission and traffic limits.
    pub limits: Limits,
    /// Where the event lines go.
    pub log: Log,
    /// The admin page at `<path>admin/` (task 187); off (404) when `None`.
    pub admin: Option<AdminConfig>,
    /// Believe `X-Real-IP` and `X-Forwarded-For` from any peer, not only from this machine
    /// (task 263): a proxy on another machine.
    pub trust_proxy: bool,
    /// A password server's password (task 263): stored as a salted digest at start, replacing
    /// the one kept from before.
    pub join_password: Option<JoinPassword>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: IpAddr::from([127, 0, 0, 1]),
            port: 7400,
            path: "/".into(),
            state_dir: PathBuf::from("rom-server"),
            resume: false,
            plan: MatchPlan::default(),
            speed: 100,
            on_disconnect: DisconnectPolicy::default(),
            wait: Duration::from_secs(120),
            takeover: Spec::default(),
            autosave: Some(Duration::from_secs(5 * 60)),
            countdown: Duration::from_secs(5),
            seat_free_after: SEAT_FREE_AFTER,
            wait_for_clients: false,
            limits: Limits::default(),
            log: Arc::new(|_| {}),
            admin: None,
            trust_proxy: false,
            join_password: None,
        }
    }
}

/// What the operator (the `rom serve` console, the app's server window) asks of the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operator {
    /// Start now; empty human seats are played by computers.
    Start,
    /// Pause the match.
    Pause,
    /// Resume it.
    Resume,
    /// Set the speed, in percent.
    Speed(u32),
    /// Save now, under this name (the autosave's when `None`).
    Save(Option<String>),
    /// Save and stop.
    Stop,
}

/// Something for the hub.
pub(crate) enum Event {
    /// A WebSocket connection opened.
    Open {
        id: u64,
        tx: Sender<Out>,
        ip: IpAddr,
    },
    /// A connection sent a message.
    Message { id: u64, message: ClientMessage },
    /// A connection ended.
    Closed { id: u64, why: String },
    /// The operator's request.
    Operator(Operator),
    /// Replace the match with a new one (the admin page); the reply names the kept folder.
    NewMatch {
        next: Box<NewMatch>,
        reply: Sender<Result<Option<String>, String>>,
    },
    /// Free a drop-in match's seat whose person has been away long enough (the admin, task
    /// 238); the reply says what was done, or why not.
    FreeSeat {
        seat: u32,
        reply: Sender<Result<String, String>>,
    },
    /// End the session of a seat's person; the seat stays theirs (task 263).
    Kick {
        seat: u32,
        reply: Sender<Result<String, String>>,
    },
    /// Ban a seat's person: their seat token and network address are refused from then on and
    /// the seat is freed (task 263).
    Ban {
        seat: u32,
        length: Option<Duration>,
        reason: String,
        reply: Sender<Result<String, String>>,
    },
    /// Suspend a seat's person (task 264): their domain is frozen and protected, they may
    /// watch; `length` `None` until lifted.
    Suspend {
        seat: u32,
        length: Option<Duration>,
        reason: String,
        reply: Sender<Result<String, String>>,
    },
    /// Lift a suspension by its number, or every suspension with `None` (task 264).
    Unsuspend {
        id: Option<i64>,
        reply: Sender<Result<String, String>>,
    },
    /// Replace the curfew roster (the admin page, task 188); the reply says whether a curfew
    /// is in force under the new roster.
    Curfew {
        roster: rom_match::Roster,
        reply: Sender<Result<bool, String>>,
    },
}

/// A new match from the admin page: its plan and the server's settings for it.
pub(crate) struct NewMatch {
    pub plan: MatchPlan,
    pub speed: u32,
    pub on_disconnect: DisconnectPolicy,
    pub wait: Duration,
    pub takeover: Spec,
    pub autosave: Option<Duration>,
    pub countdown: Duration,
    pub seat_free_after: u64,
    /// Where the current match's state folder is set aside.
    pub archive_dir: PathBuf,
}

/// A running server.
pub struct Server;

impl Server {
    /// Opens the state folder, sets up (or resumes) the match, listens, and starts the hub.
    /// Resuming builds and loads the match before it returns.
    pub fn start(mut config: ServerConfig) -> Result<ServerHandle, NetError> {
        let rules = Arc::new(rom_match::load_rules().map_err(NetError::Match)?);
        // Neither a password nor a token: the admin page stays off.
        if config.admin.as_ref().is_some_and(|a| !a.is_on()) {
            config.admin = None;
        }
        // The admin page keeps the latest log lines, and a resumed match takes back the server
        // settings it was set up with there.
        let ring = config
            .admin
            .is_some()
            .then(|| admin::LogRing::wrap(&mut config));
        if config.admin.is_some() && config.resume {
            admin::resume_settings(&mut config);
        }
        let db = StateDb::open(&config.state_dir)?;
        // Only the password's salted digest is kept, in the state folder (task 263).
        if let Some(password) = config.join_password.take() {
            db.set_join_password(password.text())?;
        }
        let status = Arc::new(Mutex::new(Status::default()));
        let (tx, rx) = mpsc::channel();
        let hub = hub::Hub::new(config.clone(), db, Arc::clone(&status), Arc::clone(&rules))?;
        let listener = TcpListener::bind((config.bind, config.port))?;
        let addr = listener.local_addr()?;
        (config.log)(&format!(
            "listening on http://{addr}{} (status: {}status, WebSocket: {}ws{})",
            config.path,
            config.path,
            config.path,
            if config.admin.is_some() {
                format!(", admin page: {}admin/", config.path)
            } else {
                String::new()
            }
        ));
        let hub = std::thread::Builder::new()
            .name("rom-net hub".into())
            .spawn(move || hub.run(rx))?;
        let stop = Arc::new(AtomicBool::new(false));
        let admin = match (&config.admin, ring) {
            (Some(settings), Some(ring)) => Some(admin::Admin::start(
                settings.clone(),
                &config,
                rules,
                tx.clone(),
                Arc::clone(&status),
                ring,
                Arc::clone(&stop),
            )),
            _ => None,
        };
        let acceptor = {
            let (stop, tx, status) = (Arc::clone(&stop), tx.clone(), Arc::clone(&status));
            let config = config.clone();
            std::thread::Builder::new()
                .name("rom-net accept".into())
                .spawn(move || accept(listener, &config, &stop, &tx, &status, admin.as_ref()))?
        };
        Ok(ServerHandle {
            addr,
            tx,
            status,
            stop,
            hub: Some(hub),
            acceptor: Some(acceptor),
            state_dir: config.state_dir,
        })
    }
}

/// The handle of a running server.
pub struct ServerHandle {
    addr: SocketAddr,
    tx: Sender<Event>,
    status: Arc<Mutex<Status>>,
    stop: Arc<AtomicBool>,
    hub: Option<JoinHandle<()>>,
    acceptor: Option<JoinHandle<()>>,
    state_dir: PathBuf,
}

impl ServerHandle {
    /// The address it listens on.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// `http://addr/` for clients on this machine.
    pub fn local_url(&self) -> String {
        let ip = if self.addr.ip().is_unspecified() {
            IpAddr::from([127, 0, 0, 1])
        } else {
            self.addr.ip()
        };
        format!("http://{}/", SocketAddr::new(ip, self.addr.port()))
    }

    /// The server's status, as `GET /status` shows it.
    pub fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Asks the server something; false once it has stopped.
    pub fn command(&self, operator: Operator) -> bool {
        self.tx.send(Event::Operator(operator)).is_ok()
    }

    /// New one-time keys (a host key lets its seat start the match and set the speed).
    pub fn add_keys(&self, n: u32, host: bool) -> Result<Vec<String>, NetError> {
        StateDb::open(&self.state_dir)?.add_keys(n, host)
    }

    /// Unused and used keys.
    pub fn key_counts(&self) -> Result<KeyCounts, NetError> {
        StateDb::open(&self.state_dir)?.key_counts()
    }

    /// Frees a drop-in match's seat (the admin, task 238): allowed once its person has been
    /// disconnected for the server's `seat_free_after`; refused before, with the time still to
    /// wait. Returns what was done, in words.
    pub fn free_seat(&self, seat: u32) -> Result<String, String> {
        free_seat(&self.tx, seat)
    }

    /// Ends the session of a seat's person (task 263): their slot stays theirs and is played as
    /// away; their seat token brings them back.
    pub fn kick(&self, seat: u32) -> Result<String, String> {
        kick(&self.tx, seat)
    }

    /// Bans a seat's person (task 263): the seat token is withdrawn, the person sent away, and
    /// the token and their network address refused for `length` (for ever when `None`); the
    /// seat is freed as if vacated.
    pub fn ban(&self, seat: u32, length: Option<Duration>, reason: &str) -> Result<String, String> {
        ban(&self.tx, seat, length, reason)
    }

    /// The bans in force.
    pub fn bans(&self) -> Result<Vec<crate::state::Ban>, NetError> {
        StateDb::open(&self.state_dir)?.bans()
    }

    /// Lifts a ban; false when there is none with that number.
    pub fn unban(&self, id: i64) -> Result<bool, NetError> {
        StateDb::open(&self.state_dir)?.remove_ban(id)
    }

    /// Lifts every ban; returns how many.
    pub fn unban_all(&self) -> Result<usize, NetError> {
        StateDb::open(&self.state_dir)?.remove_all_bans()
    }

    /// Suspends a seat's person (task 264) for `length` (until lifted when `None`): their
    /// domain is frozen and protected from the next tick, and they may still watch.
    pub fn suspend(
        &self,
        seat: u32,
        length: Option<Duration>,
        reason: &str,
    ) -> Result<String, String> {
        suspend(&self.tx, seat, length, reason)
    }

    /// The suspensions in force.
    pub fn suspensions(&self) -> Result<Vec<crate::state::Suspension>, NetError> {
        StateDb::open(&self.state_dir)?.suspensions()
    }

    /// Lifts a suspension by its number, or every one with `None` (task 264): the domain goes
    /// on from the next tick. Returns what was done, in words.
    pub fn unsuspend(&self, id: Option<i64>) -> Result<String, String> {
        unsuspend(&self.tx, id)
    }

    /// Sets the join password of a password server (task 263); it takes effect at the next
    /// `Hello`.
    pub fn set_join_password(&self, password: &JoinPassword) -> Result<(), NetError> {
        StateDb::open(&self.state_dir)?.set_join_password(password.text())
    }

    /// Whether the server has stopped (by `Operator::Stop`).
    pub fn is_finished(&self) -> bool {
        self.hub.as_ref().is_none_or(|h| h.is_finished())
    }

    /// Saves, tells everyone, stops and waits for the threads.
    pub fn stop(mut self) {
        self.command(Operator::Stop);
        self.shut();
    }

    /// Waits until the server has stopped (by `Operator::Stop`), then ends the listener.
    pub fn wait(mut self) {
        if let Some(hub) = self.hub.take() {
            let _ = hub.join();
        }
        self.shut();
    }

    fn shut(&mut self) {
        if let Some(hub) = self.hub.take() {
            let _ = hub.join();
        }
        self.stop.store(true, Ordering::SeqCst);
        // Wakes the acceptor, which then sees the flag.
        let ip = if self.addr.ip().is_unspecified() {
            IpAddr::from([127, 0, 0, 1])
        } else {
            self.addr.ip()
        };
        let _ = TcpStream::connect_timeout(
            &SocketAddr::new(ip, self.addr.port()),
            Duration::from_secs(1),
        );
        if let Some(acceptor) = self.acceptor.take() {
            let _ = acceptor.join();
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        if self.hub.is_some() {
            self.command(Operator::Stop);
            self.shut();
        }
    }
}

/// Asks the hub to free a seat and waits for its answer.
pub(crate) fn free_seat(tx: &Sender<Event>, seat: u32) -> Result<String, String> {
    let (reply, answer) = mpsc::channel();
    if tx.send(Event::FreeSeat { seat, reply }).is_err() {
        return Err("the server has stopped".into());
    }
    answer
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| "the server did not answer in time".to_owned())?
}

/// Asks the hub to kick a seat's person and waits for its answer.
pub(crate) fn kick(tx: &Sender<Event>, seat: u32) -> Result<String, String> {
    let (reply, answer) = mpsc::channel();
    if tx.send(Event::Kick { seat, reply }).is_err() {
        return Err("the server has stopped".into());
    }
    answer
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| "the server did not answer in time".to_owned())?
}

/// Asks the hub to ban a seat's person and waits for its answer.
pub(crate) fn ban(
    tx: &Sender<Event>,
    seat: u32,
    length: Option<Duration>,
    reason: &str,
) -> Result<String, String> {
    let (reply, answer) = mpsc::channel();
    let reason = clean_reason(reason);
    if tx
        .send(Event::Ban {
            seat,
            length,
            reason,
            reply,
        })
        .is_err()
    {
        return Err("the server has stopped".into());
    }
    answer
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| "the server did not answer in time".to_owned())?
}

/// Asks the hub to suspend a seat's person and waits for its answer (task 264).
pub(crate) fn suspend(
    tx: &Sender<Event>,
    seat: u32,
    length: Option<Duration>,
    reason: &str,
) -> Result<String, String> {
    let (reply, answer) = mpsc::channel();
    let reason = clean_reason(reason);
    if tx
        .send(Event::Suspend {
            seat,
            length,
            reason,
            reply,
        })
        .is_err()
    {
        return Err("the server has stopped".into());
    }
    answer
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| "the server did not answer in time".to_owned())?
}

/// Asks the hub to lift a suspension (every one with `None`) and waits for its answer.
pub(crate) fn unsuspend(tx: &Sender<Event>, id: Option<i64>) -> Result<String, String> {
    let (reply, answer) = mpsc::channel();
    if tx.send(Event::Unsuspend { id, reply }).is_err() {
        return Err("the server has stopped".into());
    }
    answer
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| "the server did not answer in time".to_owned())?
}

/// A ban's (or a suspension's) reason as kept and shown: trimmed, printable, at most 200
/// characters.
pub(crate) fn clean_reason(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect()
}

/// The person's address of a request: the peer's, or a trusted proxy's word for it (task 263):
/// `X-Real-IP`, else the last address of `X-Forwarded-For` (the one the proxy itself saw; the
/// ones before it are whatever the person sent).
fn client_ip(head: &transport::Head, peer: IpAddr, trusted: bool) -> IpAddr {
    if !trusted {
        return peer;
    }
    head.header("x-real-ip")
        .and_then(|v| v.trim().parse().ok())
        .or_else(|| {
            head.header("x-forwarded-for")
                .and_then(|v| v.rsplit(',').next())
                .and_then(|v| v.trim().parse().ok())
        })
        .unwrap_or(peer)
}

/// Accepts connections until stopped, one thread each.
fn accept(
    listener: TcpListener,
    config: &ServerConfig,
    stop: &AtomicBool,
    tx: &Sender<Event>,
    status: &Arc<Mutex<Status>>,
    admin: Option<&Arc<admin::Admin>>,
) {
    let open = Arc::new(AtomicUsize::new(0));
    let mut next = 1_u64;
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else { continue };
        if open.load(Ordering::SeqCst) >= config.limits.max_connections {
            drop(stream);
            continue;
        }
        let id = next;
        next += 1;
        open.fetch_add(1, Ordering::SeqCst);
        let (config, tx, status, open, admin) = (
            config.clone(),
            tx.clone(),
            Arc::clone(status),
            Arc::clone(&open),
            admin.cloned(),
        );
        let spawned = std::thread::Builder::new()
            .name(format!("rom-net conn {id}"))
            .spawn(move || {
                serve(id, stream, &config, &tx, &status, admin.as_deref());
                open.fetch_sub(1, Ordering::SeqCst);
            });
        // A connection whose thread cannot be spawned is dropped with it.
        drop(spawned);
    }
}

/// A token bucket for one connection's messages.
struct Bucket {
    tokens: f64,
    rate: f64,
    burst: f64,
    last: Instant,
}

impl Bucket {
    fn new(limits: &Limits) -> Self {
        Self {
            tokens: f64::from(limits.burst),
            rate: f64::from(limits.messages_per_second),
            burst: f64::from(limits.burst),
            last: Instant::now(),
        }
    }

    fn take(&mut self) -> bool {
        let now = Instant::now();
        self.tokens =
            (self.tokens + now.duration_since(self.last).as_secs_f64() * self.rate).min(self.burst);
        self.last = now;
        if self.tokens < 1.0 {
            return false;
        }
        self.tokens -= 1.0;
        true
    }
}

/// One connection: the status page, the admin page, or a WebSocket carried to and from the
/// hub.
fn serve(
    id: u64,
    mut stream: TcpStream,
    config: &ServerConfig,
    tx: &Sender<Event>,
    status: &Arc<Mutex<Status>>,
    admin: Option<&admin::Admin>,
) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(transport::HANDSHAKE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(transport::WRITE_TIMEOUT));
    let Ok(head) = transport::read_head(&mut stream) else {
        return;
    };
    let base = config.path.as_str();
    let peer = stream
        .peer_addr()
        .map_or(IpAddr::from([127, 0, 0, 1]), |a| a.ip());
    // Behind nginx on the same machine (or a proxy the operator trusts, task 263), the
    // person's address is in X-Real-IP or X-Forwarded-For.
    let trusted = peer.is_loopback() || config.trust_proxy;
    let ip = client_ip(&head, peer, trusted);
    let upgrade = head
        .header("upgrade")
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    // Behind a proxy that keeps the prefix or one that takes it off (task 188).
    let local = local_path(&head.path, base).unwrap_or("");
    if local == "status" && head.method == "GET" && !upgrade {
        let body = status
            .lock()
            .map(|s| serde_json::to_string_pretty(&*s).unwrap_or_default())
            .unwrap_or_default();
        transport::respond(&mut stream, "200 OK", "application/json", &body);
        return;
    }
    if local == "admin" || local.starts_with("admin/") {
        match admin {
            // Forwarded headers are believed only from nginx on this machine, or a proxy the
            // operator trusts.
            Some(admin) => admin.serve(&mut stream, &head, local, ip, trusted),
            None => transport::respond(&mut stream, "404 Not Found", "text/plain", "not found\n"),
        }
        return;
    }
    if local != "ws" || !upgrade {
        transport::respond(&mut stream, "404 Not Found", "text/plain", "not found\n");
        return;
    }
    let Ok(inner) = stream.try_clone() else {
        return;
    };
    let ws_config = WebSocketConfig::default()
        .max_message_size(Some(config.limits.max_message))
        .max_frame_size(Some(config.limits.max_message));
    let Ok(mut ws) =
        tungstenite::accept_with_config(Prefixed::new(head.bytes, inner), Some(ws_config))
    else {
        return;
    };
    let (out_tx, out_rx) = mpsc::channel();
    if tx.send(Event::Open { id, tx: out_tx, ip }).is_err() {
        return;
    }
    let mut bucket = Bucket::new(&config.limits);
    let why = transport::pump(&mut ws, &out_rx, |frame| match frame {
        Message::Text(text) => {
            if !bucket.take() {
                return Err("too many messages".into());
            }
            let message = decode_client(text.as_str()).map_err(|e| format!("bad message: {e}"))?;
            tx.send(Event::Message { id, message })
                .map_err(|_| "the server stopped".to_owned())
        }
        Message::Binary(_) => Err("clients send no binary frames".into()),
        _ => Ok(()),
    });
    let _ = tx.send(Event::Closed { id, why });
}

/// The address of a request below the server's `--path` (task 188): the request's path with
/// the prefix taken off, or the path as it came when a proxy in front has already taken the
/// prefix off. `--path` stays the public prefix either way: the admin page's cookie and its
/// redirect name it. `None` for a path that does not begin with `/`.
fn local_path<'a>(path: &'a str, base: &str) -> Option<&'a str> {
    path.strip_prefix(base).or_else(|| path.strip_prefix('/'))
}

/// The status of a server as `GET /status` gives it, read from a URL (`rom` checks and tests).
pub fn fetch_status(url: &crate::ServerUrl) -> Result<Status, NetError> {
    use std::io::{Read, Write};
    if url.secure {
        return Err(NetError::Tls(
            "fetch the status of an https server with curl".into(),
        ));
    }
    let mut stream = TcpStream::connect((url.host.as_str(), url.connect_port()))?;
    stream.set_read_timeout(Some(transport::HANDSHAKE_TIMEOUT))?;
    write!(
        stream,
        "GET {}status HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
        url.path, url.host
    )?;
    let mut text = String::new();
    stream.read_to_string(&mut text)?;
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .ok_or_else(|| NetError::Protocol("no status body".into()))?;
    serde_json::from_str(body).map_err(|e| NetError::Protocol(format!("status: {e}")))
}

#[cfg(test)]
mod tests {
    use super::local_path;

    #[test]
    fn a_forwarded_address_is_believed_only_from_a_trusted_proxy() {
        use super::client_ip;
        let head = |extra: &str| {
            let (name, value) = extra.trim_end().split_once(": ").unwrap();
            crate::transport::Head {
                bytes: Vec::new(),
                method: "GET".into(),
                path: "/ws".into(),
                headers: vec![(name.to_ascii_lowercase(), value.into())],
            }
        };
        let peer: std::net::IpAddr = "127.0.0.1".parse().unwrap();
        let real = head("X-Real-IP: 198.51.100.4\r\n");
        assert_eq!(client_ip(&real, peer, true).to_string(), "198.51.100.4");
        assert_eq!(client_ip(&real, peer, false), peer);
        // The last address of the chain is the one the proxy saw; the first is the person's word.
        let chain = head("X-Forwarded-For: 10.9.9.9, 203.0.113.5\r\n");
        assert_eq!(client_ip(&chain, peer, true).to_string(), "203.0.113.5");
        let junk = head("X-Forwarded-For: nonsense\r\n");
        assert_eq!(client_ip(&junk, peer, true), peer);
    }

    #[test]
    fn admission_modes_read_and_default() {
        use super::Admission;
        for mode in [Admission::Key, Admission::Open, Admission::Password] {
            assert_eq!(Admission::parse(mode.key()), Some(mode));
        }
        assert_eq!(Admission::parse("free"), None);
        assert_eq!(Admission::default_for(true), Admission::Open);
        assert_eq!(Admission::default_for(false), Admission::Key);
        assert!(super::JoinPassword::new("12345").is_err());
        let password = super::JoinPassword::new("123456\n").unwrap();
        assert_eq!(password.text(), "123456");
        assert!(!format!("{password:?}").contains("123456"));
    }

    #[test]
    fn a_path_is_read_with_its_prefix_or_without_it() {
        let base = "/s/x/";
        assert_eq!(local_path("/s/x/ws", base), Some("ws"));
        assert_eq!(local_path("/ws", base), Some("ws"));
        assert_eq!(
            local_path("/s/x/admin/api/status", base),
            Some("admin/api/status")
        );
        assert_eq!(
            local_path("/admin/api/status", base),
            Some("admin/api/status")
        );
        assert_eq!(local_path("/s/x/", base), Some(""));
        // Another server's prefix is not this one's.
        assert_eq!(local_path("/s/y/ws", base), Some("s/y/ws"));
        assert_eq!(local_path("/status", "/"), Some("status"));
        assert_eq!(local_path("status", "/"), None);
    }
}
