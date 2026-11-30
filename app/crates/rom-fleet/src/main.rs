// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! `rom-fleet`: the fleet's master and its managers (task 189, `app/docs/server-fleet.md`).

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rom_fleet::game::ProcessLauncher;
use rom_fleet::layout::{Layout, valid_name};
use rom_fleet::manager::{Manager, ManagerConfig};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "usage:
  rom-fleet master [--root <dir>] [--bind <addr>] [--port <n>] [--auth token|archisource]
                   [--login-token-file <file>] [--archisource-url <url>] [--max-instances <n>]
                   [--build-script <file>] [--no-systemd]
  rom-fleet master init-token [--login-token-file <file>]
  rom-fleet manager --instance <name> [--root <dir>] [--port <n>]
  rom-fleet adopt --name <name> --state-dir <dir> --port <p> --version <v> [--root <dir>]
                  [--path-kept] [--title <text>]";

/// Sets `flag` on SIGTERM (systemd) and SIGINT.
fn on_signal(flag: &Arc<AtomicBool>) -> Result<()> {
    for signal in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT] {
        signal_hook::flag::register(signal, Arc::clone(flag))?;
    }
    Ok(())
}

fn value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String> {
    args.next()
        .ok_or_else(|| format!("missing value for {flag}\n{USAGE}").into())
}

/// `rom-fleet manager --instance <name>`.
fn manager(mut args: impl Iterator<Item = String>) -> Result<()> {
    let (mut name, mut root, mut port) = (None, None, None);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--instance" => name = Some(value(&mut args, &flag)?),
            "--root" => root = Some(PathBuf::from(value(&mut args, &flag)?)),
            "--port" => port = Some(value(&mut args, &flag)?.parse()?),
            _ => return Err(format!("unknown argument {flag}\n{USAGE}").into()),
        }
    }
    let name = name.ok_or(USAGE)?;
    if !valid_name(&name) {
        return Err("an instance name is [a-z0-9-]{1,24}".into());
    }
    let layout = Layout::new(root.unwrap_or_else(Layout::default_root));
    let stop = Arc::new(AtomicBool::new(false));
    on_signal(&stop)?;
    let handle = Manager::start(ManagerConfig {
        name,
        layout,
        bind: IpAddr::from([127, 0, 0, 1]),
        port,
        launcher: Arc::new(ProcessLauncher),
        autostart: true,
    })?;
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(200));
    }
    rom_fleet::log("stopping on a signal: the game saves first");
    handle.shutdown();
    Ok(())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let outcome = match args.next().as_deref() {
        Some("manager") => manager(args),
        _ => Err(USAGE.into()),
    };
    if let Err(error) = outcome {
        eprintln!("rom-fleet: {error}");
        std::process::exit(2);
    }
}
