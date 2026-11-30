// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The manager's game server: one `rom serve` child process, started from an argument list
//! (never a shell), its output kept as the last log lines, stopped with SIGTERM (the game
//! saves) and, after a grace time, killed. A crash is restarted a few times, never in a loop.
//!
//! How the process is started is behind [`Launcher`], so tests can run the game in-process.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

/// Lines kept.
const LOG_LINES: usize = 500;
/// Crashes restarted on their own within [`CRASH_WINDOW`] before the manager waits for a
/// person.
const CRASH_RESTARTS: usize = 3;
const CRASH_WINDOW: Duration = Duration::from_secs(600);
/// How long a stop waits for the game to save and end before it is killed.
pub const STOP_GRACE: Duration = Duration::from_secs(60);

/// What to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameSpec {
    /// `bin/rom-<version>`.
    pub program: PathBuf,
    /// `serve --resume --state-dir … --port … --path /s/<name>/ …`.
    pub args: Vec<String>,
    /// The game's port on 127.0.0.1.
    pub addr: SocketAddr,
    /// `/s/<name>/`.
    pub path: String,
    /// The version.
    pub version: String,
}

/// The last lines a game wrote, with folders and keys masked.
pub struct LogRing {
    lines: Mutex<VecDeque<String>>,
    folders: Vec<(String, &'static str)>,
}

impl LogRing {
    /// A ring that replaces these folders by these names.
    pub fn new(folders: Vec<(String, &'static str)>) -> Arc<Self> {
        Arc::new(Self {
            lines: Mutex::new(VecDeque::new()),
            folders,
        })
    }

    /// Adds a line (masked, with the UTC time) and gives it back.
    pub fn push(&self, line: &str) -> String {
        let line = format!(
            "{} {}",
            crate::utc_now(),
            crate::http::mask_line(line, &self.folders)
        );
        if let Ok(mut lines) = self.lines.lock() {
            if lines.len() >= LOG_LINES {
                lines.pop_front();
            }
            lines.push_back(line.clone());
        }
        line
    }

    /// The last `n` lines, oldest first.
    pub fn last(&self, n: usize) -> Vec<String> {
        self.lines
            .lock()
            .map(|l| l.iter().skip(l.len().saturating_sub(n)).cloned().collect())
            .unwrap_or_default()
    }
}

/// A started game.
pub trait Running: Send {
    /// Its process id, when it is a process.
    fn pid(&self) -> Option<u32>;
    /// How it ended, once it has.
    fn exited(&mut self) -> Option<String>;
    /// Asks it to save and end (SIGTERM).
    fn terminate(&mut self);
    /// Ends it at once.
    fn kill(&mut self);
}

/// Starts games.
pub trait Launcher: Send + Sync {
    /// Starts one; its output goes to `log`.
    fn launch(&self, spec: &GameSpec, log: Arc<LogRing>) -> Result<Box<dyn Running>, String>;
}

/// The real launcher: a child process.
pub struct ProcessLauncher;

struct Process {
    child: Child,
}

impl Running for Process {
    fn pid(&self) -> Option<u32> {
        Some(self.child.id())
    }

    fn exited(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status.to_string()),
            Ok(None) => None,
            Err(e) => Some(e.to_string()),
        }
    }

    fn terminate(&mut self) {
        // SIGTERM without unsafe code: `kill` with an argument list, the pid our own child's.
        let _ = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Launcher for ProcessLauncher {
    fn launch(&self, spec: &GameSpec, log: Arc<LogRing>) -> Result<Box<dyn Running>, String> {
        let mut child = Command::new(&spec.program)
            .args(&spec.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env_remove("ROM_ADMIN_PASSWORD")
            .env_remove("ROM_ADMIN_TOKEN")
            .env_remove("ROM_FLEET_LOGIN_TOKEN")
            .spawn()
            .map_err(|e| format!("the game server cannot start: {}", e.kind()))?;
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
            let log = Arc::clone(&log);
            let _ = std::thread::Builder::new()
                .name("rom-fleet game output".into())
                .spawn(move || {
                    for line in BufReader::new(out).lines() {
                        let Ok(line) = line else { break };
                        // The journal gets the masked line too.
                        println!("game: {}", log.push(&line));
                    }
                });
        }
        Ok(Box::new(Process { child }))
    }
}

/// The game's state as the page shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GameState {
    /// Not running, by request.
    Stopped,
    /// Started, not answering yet.
    Starting,
    /// Answering `/status`.
    Running,
    /// Saving and ending.
    Stopping,
    /// Ended on its own; restarted unless it crashed too often.
    Crashed,
}

struct Inner {
    state: GameState,
    child: Option<Box<dyn Running>>,
    spec: Option<GameSpec>,
    since: Instant,
    crashes: Vec<Instant>,
    last_exit: Option<String>,
    restarts: u32,
}

/// The game a manager runs.
pub struct Game {
    launcher: Arc<dyn Launcher>,
    inner: Mutex<Inner>,
    /// Its output.
    pub log: Arc<LogRing>,
}

/// What the page shows of the game.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameView {
    /// The state.
    pub state: GameState,
    /// The version running (or last run).
    pub version: Option<String>,
    /// Its process id.
    pub pid: Option<u32>,
    /// Seconds in this state.
    pub seconds: u64,
    /// How the last run ended.
    pub last_exit: Option<String>,
    /// Restarts after crashes.
    pub restarts: u32,
}

impl Game {
    /// A game not yet started.
    pub fn new(launcher: Arc<dyn Launcher>, log: Arc<LogRing>) -> Self {
        Self {
            launcher,
            inner: Mutex::new(Inner {
                state: GameState::Stopped,
                child: None,
                spec: None,
                since: Instant::now(),
                crashes: Vec::new(),
                last_exit: None,
                restarts: 0,
            }),
            log,
        }
    }

