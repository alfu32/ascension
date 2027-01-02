// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! `rom serve`, `rom keys` and `rom client`: network play from the command line (task 86,
//! `app/docs/network.md`).

use std::io::{BufRead, IsTerminal};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use rom_match::Spec;
use rom_net::{
    AdminConfig, AdminSecret, Admission, ClientOptions, Credential, DisconnectPolicy, JoinPassword,
    MatchPlan, Operator, Server, ServerConfig, ServerHandle, StateDb, Status,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const SERVE_USAGE: &str = "usage: rom serve [--bind <addr>] [--port <n>] [--path </p/>] \
[--state-dir <dir>] [--resume] [--keys <n>] [--seed <n>] [--style <Planet|Solar|Cluster|Sector|Quadrant|Galaxy|key>] \
[--home-size <n>] [--start-placement <separate|together>] [--city-area <on|off>] [--gather-rate <pct>] [--research-speed <pct>] [--curfew \"<roster>\"] [--age <ordinal>] [--humans <n>] \
[--ai <profile:difficulty,...|none>] [--factions <key,key,...>] [--speed <percent>] \
[--on-disconnect <pause-then-computer|idle|computer>] [--wait-seconds <n>] [--takeover <profile:difficulty>] \
[--autosave-minutes <n>] [--countdown-seconds <n>] [--drop-in] [--open-world] [--wait-for-clients] [--seat-free-after <game minutes>] \
[--admission <key|open|password>] [--password-file <file>] [--slots-per-address <n>] [--trust-proxy] \
[--admin-password-file <file>] \
[--admin-token-file <file>] [--admin-presets <file>] [--admin-archive-dir <dir>]";

const KEYS_USAGE: &str = "usage: rom keys <add <n>|list> [--state-dir <dir>]";

const CLIENT_USAGE: &str = "usage: rom client <url> [--key <key> | --token <token> | --password-file <file>] [--name <name>] \
[--bot [<profile:difficulty>]] [--ticks <n>] [--faction <key>] [--seat <n>] [--not-ready] [--snapshot-dir <dir>] \
(neither key nor token joins an open server; a password server's password comes from --password-file or ROM_JOIN_PASSWORD)";

const CONSOLE_HELP: &str = "commands: status | keys <n> | start | pause | resume | speed <percent> \
| save [name] | free <seat> | kick <seat> | suspend <seat> [hours] [reason] | suspensions \
| unsuspend <suspension|all> | ban <seat> [hours] [reason] | bans | unban <ban|all> | stop";

/// A join password (task 263): from a file or `ROM_JOIN_PASSWORD`, never from a command-line
/// value, which the process list would show. `None` when neither is given.
fn join_password(file: Option<&PathBuf>) -> Result<Option<JoinPassword>> {
    if let Some(file) = file {
        warn_if_readable_by_others(file);
        let text = std::fs::read_to_string(file)
            .map_err(|e| format!("the password file cannot be read: {}", e.kind()))?;
        return Ok(Some(JoinPassword::new(text.lines().next().unwrap_or(""))?));
    }
    match std::env::var("ROM_JOIN_PASSWORD") {
        Ok(text) => Ok(Some(JoinPassword::new(&text)?)),
        Err(_) => Ok(None),
    }
}

/// The console's `ban <seat> [hours] [reason …]` (task 263): hours 0 or none for good.
fn ban_words<'a>(
    words: impl Iterator<Item = &'a str>,
) -> std::result::Result<(u32, Option<Duration>, String), String> {
    seat_hours_reason(
        words,
        "ban <seat> [hours] [reason]",
        "a ban with an end lasts at most 8784 hours; 0 bans for good",
    )
}

/// The console's `suspend <seat> [hours] [reason …]` (task 264): hours 0 or none until lifted.
fn suspend_words<'a>(
    words: impl Iterator<Item = &'a str>,
) -> std::result::Result<(u32, Option<Duration>, String), String> {
    seat_hours_reason(
        words,
        "suspend <seat> [hours] [reason]",
        "a suspension with an end lasts at most 8784 hours; 0 suspends until lifted",
    )
}

