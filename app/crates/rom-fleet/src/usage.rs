// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Usage figures (`docs/server-fleet.md` section 7), sampled every 10 s into the registry:
//!
//! - **per instance:** processor and memory of the unit's cgroup (manager and game together,
//!   `systemctl --user show`), the size of its folders every 5 minutes, and people and tick
//!   from its `/status`;
//! - **the host:** processor from `/proc/stat`, memory from `/proc/meminfo`, the disk of the
//!   fleet's folder from `df`, the load average.
//!
//! Every sample of the last 24 hours is kept, one per 5 minutes for 30 days, none older.
//! Processor figures are in percent of one core, for the host as for the instances.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::layout::InstanceEnv;
use crate::master::{Fleet, Live};
use crate::registry::{HostSample, Sample, State};

/// How often a folder's size is measured.
const DISK_EVERY: Duration = Duration::from_secs(300);
/// How often old samples are thinned.
const PRUNE_EVERY: Duration = Duration::from_secs(3600);

/// What the sampler remembers between rounds.
#[derive(Default)]
pub struct Sampler {
    cpu: BTreeMap<String, (Instant, u64)>,
    disk: BTreeMap<String, (Instant, u64)>,
    host_cpu: Option<(u64, u64)>,
    pruned: Option<Instant>,
}

fn cpus() -> u64 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u64)
}

impl Sampler {
    /// One round: the units' states, then a sample of each running instance and of the host.
    pub fn round(&mut self, fleet: &Fleet) {
        fleet.reconcile();
        let now = crate::unix_now() as i64;
        let at = now - now % 10;
        let instances = fleet.instances().unwrap_or_default();
        for i in instances.iter().filter(|i| i.state != State::Archived) {
            if i.state != State::Running {
                fleet.set_live(&i.name, None);
                fleet.set_game_state(&i.name, None);
                self.cpu.remove(&i.name);
                continue;
            }
            fleet.read_game_state(i, Duration::from_secs(2));
            let unit = (!i.external).then(|| fleet.units().status(&i.name));
            let cpu_pct = unit.as_ref().and_then(|u| u.cpu_nsec).and_then(|nsec| {
                let earlier = self.cpu.insert(i.name.clone(), (Instant::now(), nsec));
                let (then, before) = earlier?;
                let wall = then.elapsed().as_nanos() as u64;
                (wall > 0).then(|| (nsec.saturating_sub(before) * 100 / wall) as i64)
            });
            let disk = self.disk_of(fleet, &i.name);
            let status = fleet.game_status(i, Duration::from_secs(2));
            let live = status.as_ref().map(|s| Live {
                phase: s
                    .get("phase")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                players: s.get("connections").and_then(Value::as_u64).unwrap_or(0),
                tick: s.get("tick").and_then(Value::as_u64).unwrap_or(0),
                version: s
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                drop_in: s.get("drop_in").and_then(Value::as_bool).unwrap_or(false),
                free_seats: s.get("free_seats").and_then(Value::as_u64).unwrap_or(0),
                open_world: s
                    .get("open_world")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                active_players: s.get("active_players").and_then(Value::as_u64).unwrap_or(0),
                admission: s
                    .get("admission")
                    .and_then(Value::as_str)
                    .unwrap_or("key")
                    .to_owned(),
            });
            let sample = Sample {
                at,
                cpu_pct,
                rss: unit.as_ref().and_then(|u| u.memory).map(|m| m as i64),
                disk: disk.map(|d| d as i64),
                players: live.as_ref().map(|l| l.players as i64),
                tick: live.as_ref().map(|l| l.tick as i64),
            };
            fleet.set_live(&i.name, live);
            let _ = fleet.with_registry(|r| r.add_sample(&i.name, &sample));
        }
        let host = self.host(fleet, at);
        let _ = fleet.with_registry(|r| r.add_host_sample(&host));
        if self.pruned.is_none_or(|t| t.elapsed() >= PRUNE_EVERY) {
            self.pruned = Some(Instant::now());
            let _ = fleet.with_registry(|r| r.prune(now));
        }
    }

    /// An instance's folders' size, measured at most every 5 minutes.
    fn disk_of(&mut self, fleet: &Fleet, name: &str) -> Option<u64> {
        if let Some((at, size)) = self.disk.get(name)
            && at.elapsed() < DISK_EVERY
        {
            return Some(*size);
        }
        let layout = &fleet.config.layout;
        let mut folders: Vec<PathBuf> = vec![layout.instance(name)];
        if let Some(state) = InstanceEnv::read(&layout.env_file(name))
            .ok()
            .and_then(|e| e.get("ASC_STATE_DIR").map(PathBuf::from))
        {
            folders.push(state);
        }
        let size = folders.iter().map(|f| crate::host::folder_size(f)).sum();
        self.disk.insert(name.to_owned(), (Instant::now(), size));
        Some(size)
    }

