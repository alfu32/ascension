// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! `rom bench-net` (task 262): how an open world's server copes with many slots. For each size
//! N it starts `rom serve` as a child process (an open world of N slots on loopback, strict
//! lockstep), drops in N - 1 clients, plays a warm-up, drops in the last client (the snapshot of
//! a world under way), then measures a window of ticks: the server's tick time, its memory and
//! processor time, the bytes each client receives, and whether everyone keeps step. The clients
//! are `rom_net::bench::Pool`: one connection and one computer player per slot, one shared
//! follower world.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rom_match::Spec;
use rom_net::bench::Pool;
use rom_net::{ServerUrl, Status};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "usage: rom bench-net [--sizes 8,16,32,64] [--style <key>] [--seed <n>] \
[--warmup <ticks>] [--window <ticks>] [--speed <percent>] [--bot <profile:difficulty>] \
[--keep-snapshot <dir>]";

/// Ticks per game second at speed 100 %.
const TICKS_PER_SECOND: u64 = 20;

/// What the bench was asked.
struct Options {
    sizes: Vec<u32>,
    style: String,
    seed: u64,
    warmup: u64,
    window: u64,
    speed: u32,
    bot: Spec,
    keep_snapshot: Option<PathBuf>,
}

/// One size's results.
#[derive(Default)]
struct Row {
    n: u32,
    build_ms: u64,
    first_join: (u64, Duration),
    joins_took: Duration,
    late_join: (u64, Duration),
    late_gzip: Option<u64>,
    snapshot_make_ms: u64,
    mean_us: u64,
    mean_no_hash_us: u64,
    worst_us: u64,
    hash_ms: u64,
    cpu_ms_per_tick: Option<f64>,
    hub_busy_pct: u64,
    rss_mb: Option<u64>,
    peak_mb: Option<u64>,
    bytes_per_tick: u64,
    real_bytes_per_second: u64,
    window_seconds: f64,
    ticks_per_second: f64,
    orders: u64,
    rejected: u64,
    hash_checks: u64,
    desyncs: u64,
    client_desyncs: u32,
    lag: u64,
    entities: usize,
    active: u32,
}

pub fn run(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut options = Options {
        sizes: vec![8, 16, 32, 64],
        style: "map.galaxy".into(),
        seed: 1,
        warmup: 6_000,
        window: 2_400,
        speed: 10_000,
        bot: Spec::default(),
        keep_snapshot: None,
    };
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}; {USAGE}"))?;
        match flag.as_str() {
            "--sizes" => {
                options.sizes = value
                    .split(',')
                    .map(|n| n.trim().parse::<u32>())
                    .collect::<std::result::Result<_, _>>()?
            }
            "--style" => options.style = crate::net_cmd::style_key(&value),
            "--seed" => options.seed = value.parse()?,
            "--warmup" => options.warmup = value.parse()?,
            "--window" => options.window = value.parse::<u64>()?.max(HASH_TICKS),
            "--speed" => options.speed = value.parse::<u32>()?.clamp(1, 10_000),
            "--bot" => options.bot = Spec::parse(&value)?,
            "--keep-snapshot" => options.keep_snapshot = Some(PathBuf::from(value)),
            _ => return Err(format!("unknown argument: {flag}; {USAGE}").into()),
        }
    }
    if options.sizes.iter().any(|&n| n < 2) {
        return Err("every size is 2 or more (one client drops in late)".into());
    }
    println!(
        "rom bench-net {}: style {}, seed {}, warm-up {} ticks, window {} ticks, speed {} %, \
         computer players {}, {} processors",
        rom_net::VERSION,
        options.style,
        options.seed,
        options.warmup,
        options.window,
        options.speed,
        options.bot,
        std::thread::available_parallelism().map_or(0, |n| n.get())
    );
    let mut rows = Vec::new();
    for &n in &options.sizes {
        println!("--- N = {n}");
        let row = bench(&options, n)?;
        print_row(&row);
        rows.push(row);
    }
    println!();
    println!("{}", markdown_head());
    for row in &rows {
        println!("{}", markdown_row(row));
    }
    Ok(())
}

/// The window is at least one hash interval long.
const HASH_TICKS: u64 = rom_net::HASH_EVERY;