/// A seat, optional hours (0 or none for no end) and the rest as the reason.
fn seat_hours_reason<'a>(
    mut words: impl Iterator<Item = &'a str>,
    usage: &str,
    too_long: &str,
) -> std::result::Result<(u32, Option<Duration>, String), String> {
    let seat = words
        .next()
        .and_then(|w| w.parse::<u32>().ok())
        .ok_or(usage)?;
    let rest: Vec<&str> = words.collect();
    let (hours, reason) = match rest.first().map(|w| w.parse::<u64>()) {
        Some(Ok(hours)) => (hours, &rest[1..]),
        _ => (0, &rest[..]),
    };
    if hours > 24 * 366 {
        return Err(too_long.into());
    }
    let length = (hours > 0).then(|| Duration::from_secs(hours * 3600));
    Ok((seat, length, reason.join(" ")))
}

/// The suspensions in force, one line each (task 264).
fn print_suspensions(server: &ServerHandle) {
    match server.suspensions() {
        Ok(list) if list.is_empty() => println!("nobody is suspended"),
        Ok(list) => {
            let now = rom_net::state::unix_now();
            for suspension in list {
                let ends = match suspension.until {
                    Some(until) => {
                        format!("{} h left", ((until - now).max(0) as u64).div_ceil(3600))
                    }
                    None => "until lifted".into(),
                };
                println!(
                    "suspension {}: {} ({ends}){}",
                    suspension.id,
                    suspension.name,
                    if suspension.reason.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", suspension.reason)
                    }
                );
            }
        }
        Err(error) => println!("cannot read the suspensions: {error}"),
    }
}

/// The bans in force, one line each.
fn print_bans(server: &ServerHandle) {
    match server.bans() {
        Ok(bans) if bans.is_empty() => println!("nobody is banned"),
        Ok(bans) => {
            let now = rom_net::state::unix_now();
            for ban in bans {
                let ends = match ban.until {
                    Some(until) => {
                        format!("{} h left", ((until - now).max(0) as u64).div_ceil(3600))
                    }
                    None => "for good".into(),
                };
                println!(
                    "ban {}: {} ({ends}){}",
                    ban.id,
                    ban.name,
                    if ban.reason.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", ban.reason)
                    }
                );
            }
        }
        Err(error) => println!("cannot read the bans: {error}"),
    }
}

/// A map preset's name, or a map style key as given.
pub(crate) fn style_key(text: &str) -> String {
    match text.to_ascii_lowercase().as_str() {
        "planet" => "map.one_world".into(),
        "solar" => "map.solar".into(),
        "cluster" => "map.many_worlds".into(),
        "sector" => "map.sector".into(),
        "quadrant" => "map.quadrant".into(),
        "galaxy" => "map.galaxy".into(),
        _ => text.into(),
    }
}

fn specs(text: &str) -> Result<Vec<Spec>> {
    if text == "none" {
        return Ok(Vec::new());
    }
    Ok(text
        .split(',')
        .map(Spec::parse)
        .collect::<std::result::Result<Vec<_>, _>>()?)
}

/// `--seat-free-after`: game minutes, 1 to a week, as ticks (task 238).
fn seat_free_after(text: &str) -> Result<u64> {
    let minutes: u64 = text.parse()?;
    if !(1..=10_080).contains(&minutes) {
        return Err(
            format!("--seat-free-after takes 1 to 10080 game minutes, not {minutes}").into(),
        );
    }
    Ok(minutes * 60 * 20)
}

/// Sets `flag` on SIGTERM (systemd) and SIGINT (Ctrl-C).
fn on_signal(flag: &Arc<AtomicBool>) -> Result<()> {
    for signal in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT] {
        signal_hook::flag::register(signal, Arc::clone(flag))?;
    }
    Ok(())
}

/// One line about the server.
fn summary(status: &Status) -> String {
    let seats: Vec<String> = status
        .seats
        .iter()
        .map(|s| {
            let mut line = format!("{} {} {:?}", s.seat, s.name, s.state).to_lowercase();
            // How long a drop-in seat's person has been away, and whether it is free (task 238).
            if let Some(ticks) = s.away_ticks {
                line.push_str(&format!(" away {} min", ticks / 1_200));
            }
            if s.free {
                line.push_str(" free");
            }
            // An open world's away person: the adviser runs the domain, or nothing does (261).
            if !s.away_label.is_empty() {
                line.push_str(&format!(" ({})", s.away_label));
            }
            // Task 264.
            if s.suspended {
                line.push_str(" suspended");
            }
            line
        })
        .collect();
    format!(
        "{}{} tick {} speed {} %{}{}{}; seats: {}; admission {}{}; keys unused {} used {}; connections {}; hash checks {} desyncs {}",
        status.phase,
        if status.open_world {
            format!(
                " open world ({} free slots, {} active players)",
                status.free_seats, status.active_players
            )
        } else if status.drop_in {
            format!(
                " drop-in ({} free, seats freed after {} game min away)",
                status.free_seats,
                status.seat_free_after / 1_200
            )
        } else {
            String::new()
        },
        status.tick,
        status.speed,
        if status.running { ", running" } else { "" },
        if status.curfew_on { ", curfew" } else { "" },
        status
            .paused_by
            .as_ref()
            .map(|by| format!(", paused by {by}"))
            .unwrap_or_default(),
        seats.join(", "),
        status.admission,
        if status.bans > 0 {
            format!(", {} ban(s)", status.bans)
        } else {
            String::new()
        },
        status.keys.unused,
        status.keys.used,
        status.connections,
        status.hash_checks,
        status.desyncs
    )
}