    /// A line of the manager's own in the game's log and the journal.
    pub fn note(&self, line: &str) {
        println!("{}", self.log.push(line));
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The state now.
    pub fn view(&self) -> GameView {
        let inner = self.lock();
        GameView {
            state: inner.state,
            version: inner.spec.as_ref().map(|s| s.version.clone()),
            pid: inner.child.as_ref().and_then(|c| c.pid()),
            seconds: inner.since.elapsed().as_secs(),
            last_exit: inner.last_exit.clone(),
            restarts: inner.restarts,
        }
    }

    /// The state.
    pub fn state(&self) -> GameState {
        self.lock().state
    }

    /// The spec it runs with.
    pub fn spec(&self) -> Option<GameSpec> {
        self.lock().spec.clone()
    }

    /// Starts the game with `spec` (refused while it runs).
    pub fn start(&self, spec: GameSpec) -> Result<(), String> {
        let mut inner = self.lock();
        if inner.child.is_some() {
            return Err("the game server is already running".into());
        }
        if !spec.program.is_file() {
            return Err(format!(
                "version {} is not built on this host",
                spec.version
            ));
        }
        self.note(&format!("manager: starting version {}", spec.version));
        let child = self.launcher.launch(&spec, Arc::clone(&self.log))?;
        inner.child = Some(child);
        inner.spec = Some(spec);
        inner.state = GameState::Starting;
        inner.since = Instant::now();
        Ok(())
    }

    /// Saves and stops the game: SIGTERM, then a kill after `grace`.
    pub fn stop(&self, grace: Duration) {
        let Some(mut child) = ({
            let mut inner = self.lock();
            inner.state = GameState::Stopping;
            inner.since = Instant::now();
            inner.child.take()
        }) else {
            let mut inner = self.lock();
            inner.state = GameState::Stopped;
            return;
        };
        self.note("manager: stopping the game server (it saves first)");
        child.terminate();
        let until = Instant::now() + grace;
        let exit = loop {
            if let Some(exit) = child.exited() {
                break exit;
            }
            if Instant::now() >= until {
                self.note("manager: the game did not end in time; killed");
                child.kill();
                break "killed".into();
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let mut inner = self.lock();
        inner.last_exit = Some(exit);
        inner.state = GameState::Stopped;
        inner.since = Instant::now();
    }

    /// Looks at the game once: a start that answers is running, an exit is a crash (restarted
    /// unless it crashed three times in ten minutes). `ready` says whether `/status` answers.
    pub fn watch(&self, ready: impl Fn(&GameSpec) -> bool) {
        let (spec, state) = {
            let mut inner = self.lock();
            let exited = inner.child.as_mut().and_then(|c| c.exited());
            if let Some(exit) = exited {
                inner.child = None;
                self.note(&format!(
                    "manager: the game server ended on its own ({exit})"
                ));
                inner.last_exit = Some(exit);
                inner.state = GameState::Crashed;
                inner.since = Instant::now();
                let now = Instant::now();
                inner
                    .crashes
                    .retain(|t| now.duration_since(*t) < CRASH_WINDOW);
                inner.crashes.push(now);
                if inner.crashes.len() > CRASH_RESTARTS {
                    self.note("manager: it crashed too often; waiting for \"start\" on the page");
                    return;
                }
                let spec = inner.spec.clone();
                drop(inner);
                if let Some(spec) = spec
                    && self.start(spec).is_ok()
                {
                    self.lock().restarts += 1;
                }
                return;
            }
            (inner.spec.clone(), inner.state)
        };
        if state == GameState::Starting
            && let Some(spec) = spec
            && ready(&spec)
        {
            let mut inner = self.lock();
            if inner.state == GameState::Starting {
                inner.state = GameState::Running;
                inner.since = Instant::now();
            }
        }
    }

    /// Forgets the crashes (a person pressed start).
    pub fn clear_crashes(&self) {
        self.lock().crashes.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_is_started_watched_and_stopped() {
        let dir = crate::test_dir("game");
        let log = LogRing::new(vec![(dir.display().to_string(), "<dir>")]);
        let game = Game::new(Arc::new(ProcessLauncher), Arc::clone(&log));
        let spec = GameSpec {
            program: PathBuf::from("/bin/sleep"),
            args: vec!["30".into()],
            addr: "127.0.0.1:1".parse().unwrap(),
            path: "/s/x/".into(),
            version: "0.0.0".into(),
        };
        game.start(spec.clone()).unwrap();
        assert!(game.start(spec.clone()).is_err(), "already running");
        game.watch(|_| true);
        assert_eq!(game.state(), GameState::Running);
        assert!(game.view().pid.is_some());
        game.stop(Duration::from_secs(5));
        assert_eq!(game.state(), GameState::Stopped);
        assert!(game.view().last_exit.unwrap().contains("signal"));
        // A program that ends at once is a crash, restarted at most three times.
        let quick = GameSpec {
            program: PathBuf::from("/bin/true"),
            args: Vec::new(),
            ..spec
        };
        game.start(quick).unwrap();
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(50));
            game.watch(|_| false);
        }
        assert_eq!(game.state(), GameState::Crashed);
        assert_eq!(game.view().restarts, 3);
        let missing = GameSpec {
            program: dir.join("rom-9.9.9"),
            args: Vec::new(),
            addr: "127.0.0.1:1".parse().unwrap(),
            path: "/".into(),
            version: "9.9.9".into(),
        };
        assert!(game.start(missing).unwrap_err().contains("not built"));
    }
}