/// The server child and what it printed.
struct ServerChild {
    child: Child,
    url: String,
    build_ms: u64,
    dir: PathBuf,
}

impl Drop for ServerChild {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Starts `rom serve`: an open world of `n` slots, keyless, no limit per address, lockstep.
fn start_server(options: &Options, n: u32) -> Result<ServerChild> {
    let dir = std::env::temp_dir().join(format!("rom-bench-net-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let mut child = Command::new(std::env::current_exe()?)
        .args(["serve", "--bind", "127.0.0.1", "--port", "0", "--state-dir"])
        .arg(&dir)
        .args(["--open-world", "--wait-for-clients", "--ai", "none"])
        .args(["--humans", &n.to_string()])
        .args(["--style", &options.style])
        .args(["--seed", &options.seed.to_string()])
        .args(["--speed", &options.speed.to_string()])
        .args(["--admission", "open", "--slots-per-address", "0"])
        .args(["--autosave-minutes", "0"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let stdout = child.stdout.take().ok_or("no output from the server")?;
    let (tx, rx) = mpsc::channel::<String>();
    let log = dir.join("serve.log");
    std::thread::spawn(move || {
        let mut file = std::fs::File::create(log).ok();
        for line in BufReader::new(stdout).lines().map_while(|l| l.ok()) {
            if let Some(file) = file.as_mut() {
                let _ = writeln!(file, "{line}");
            }
            let _ = tx.send(line);
        }
    });
    let mut server = ServerChild {
        child,
        url: String::new(),
        build_ms: 0,
        dir,
    };
    let deadline = Instant::now() + Duration::from_secs(600);
    while server.url.is_empty() {
        let left = deadline.saturating_duration_since(Instant::now());
        let line = rx
            .recv_timeout(left)
            .map_err(|_| "the server did not start")?;
        if let Some(ms) = line
            .strip_prefix("the match starts (")
            .and_then(|rest| rest.split(" ms").next())
        {
            server.build_ms = ms.parse().unwrap_or(0);
        }
        if let Some(rest) = line.strip_prefix("address: ") {
            server.url = rest.split_whitespace().next().unwrap_or("").to_owned();
        }
    }
    // Keep reading so the server never blocks on a full pipe.
    std::thread::spawn(move || while rx.recv().is_ok() {});
    Ok(server)
}

fn status(url: &ServerUrl) -> Result<Status> {
    Ok(rom_net::server::fetch_status(url)?)
}

/// `VmRSS` and `VmHWM` of a process, in megabytes (Linux only).
fn memory_mb(pid: u32) -> (Option<u64>, Option<u64>) {
    let Ok(text) = std::fs::read_to_string(format!("/proc/{pid}/status")) else {
        return (None, None);
    };
    let field = |name: &str| {
        text.lines()
            .find(|l| l.starts_with(name))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|kb| kb.parse::<u64>().ok())
            .map(|kb| kb / 1024)
    };
    (field("VmRSS:"), field("VmHWM:"))
}

/// User and system processor time of a process, in clock ticks of 1/100 s (Linux only).
fn cpu_ticks(pid: u32) -> Option<u64> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The fields after the command name, which is in parentheses.
    let rest = &text[text.rfind(')')? + 2..];
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let utime: u64 = fields.get(11)?.parse().ok()?;
    let stime: u64 = fields.get(12)?.parse().ok()?;
    Some(utime + stime)
}

/// The snapshot's size compressed by `gzip -6`, when gzip is installed.
fn gzip_size(bytes: &[u8]) -> Option<u64> {
    let mut child = Command::new("gzip")
        .arg("-c")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let input = bytes.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let output = child.wait_with_output().ok()?;
    writer.join().ok()?.ok()?;
    output
        .status
        .success()
        .then_some(output.stdout.len() as u64)
}

fn bench(options: &Options, n: u32) -> Result<Row> {
    let server = start_server(options, n)?;
    let log = server.dir.join("serve.log");
    let row = measure(options, n, &server).inspect_err(|_| {
        // What the server said last, before its folder goes.
        if let Ok(text) = std::fs::read_to_string(&log) {
            let lines: Vec<&str> = text.lines().collect();
            for line in &lines[lines.len().saturating_sub(15)..] {
                eprintln!("[server] {line}");
            }
        }
    });
    drop(server);
    row
}

fn measure(options: &Options, n: u32, server: &ServerChild) -> Result<Row> {
    let url = ServerUrl::parse(&server.url)?;
    let pid = server.child.id();
    let mut row = Row {
        n,
        build_ms: server.build_ms,
        ..Row::default()
    };
    let snapshots = server.dir.join("client");
    let mut pool = Pool::new(&server.url, options.bot.clone(), snapshots);
    // Everyone but one drops in at the start.
    let began = Instant::now();
    for i in 1..n {
        let joined = pool.join(&format!("bench {i}"), false)?;
        if i == 1 {
            row.first_join = (joined.snapshot_bytes, joined.took);
        }
    }
    row.joins_took = began.elapsed();
    println!(
        "{} clients in after {:.1} s; first snapshot {} kB in {} ms",
        n - 1,
        row.joins_took.as_secs_f64(),
        row.first_join.0 / 1024,
        row.first_join.1.as_millis()
    );
    let stall = Duration::from_secs(120);
    let start = pool.tick();
    let progress = |pool: &Pool| {
        let recent = status(&url)
            .map(|s| format!("{:.1} ms", s.perf.recent_mean_micros as f64 / 1000.0))
            .unwrap_or_default();
        print!(
            "\r  tick {} (server tick, last minute: {recent})   ",
            pool.tick()
        );
        let _ = std::io::stdout().flush();
    };
    pool.run_until(
        start + options.warmup,
        Duration::from_secs(5),
        stall,
        progress,
    )?;
    println!();
    // The last one drops in to a world under way.
    let late = pool.join(&format!("bench {n}"), true)?;
    row.late_join = (late.snapshot_bytes, late.took);
    if let Some(bytes) = &late.snapshot {
        row.late_gzip = gzip_size(bytes);
        if let Some(dir) = &options.keep_snapshot {
            std::fs::create_dir_all(dir)?;
            std::fs::write(dir.join(format!("snapshot-{n}.rom")), bytes)?;
        }
    }
    let before = status(&url)?;
    row.snapshot_make_ms = before.perf.snapshot_micros / 1000;
    println!(
        "late drop-in at tick {}: snapshot {} kB (gzip {} kB) made in {} ms, received in {} ms",
        late.tick,
        late.snapshot_bytes / 1024,
        row.late_gzip.map_or("?".into(), |b| (b / 1024).to_string()),
        row.snapshot_make_ms,
        late.took.as_millis()
    );
    // The window.
    let received = pool.received_by_seat();
    let traffic = pool.traffic();
    let cpu = cpu_ticks(pid);
    let wall = Instant::now();
    let end = pool.tick() + options.window;
    let mut worst = 0;
    let mut problem = None;
    pool.run_until(end, Duration::from_millis(250), stall, |pool| {
        match status(&url) {
            Ok(s) if s.perf.ticks > before.perf.ticks + rom_net::HASH_EVERY => {
                worst = worst.max(s.perf.recent_max_micros);
            }
            Ok(_) => {}
            Err(error) => problem = Some(error.to_string()),
        }
        progress(pool);
    })?;
    println!();
    if let Some(problem) = problem {
        return Err(problem.into());
    }
    let seconds = wall.elapsed().as_secs_f64();
    let after = status(&url)?;
    let ticks = after.perf.ticks.saturating_sub(before.perf.ticks).max(1);
    let lead = after
        .perf
        .lead_micros
        .saturating_sub(before.perf.lead_micros);
    let hashing = after
        .perf
        .hash_micros
        .saturating_sub(before.perf.hash_micros);
    row.mean_us = lead / ticks;
    row.mean_no_hash_us = lead.saturating_sub(hashing) / ticks;
    row.hash_ms = after.perf.last_hash_micros / 1000;
    row.worst_us = worst.max(after.perf.recent_max_micros);
    row.hub_busy_pct = (after
        .perf
        .busy_micros
        .saturating_sub(before.perf.busy_micros) as f64
        / (seconds * 10_000.0)) as u64;
    row.cpu_ms_per_tick = cpu
        .zip(cpu_ticks(pid))
        .map(|(a, b)| (b.saturating_sub(a) as f64) * 10.0 / ticks as f64);
    (row.rss_mb, row.peak_mb) = memory_mb(pid);
    let now = pool.received_by_seat();
    let per_client: Vec<u64> = now
        .iter()
        .zip(received.iter().chain(std::iter::repeat(&0)))
        .map(|(b, a)| b.saturating_sub(*a))
        .collect();
    let mean_client = per_client.iter().sum::<u64>() / per_client.len().max(1) as u64;
    row.bytes_per_tick = mean_client / ticks;
    row.real_bytes_per_second = (mean_client as f64 / seconds) as u64;
    row.window_seconds = seconds;
    row.ticks_per_second = ticks as f64 / seconds;
    let traffic_now = pool.traffic();
    row.orders = traffic_now.orders - traffic.orders;
    row.rejected = traffic_now.rejected - traffic.rejected;
    row.hash_checks = after.hash_checks - before.hash_checks;
    row.desyncs = after.desyncs;
    row.client_desyncs = pool.desyncs;
    row.lag = after.tick.saturating_sub(pool.slowest_turn());
    row.active = after.active_players;
    row.entities = pool
        .follower()
        .map_or(0, |f| f.core().world().entities().count());
    pool.close();
    Ok(row)
}

fn print_row(r: &Row) {
    println!(
        "N {}: server tick mean {:.2} ms ({:.2} ms without hashing), worst {:.2} ms without \
         hashing, one hash {} ms; server processor {} ms/tick, hub busy \
         {} %; memory {} MB (peak {} MB); per client {} B/tick = {:.1} kB/s at speed 100 \
         ({:.1} kB/s measured at {:.0} ticks/s); orders {} ({} refused); hash checks {}, desyncs \
         {} (clients {}), lag {} ticks; {} active players, {} entities",
        r.n,
        r.mean_us as f64 / 1000.0,
        r.mean_no_hash_us as f64 / 1000.0,
        r.worst_us as f64 / 1000.0,
        r.hash_ms,
        r.cpu_ms_per_tick.map_or("?".into(), |v| format!("{v:.2}")),
        r.hub_busy_pct,
        r.rss_mb.map_or("?".into(), |v| v.to_string()),
        r.peak_mb.map_or("?".into(), |v| v.to_string()),
        r.bytes_per_tick,
        (r.bytes_per_tick * TICKS_PER_SECOND) as f64 / 1024.0,
        r.real_bytes_per_second as f64 / 1024.0,
        r.ticks_per_second,
        r.orders,
        r.rejected,
        r.hash_checks,
        r.desyncs,
        r.client_desyncs,
        r.lag,
        r.active,
        r.entities
    );
}

fn markdown_head() -> String {
    "| N | build | mean tick | without hashing | worst (no hash) | one hash | server CPU/tick | \
     memory (peak) | first snapshot | late snapshot (gzip) | late join | per client at speed \
     100 | in step |\n\
     | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"
        .into()
}

fn markdown_row(r: &Row) -> String {
    format!(
        "| {} | {:.1} s | {:.2} ms | {:.2} ms | {:.2} ms | {} ms | {} | {} MB ({} MB) | {} kB | \
         {} kB ({}) | {} ms (made in {} ms) | {:.1} kB/s | {} |",
        r.n,
        r.build_ms as f64 / 1000.0,
        r.mean_us as f64 / 1000.0,
        r.mean_no_hash_us as f64 / 1000.0,
        r.worst_us as f64 / 1000.0,
        r.hash_ms,
        r.cpu_ms_per_tick
            .map_or("?".into(), |v| format!("{v:.2} ms")),
        r.rss_mb.map_or("?".into(), |v| v.to_string()),
        r.peak_mb.map_or("?".into(), |v| v.to_string()),
        r.first_join.0 / 1024,
        r.late_join.0 / 1024,
        r.late_gzip
            .map_or("?".into(), |b| format!("{} kB", b / 1024)),
        r.late_join.1.as_millis(),
        r.snapshot_make_ms,
        (r.bytes_per_tick * TICKS_PER_SECOND) as f64 / 1024.0,
        if r.desyncs == 0 && r.client_desyncs == 0 && r.lag <= 2 {
            format!("yes ({} checks)", r.hash_checks)
        } else {
            format!(
                "no: {} desyncs, lag {} ticks",
                r.desyncs + u64::from(r.client_desyncs),
                r.lag
            )
        }
    )
}
