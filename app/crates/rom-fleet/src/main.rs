// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! `rom-fleet`: the fleet's master and its managers (task 189, `app/docs/server-fleet.md`).

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rom_fleet::auth::{ArchiSourceLogin, HttpMe, Login, TokenLogin};
use rom_fleet::console::Console;
use rom_fleet::game::ProcessLauncher;
use rom_fleet::host::ProcProbe;
use rom_fleet::layout::{Layout, valid_name};
use rom_fleet::manager::{Manager, ManagerConfig};
use rom_fleet::master::{Fleet, FleetConfig};
use rom_fleet::registry::{Registry, State};
use rom_fleet::systemd::{DirectUnits, Systemctl, Units};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "usage:
  rom-fleet master [--root <dir>] [--bind <addr>] [--port <n>] [--auth token|archisource]
                   [--login-token-file <file>] [--archisource-url <url>]
                   [--archisource-login <url>] [--max-instances <n>] [--build-script <file>]
                   [--no-systemd]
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

/// The default login token file: `~/.config/ascension/fleet-token`.
fn default_token_file() -> PathBuf {
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join(".config/ascension/fleet-token")
}

/// `rom-fleet master init-token`: a new login token, printed this once.
fn init_token(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut file = default_token_file();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--login-token-file" => file = PathBuf::from(value(&mut args, &flag)?),
            _ => return Err(format!("unknown argument {flag}\n{USAGE}").into()),
        }
    }
    let token = rom_fleet::auth::init_token(&file)?;
    println!("{token}");
    eprintln!(
        "the login token above is shown this once; it is kept in its file (mode 0600). A running \
         master reads the new one at the next sign-in."
    );
    Ok(())
}

/// `rom-fleet master`.
fn master(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut root = None;
    let mut bind = IpAddr::from([127, 0, 0, 1]);
    let mut port = 18095_u16;
    let mut auth = "token".to_owned();
    let (mut token_file, mut archisource, mut archisource_login) = (None, None, None);
    let (mut max, mut script, mut direct) = (None, None, false);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "init-token" => return init_token(args),
            "--root" => root = Some(PathBuf::from(value(&mut args, &flag)?)),
            "--bind" => bind = value(&mut args, &flag)?.parse()?,
            "--port" => port = value(&mut args, &flag)?.parse()?,
            "--auth" => auth = value(&mut args, &flag)?,
            "--login-token-file" => token_file = Some(PathBuf::from(value(&mut args, &flag)?)),
            "--archisource-url" => archisource = Some(value(&mut args, &flag)?),
            "--archisource-login" => archisource_login = Some(value(&mut args, &flag)?),
            "--max-instances" => max = Some(value(&mut args, &flag)?.parse::<usize>()?),
            "--build-script" => script = Some(PathBuf::from(value(&mut args, &flag)?)),
            "--no-systemd" => direct = true,
            _ => return Err(format!("unknown argument {flag}\n{USAGE}").into()),
        }
    }
    let login: Arc<dyn Login> = match auth.as_str() {
        "token" => match (&token_file, std::env::var("ROM_FLEET_LOGIN_TOKEN")) {
            (Some(file), _) => Arc::new(TokenLogin::from_file(file)?),
            (None, Ok(text)) => Arc::new(TokenLogin::from_text(&text)?),
            (None, Err(_)) => {
                return Err("no login token: give --login-token-file <file> (made by \
                            `rom-fleet master init-token`) or ROM_FLEET_LOGIN_TOKEN"
                    .into());
            }
        },
        "archisource" => {
            let url =
                archisource.ok_or("--auth archisource needs --archisource-url http://host:port")?;
            let login = ArchiSourceLogin::new(Box::new(HttpMe::parse(&url)?));
            Arc::new(match archisource_login {
                Some(page) => login.with_login_page(&page)?,
                None => login,
            })
        }
        _ => return Err("--auth is token or archisource".into()),
    };
    let layout = Layout::new(root.unwrap_or_else(Layout::default_root));
    std::fs::create_dir_all(layout.instance(""))?;
    let mut config = FleetConfig::new(layout.clone());
    if let Some(max) = max {
        config.max_instances = max;
    }
    if let Some(script) = script {
        config.build_script = script;
    }
    let units: Arc<dyn Units> = if direct {
        Arc::new(DirectUnits::new(
            std::env::current_exe()?,
            layout.root.clone(),
        ))
    } else {
        Arc::new(Systemctl)
    };
    let registry = Registry::open(&layout.registry())?;
    let fleet = Fleet::new(config, registry, Arc::clone(&units), Arc::new(ProcProbe));
    if direct {
        // Without systemd nothing else starts the managers of running instances.
        for i in fleet
            .instances()?
            .iter()
            .filter(|i| i.state == State::Running && !i.external)
        {
            units.start(&i.name)?;
        }
    }
    fleet.reconcile();
    let console = Console::new(Arc::clone(&fleet), login);
    let listener = std::net::TcpListener::bind((bind, port))?;
    rom_fleet::log(&format!(
        "rom-fleet master {}: listening on {} (auth {auth}{})",
        env!("CARGO_PKG_VERSION"),
        listener.local_addr()?,
        if direct {
            ", managers as child processes"
        } else {
            ""
        }
    ));
    let stop = Arc::new(AtomicBool::new(false));
    on_signal(&stop)?;
    rom_fleet::usage::spawn(
        Arc::clone(&fleet),
        Arc::clone(&stop),
        rom_fleet::console::SAMPLE_EVERY,
    );
    {
        let (stop, handler) = (
            Arc::clone(&stop),
            rom_fleet::console::front(Arc::clone(&fleet), console),
        );
        std::thread::spawn(move || rom_fleet::http::accept_loop(listener, stop, 512, handler));
    }
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(200));
    }
    rom_fleet::log("stopping on a signal");
    if direct {
        // The managers are this process's children here: stop them (their games save).
        for i in fleet.instances()?.iter().filter(|i| !i.external) {
            let _ = units.stop(&i.name);
        }
    }
    Ok(())
}