    fn host(&mut self, fleet: &Fleet, at: i64) -> HostSample {
        let probe = fleet.probe();
        let memory = probe.memory();
        let disk = probe.disk(&fleet.config.layout.root);
        let ticks = probe.cpu_ticks();
        let cpu_pct = match (self.host_cpu, ticks) {
            (Some((busy0, total0)), Some((busy, total))) if total > total0 => {
                Some(((busy - busy0.min(busy)) * 100 * cpus() / (total - total0)) as i64)
            }
            _ => None,
        };
        self.host_cpu = ticks;
        HostSample {
            at,
            cpu_pct,
            mem_used: memory.map(|(t, a)| t.saturating_sub(a) as i64),
            mem_total: memory.map(|(t, _)| t as i64),
            disk_used: disk.map(|(u, _)| u as i64),
            disk_total: disk.map(|(_, t)| t as i64),
            load1: probe.load1().map(|l| l as i64),
        }
    }
}

/// Samples every `every` until `stop` is set.
pub fn spawn(fleet: Arc<Fleet>, stop: Arc<AtomicBool>, every: Duration) {
    let _ = std::thread::Builder::new()
        .name("rom-fleet usage".into())
        .spawn(move || {
            let mut sampler = Sampler::default();
            while !stop.load(Ordering::SeqCst) {
                sampler.round(&fleet);
                let until = Instant::now() + every;
                while Instant::now() < until && !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        });
}

/// The width of a sparkline's bucket: 96 over 24 hours.
pub const SPARK_BUCKET: i64 = 900;

/// `GET host`: the host now and over 24 hours (every sample with `history`, and always as
/// sparkline buckets), the instances' sum, and the rest of the host (what it uses beyond the
/// instances: nginx, other sites).
pub fn host_view(fleet: &Fleet, history: bool) -> Value {
    let since = crate::unix_now() as i64 - 24 * 3600;
    let latest = fleet
        .with_registry(|r| r.host_samples(crate::unix_now() as i64 - 600))
        .unwrap_or_default()
        .last()
        .cloned();
    let history = if history {
        fleet
            .with_registry(|r| r.host_samples(since))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let spark = fleet
        .with_registry(|r| r.host_spark(since, SPARK_BUCKET))
        .unwrap_or_default();
    let mut sum = json!({ "cpuPct": 0, "rss": 0, "disk": 0, "players": 0, "instances": 0 });
    for i in fleet
        .instances()
        .unwrap_or_default()
        .iter()
        .filter(|i| i.state == State::Running)
    {
        let Some(s) = fleet
            .with_registry(|r| r.latest_sample(&i.name))
            .ok()
            .flatten()
        else {
            continue;
        };
        for (key, value) in [
            ("cpuPct", s.cpu_pct),
            ("rss", s.rss),
            ("disk", s.disk),
            ("players", s.players),
        ] {
            sum[key] = json!(sum[key].as_i64().unwrap_or(0) + value.unwrap_or(0));
        }
        sum["instances"] = json!(sum["instances"].as_i64().unwrap_or(0) + 1);
    }
    let rest = latest.as_ref().map(|h| {
        json!({
            "cpuPct": h.cpu_pct.map(|c| (c - sum["cpuPct"].as_i64().unwrap_or(0)).max(0)),
            "memUsed": h.mem_used.map(|m| (m - sum["rss"].as_i64().unwrap_or(0)).max(0)),
        })
    });
    json!({
        "cpus": cpus(),
        "now": latest,
        "instances": sum,
        "rest": rest,
        "history": history,
        "spark": spark,
        "sparkSeconds": SPARK_BUCKET,
        "sampleSeconds": 10,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::FakeProbe;
    use crate::layout::Layout;
    use crate::master::{CreateRequest, FleetConfig};
    use crate::registry::Registry;
    use crate::systemd::FakeUnits;

    #[test]
    fn a_round_samples_instances_and_the_host() {
        let dir = crate::test_dir("usage");
        let layout = Layout::new(&dir);
        std::fs::create_dir_all(layout.bin()).unwrap();
        std::fs::write(layout.game_binary("0.0.1"), b"x").unwrap();
        let mut config = FleetConfig::new(layout.clone());
        config.ready_wait = Duration::ZERO;
        let fleet = Fleet::new(
            config,
            Registry::in_memory().unwrap(),
            Arc::new(FakeUnits::default()),
            Arc::new(std::sync::Mutex::new(FakeProbe::default())),
        );
        fleet
            .create(&CreateRequest {
                name: "alpha".into(),
                version: "0.0.1".into(),
                ..CreateRequest::default()
            })
            .unwrap();
        let mut sampler = Sampler::default();
        sampler.round(&fleet);
        sampler.round(&fleet);
        let samples = fleet.with_registry(|r| r.samples("alpha", 0)).unwrap();
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0].rss, Some(64 << 20));
        assert!(samples[0].disk.unwrap() > 0, "its files are counted");
        assert_eq!(samples[1].cpu_pct.map(|c| c >= 0), Some(true));
        let host = host_view(&fleet, true);
        assert_eq!(host["now"]["memTotal"], json!(16_i64 << 30));
        assert_eq!(host["instances"]["rss"], json!(64_i64 << 20));
        assert_eq!(host["instances"]["instances"], 1);
        assert!(host["rest"]["memUsed"].as_i64().unwrap() > 0);
        assert_eq!(host["history"].as_array().unwrap().len(), 2);
        let buckets = host["spark"].as_array().unwrap().len();
        assert!((1..=2).contains(&buckets), "{buckets} buckets");
        assert!(
            host_view(&fleet, false)["history"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}