/// One of the admin page's secrets (task 187): from a file (re-read when it changes) or an
/// environment variable, never from a command-line value, which the process list would show.
/// `None` when neither is given.
fn admin_secret(
    file: Option<&PathBuf>,
    variable: &str,
    from_file: fn(&std::path::Path) -> std::result::Result<AdminSecret, String>,
    from_text: fn(&str) -> std::result::Result<AdminSecret, String>,
) -> Result<Option<AdminSecret>> {
    if let Some(file) = file {
        warn_if_readable_by_others(file);
        return Ok(Some(from_file(file)?));
    }
    match std::env::var(variable) {
        Ok(text) => Ok(Some(from_text(&text)?)),
        Err(_) => Ok(None),
    }
}

#[cfg(unix)]
fn warn_if_readable_by_others(file: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    if std::fs::metadata(file).is_ok_and(|m| m.permissions().mode() & 0o077 != 0) {
        println!("warning: an admin secret's file can be read by other users; chmod 600 it");
    }
}

#[cfg(not(unix))]
fn warn_if_readable_by_others(_file: &std::path::Path) {}

/// `rom serve`.
pub fn serve(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut config = ServerConfig {
        log: Arc::new(|line| println!("{line}")),
        ..ServerConfig::default()
    };
    let mut plan = MatchPlan::default();
    let mut keys = None;
    let (mut password_file, mut token_file) = (None, None);
    let (mut presets_file, mut archive_dir) = (None, None);
    let mut join_password_file = None;
    while let Some(flag) = args.next() {
        if flag == "--resume" {
            config.resume = true;
            continue;
        }
        // Believe X-Forwarded-For from a proxy on another machine (task 263).
        if flag == "--trust-proxy" {
            config.trust_proxy = true;
            continue;
        }
        // No lobby: the match starts at once and people drop in at any moment (task 238).
        if flag == "--drop-in" {
            plan.drop_in = true;
            continue;
        }
        // An open world (task 260): drop-in, free slots hold nothing, the match never ends.
        if flag == "--open-world" {
            plan.open_world = true;
            continue;
        }
        // Strict lockstep: each tick waits for every connected client (`rom bench-net`).
        if flag == "--wait-for-clients" {
            config.wait_for_clients = true;
            continue;
        }
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}; {SERVE_USAGE}"))?;
        match flag.as_str() {
            "--bind" => config.bind = value.parse::<IpAddr>()?,
            "--port" => config.port = value.parse()?,
            "--path" => {
                let mut path = value;
                if !path.starts_with('/') {
                    path.insert(0, '/');
                }
                if !path.ends_with('/') {
                    path.push('/');
                }
                config.path = path;
            }
            "--state-dir" => config.state_dir = PathBuf::from(value),
            "--keys" => keys = Some(value.parse::<u32>()?),
            "--seed" => plan.seed = value.parse()?,
            "--style" => plan.style = Some(style_key(&value)),
            "--home-size" | "--sphere" => plan.home_size = Some(value.parse()?),
            "--start-placement" => plan.start_placement = Some(value),
            "--city-area" => {
                crate::ai_match_cmd::parse_city_area(&value)?;
                plan.city_area = Some(value.trim().to_ascii_lowercase());
            }
            "--gather-rate" => {
                plan.pace.gather_rate = crate::ai_match_cmd::parse_gather_rate(&value)?;
            }
            "--research-speed" => {
                plan.pace.research_time = crate::ai_match_cmd::parse_research_speed(&value)?;
            }
            // Weekly UTC hours without attacks between players (task 184).
            "--curfew" => plan.curfew = rom_match::Roster::parse(&value)?,
            "--age" => plan.age = Some(value.parse()?),
            "--humans" => plan.humans = value.parse()?,
            "--ai" => plan.ai = specs(&value)?,
            "--factions" => plan.factions = value.split(',').map(str::to_owned).collect(),
            "--speed" => config.speed = value.parse::<u32>()?.clamp(1, 10_000),
            "--on-disconnect" => {
                config.on_disconnect = DisconnectPolicy::parse(&value)
                    .ok_or_else(|| format!("unknown --on-disconnect {value}; {SERVE_USAGE}"))?
            }
            "--wait-seconds" => config.wait = Duration::from_secs(value.parse()?),
            "--takeover" => config.takeover = Spec::parse(&value)?,
            "--autosave-minutes" => {
                let minutes: u64 = value.parse()?;
                config.autosave = (minutes > 0).then(|| Duration::from_secs(minutes * 60));
            }
            "--countdown-seconds" => config.countdown = Duration::from_secs(value.parse()?),
            "--seat-free-after" => config.seat_free_after = seat_free_after(&value)?,
            // How people without a key are admitted (task 263).
            "--admission" => {
                plan.admission = Some(Admission::parse(&value).ok_or_else(|| {
                    format!("unknown --admission {value}: key, open or password; {SERVE_USAGE}")
                })?)
            }
            "--password-file" => join_password_file = Some(PathBuf::from(value)),
            "--slots-per-address" => config.limits.slots_per_address = value.parse()?,
            "--admin-password-file" => password_file = Some(PathBuf::from(value)),
            "--admin-token-file" => token_file = Some(PathBuf::from(value)),
            "--admin-presets" => presets_file = Some(PathBuf::from(value)),
            "--admin-archive-dir" => archive_dir = Some(PathBuf::from(value)),
            _ => return Err(format!("unknown argument: {flag}; {SERVE_USAGE}").into()),
        }
    }
    let humans = plan.humans;
    let admission = plan
        .admission
        .unwrap_or_else(|| Admission::default_for(plan.open_world));
    config.plan = plan;
    config.join_password = join_password(join_password_file.as_ref())?;
    let mut admin = AdminConfig::new(&config.state_dir);
    admin.password = admin_secret(
        password_file.as_ref(),
        "ROM_ADMIN_PASSWORD",
        AdminSecret::password_file,
        AdminSecret::password,
    )?;
    admin.token = admin_secret(
        token_file.as_ref(),
        "ROM_ADMIN_TOKEN",
        AdminSecret::token_file,
        AdminSecret::token,
    )?;
    if let Some(file) = presets_file {
        admin.presets_file = file;
    }
    if let Some(dir) = archive_dir {
        admin.archive_dir = dir;
    }
    match (admin.password.is_some(), admin.token.is_some()) {
        (false, false) => println!(
            "the admin page is off: no password (--admin-password-file, ROM_ADMIN_PASSWORD) \
             and no token (--admin-token-file, ROM_ADMIN_TOKEN)"
        ),
        (false, true) => println!("the admin API answers the token only: no password, no page"),
        _ => {}
    }
    config.admin = admin.is_on().then_some(admin);
    let stop = Arc::new(AtomicBool::new(false));
    on_signal(&stop)?;
    println!(
        "rom serve {} rules {} (protocol {}), state in {}",
        rom_net::VERSION,
        rom_match::rules_fingerprint_hex(),
        rom_net::PROTOCOL,
        config.state_dir.display()
    );
    let resume = config.resume;
    let path = config.path.clone();
    let server = Server::start(config)?;
    println!(
        "address: http://{}{path}  (status: http://{}{path}status)",
        server.addr(),
        server.addr()
    );
    // An open or password server needs no keys to begin with (task 263).
    let first = keys.unwrap_or(if resume || admission.keyless() {
        0
    } else {
        humans
    });
    for key in server.add_keys(first, false)? {
        println!("key: {key}");
    }
    let (lines_tx, lines) = mpsc::channel::<String>();
    if std::io::stdin().is_terminal() {
        println!("{CONSOLE_HELP}");
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if lines_tx.send(line).is_err() {
                    break;
                }
            }
        });
    }
    loop {
        if stop.load(Ordering::SeqCst) {
            println!("stopping on a signal: saving");
            server.stop();
            return Ok(());
        }
        if server.is_finished() {
            server.wait();
            return Ok(());
        }
        let Ok(line) = lines.recv_timeout(Duration::from_millis(100)) else {
            continue;
        };
        let mut words = line.split_whitespace();
        let command = words.next().unwrap_or("");
        // Task 263: kicks, bans and lifting them; task 264: suspensions.
        match command {
            "suspend" => {
                match suspend_words(words) {
                    Ok((seat, length, reason)) => match server.suspend(seat, length, &reason) {
                        Ok(done) => println!("{done}"),
                        Err(why) => println!("cannot suspend seat {seat}: {why}"),
                    },
                    Err(usage) => println!("{usage}"),
                }
                continue;
            }
            "suspensions" => {
                print_suspensions(&server);
                continue;
            }
            "unsuspend" => {
                let id = match words.next() {
                    Some("all") => Ok(None),
                    Some(id) => id.parse::<i64>().map(Some).map_err(|_| ()),
                    None => Err(()),
                };
                match id {
                    Ok(id) => match server.unsuspend(id) {
                        Ok(done) => println!("{done}"),
                        Err(why) => println!("cannot lift: {why}; `suspensions` lists them"),
                    },
                    Err(()) => println!("unsuspend <suspension|all>"),
                }
                continue;
            }
            "kick" => {
                match words.next().map(str::parse::<u32>) {
                    Some(Ok(seat)) => match server.kick(seat) {
                        Ok(done) => println!("{done}"),
                        Err(why) => println!("cannot kick seat {seat}: {why}"),
                    },
                    _ => println!("kick <seat>"),
                }
                continue;
            }
            "ban" => {
                match ban_words(words) {
                    Ok((seat, length, reason)) => match server.ban(seat, length, &reason) {
                        Ok(done) => println!("{done}"),
                        Err(why) => println!("cannot ban seat {seat}: {why}"),
                    },
                    Err(usage) => println!("{usage}"),
                }
                continue;
            }
            "bans" => {
                print_bans(&server);
                continue;
            }
            "unban" => {
                match words.next() {
                    Some("all") => match server.unban_all() {
                        Ok(n) => println!("lifted {n} ban(s)"),
                        Err(error) => println!("cannot lift the bans: {error}"),
                    },
                    Some(id) => match id.parse::<i64>().map(|id| (id, server.unban(id))) {
                        Ok((id, Ok(true))) => println!("lifted ban {id}"),
                        Ok((id, Ok(false))) => println!("no ban {id}; `bans` lists them"),
                        Ok((_, Err(error))) => println!("cannot lift the ban: {error}"),
                        Err(_) => println!("unban <ban|all>"),
                    },
                    None => println!("unban <ban|all>"),
                }
                continue;
            }
            _ => {}
        }
        let argument = words.next();
        match (command, argument) {
            ("", _) => {}
            ("status", _) => println!("{}", summary(&server.status())),
            ("keys", n) => match n.map(str::parse::<u32>) {
                Some(Ok(n)) => match server.add_keys(n, false) {
                    Ok(keys) => keys.iter().for_each(|k| println!("key: {k}")),
                    Err(error) => println!("cannot add keys: {error}"),
                },
                _ => println!("keys <n>"),
            },
            ("start", _) => {
                server.command(Operator::Start);
            }
            ("pause", _) => {
                server.command(Operator::Pause);
            }
            ("resume", _) => {
                server.command(Operator::Resume);
            }
            ("speed", Some(pct)) => match pct.parse() {
                Ok(pct) => {
                    server.command(Operator::Speed(pct));
                }
                Err(_) => println!("speed <percent>"),
            },
            ("save", name) => {
                server.command(Operator::Save(name.map(str::to_owned)));
            }
            ("free", Some(seat)) => match seat.parse() {
                Ok(seat) => match server.free_seat(seat) {
                    Ok(done) => println!("{done}"),
                    Err(why) => println!("cannot free seat {seat}: {why}"),
                },
                Err(_) => println!("free <seat>"),
            },
            ("stop", _) => {
                server.stop();
                return Ok(());
            }
            _ => println!("{CONSOLE_HELP}"),
        }
    }
}