/// `rom-fleet adopt`: registers a running server without copying it, as the default instance.
fn adopt(mut args: impl Iterator<Item = String>) -> Result<()> {
    let (mut name, mut state, mut port, mut version) = (None, None, None, None);
    let (mut root, mut path_kept, mut title) = (None, false, String::new());
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--name" => name = Some(value(&mut args, &flag)?),
            "--state-dir" => state = Some(PathBuf::from(value(&mut args, &flag)?)),
            "--port" => port = Some(value(&mut args, &flag)?.parse::<u16>()?),
            "--version" => version = Some(value(&mut args, &flag)?),
            "--root" => root = Some(PathBuf::from(value(&mut args, &flag)?)),
            "--title" => title = value(&mut args, &flag)?,
            "--path-kept" => path_kept = true,
            _ => return Err(format!("unknown argument {flag}\n{USAGE}").into()),
        }
    }
    let (Some(name), Some(state), Some(port), Some(version)) = (name, state, port, version) else {
        return Err(USAGE.into());
    };
    let layout = Layout::new(root.unwrap_or_else(Layout::default_root));
    let registry = Registry::open(&layout.registry())?;
    let fleet = Fleet::new(
        FleetConfig::new(layout),
        registry,
        Arc::new(Systemctl),
        Arc::new(ProcProbe),
    );
    let password = fleet.adopt(&name, &state, port, &version, path_kept, &title)?;
    let _ = fleet.with_registry(|r| r.audit("cli", "adopt", &name, "ok"));
    println!("adopted {name} on port {port} as the default instance; nothing was copied.");
    println!("its admin page password, shown this once: {password}");
    println!(
        "to move it in: stop its own service (systemctl --user disable --now ascension.service), \
         then start {name} from the console."
    );
    Ok(())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let outcome = match args.next().as_deref() {
        Some("master") => master(args),
        Some("manager") => manager(args),
        Some("adopt") => adopt(args),
        _ => Err(USAGE.into()),
    };
    if let Err(error) = outcome {
        eprintln!("rom-fleet: {error}");
        std::process::exit(2);
    }
}
