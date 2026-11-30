// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Helpers shared by the fleet's tests: a fleet folder, a game launcher that runs a real
//! `rom_net` server in this process, and loopback HTTP.

#![allow(dead_code)]

use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rom_fleet::game::{GameSpec, Launcher, LogRing, Running};
use rom_fleet::http::{self, Answer};
use rom_fleet::layout::{InstanceEnv, Layout};
use rom_fleet::secret;
use rom_net::{AdminConfig, AdminSecret, MatchPlan, Server, ServerConfig, ServerHandle};

pub const PASSWORD: &str = "the manager's admin password";
pub const VERSION: &str = "0.0.1";

/// One test with game servers at a time: each loads the rules.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

pub fn one_at_a_time() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

/// A fresh folder under the build's temporary folder.
pub fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("rom-fleet-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A port free now.
pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// An instance's files: options, secrets and a stand-in binary for `VERSION`.
pub fn instance_files(layout: &Layout, name: &str, port: u16) -> String {
    std::fs::create_dir_all(layout.instance(name)).unwrap();
    std::fs::create_dir_all(layout.bin()).unwrap();
    std::fs::write(layout.game_binary(VERSION), b"stand-in").unwrap();
    let mut env = InstanceEnv::default();
    env.set("ASC_VERSION", VERSION).unwrap();
    env.set("ASC_PORT", &port.to_string()).unwrap();
    env.set("ASC_MATCH_ARGS", "--humans 2 --seed 3").unwrap();
    env.write(&layout.env_file(name)).unwrap();
    secret::write_secret(&layout.admin_secret(name), PASSWORD).unwrap();
    let token = secret::new_token().unwrap();
    secret::write_secret(&layout.admin_token(name), &token).unwrap();
    secret::write_secret(&layout.manager_key(name), &secret::new_token().unwrap()).unwrap();
    token
}

/// Runs the game as a `rom_net` server in this process, from the manager's argument list.
pub struct InProcess;

struct InProcessGame {
    handle: Option<ServerHandle>,
}

impl Running for InProcessGame {
    fn pid(&self) -> Option<u32> {
        None
    }

    fn exited(&mut self) -> Option<String> {
        self.handle.is_none().then(|| "exit status: 0".into())
    }

    fn terminate(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.stop();
        }
    }

    fn kill(&mut self) {
        self.terminate();
    }
}

fn arg<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

impl Launcher for InProcess {
    fn launch(&self, spec: &GameSpec, log: Arc<LogRing>) -> Result<Box<dyn Running>, String> {
        let args = &spec.args;
        let state = PathBuf::from(arg(args, "--state-dir").ok_or("no state")?);
        let token = PathBuf::from(arg(args, "--admin-token-file").ok_or("no token")?);
        let mut admin = AdminConfig::new(&state);
        admin.token = Some(AdminSecret::token_file(&token)?);
        if let Some(archive) = arg(args, "--admin-archive-dir") {
            admin.archive_dir = PathBuf::from(archive);
        }
        let config = ServerConfig {
            port: arg(args, "--port")
                .ok_or("no port")?
                .parse()
                .map_err(|_| "port")?,
            path: arg(args, "--path").ok_or("no path")?.into(),
            state_dir: state,
            resume: true,
            plan: MatchPlan {
                seed: 3,
                humans: 2,
                ..MatchPlan::default()
            },
            autosave: None,
            countdown: Duration::ZERO,
            admin: Some(admin),
            log: Arc::new(move |line| {
                log.push(line);
            }),
            ..ServerConfig::default()
        };
        let handle = Server::start(config).map_err(|e| e.to_string())?;
        Ok(Box::new(InProcessGame {
            handle: Some(handle),
        }))
    }
}

/// Waits for a condition, up to `secs`.
pub fn wait_for(secs: u64, mut check: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < until {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// A request with these headers.
pub fn request(
    addr: SocketAddr,
    method: &str,
    target: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> Answer {
    http::call(
        addr,
        method,
        target,
        headers,
        body.map(str::as_bytes),
        Duration::from_secs(60),
    )
    .unwrap_or_else(|e| panic!("{method} {target}: {e}"))
}

/// `GET`.
pub fn get(addr: SocketAddr, target: &str) -> Answer {
    request(addr, "GET", target, &[], None)
}

/// A cookie's `name=value` from an answer's `Set-Cookie`.
pub fn cookie_of(answer: &Answer) -> Option<String> {
    answer
        .header("set-cookie")
        .and_then(|c| c.split(';').next())
        .map(str::to_owned)
}

/// The file's text.
pub fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}