/// `rom keys add N | list`.
pub fn keys(mut args: impl Iterator<Item = String>) -> Result<()> {
    let action = args.next().ok_or(KEYS_USAGE)?;
    let mut count = None;
    if action == "add" {
        count = Some(args.next().ok_or(KEYS_USAGE)?.parse::<u32>()?);
    } else if action != "list" {
        return Err(KEYS_USAGE.into());
    }
    let mut dir = PathBuf::from("rom-server");
    while let Some(flag) = args.next() {
        match (flag.as_str(), args.next()) {
            ("--state-dir", Some(value)) => dir = PathBuf::from(value),
            _ => return Err(KEYS_USAGE.into()),
        }
    }
    let db = StateDb::open(&dir)?;
    if let Some(n) = count {
        for key in db.add_keys(n, false)? {
            println!("{key}");
        }
    }
    let counts = db.key_counts()?;
    eprintln!(
        "keys in {}: {} unused, {} used",
        dir.display(),
        counts.unused,
        counts.used
    );
    Ok(())
}

/// `rom client`.
pub fn client(mut args: impl Iterator<Item = String>) -> Result<()> {
    let url = args.next().ok_or(CLIENT_USAGE)?;
    if url.starts_with("--") {
        return Err(CLIENT_USAGE.into());
    }
    let mut credential = None;
    let mut options = ClientOptions::new(&url, Credential::Key(String::new()));
    let mut args = args.peekable();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--bot" => {
                let spec = match args.peek() {
                    Some(next) if !next.starts_with("--") => {
                        Spec::parse(&args.next().unwrap_or_default())?
                    }
                    _ => Spec::default(),
                };
                options.bot = Some(spec);
            }
            "--not-ready" => options.ready = false,
            _ => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("missing value for {flag}; {CLIENT_USAGE}"))?;
                match flag.as_str() {
                    "--key" => credential = Some(Credential::Key(value)),
                    "--token" => credential = Some(Credential::Token(value)),
                    "--password-file" => {
                        let password =
                            join_password(Some(&PathBuf::from(value)))?.ok_or(CLIENT_USAGE)?;
                        credential = Some(Credential::Password(password.text().to_owned()));
                    }
                    "--name" => options.name = value,
                    "--ticks" => options.ticks = Some(value.parse()?),
                    "--faction" => options.faction = Some(value),
                    "--seat" => options.seat = Some(value.parse()?),
                    "--snapshot-dir" => options.snapshot_dir = PathBuf::from(value),
                    _ => return Err(format!("unknown argument: {flag}; {CLIENT_USAGE}").into()),
                }
            }
        }
    }
    // Neither key nor token: an open server, or a password server with ROM_JOIN_PASSWORD
    // (task 263).
    options.credential = match credential {
        Some(credential) => credential,
        None => match join_password(None)? {
            Some(password) => Credential::Password(password.text().to_owned()),
            None => Credential::Open,
        },
    };
    let stop = Arc::new(AtomicBool::new(false));
    on_signal(&stop)?;
    options.stop = Some(stop);
    options.log = Some(Arc::new(|line| println!("{line}")));
    let report = rom_net::run_client(options)?;
    println!(
        "client seat={} tick={} hash={:016x} hashes={} snapshots={} desyncs={} orders={} rejected={} ended={:?}",
        report.seat,
        report.tick,
        report.hash,
        report.hashes.len(),
        report.snapshots,
        report.desyncs,
        report.orders,
        report.rejected,
        report.ended
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_name_their_styles() {
        assert_eq!(style_key("Cluster"), "map.many_worlds");
        assert_eq!(style_key("solar"), "map.solar");
        assert_eq!(style_key("map.galaxy"), "map.galaxy");
        assert_eq!(specs("none").unwrap(), Vec::new());
        assert_eq!(specs("builder:tough,balanced").unwrap().len(), 2);
        assert!(specs(":x").is_err());
        assert_eq!(seat_free_after("30").unwrap(), 36_000);
        assert!(seat_free_after("0").is_err());
        assert!(seat_free_after("10081").is_err());
    }

    #[test]
    fn ban_commands_read_their_words() {
        let words = |text: &'static str| ban_words(text.split_whitespace());
        assert_eq!(words("2").unwrap(), (2, None, String::new()));
        assert_eq!(
            words("2 24 spam in chat").unwrap(),
            (
                2,
                Some(Duration::from_secs(24 * 3600)),
                "spam in chat".into()
            )
        );
        assert_eq!(words("3 0").unwrap(), (3, None, String::new()));
        assert_eq!(words("1 griefing").unwrap(), (1, None, "griefing".into()));
        assert!(words("").is_err());
        assert!(words("x 2").is_err());
        assert!(words("1 9000").is_err());
        // Task 264: the suspension reads the same words; without hours it lasts until lifted.
        let suspend = |text: &'static str| suspend_words(text.split_whitespace());
        assert_eq!(suspend("4").unwrap(), (4, None, String::new()));
        assert_eq!(
            suspend("4 24 insults").unwrap(),
            (4, Some(Duration::from_secs(24 * 3600)), "insults".into())
        );
        assert!(suspend("x").unwrap_err().starts_with("suspend <seat>"));
        assert!(suspend("1 9000").is_err());
    }
}
