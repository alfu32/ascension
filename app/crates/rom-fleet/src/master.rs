// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! `rom-fleet master` (`docs/server-fleet.md` sections 2, 3, 8 and 10): the registry, the
//! instances' lifecycle through their managers' units, admission, the routes, and the move of
//! a running server into the fleet (`adopt`).

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::host::{Holder, Probe};
use crate::http::{self, Answer};
use crate::layout::{
    DEFAULT_CPU, DEFAULT_MEMORY, InstanceEnv, Layout, MANAGER_OFFSET, valid_name, valid_version,
};
use crate::registry::{Instance, Registry, State};
use crate::router::{Route, Routes, Table};
use crate::systemd::Units;
use crate::{FleetError, secret};

/// The fleet's settings.
#[derive(Clone, Debug)]
pub struct FleetConfig {
    /// The fleet's folder.
    pub layout: Layout,
    /// Instances at most (archived ones not counted).
    pub max_instances: usize,
    /// How long a create or start waits for the game to answer.
    pub ready_wait: Duration,
    /// The router's limits.
    pub limits: crate::router::Limits,
    /// `build-version.sh`.
    pub build_script: PathBuf,
    /// The game ports allocated (7401–7499).
    pub ports: (u16, u16),
}

impl FleetConfig {
    /// The defaults for a fleet at `root`: 20 instances, 30 s to come up.
    pub fn new(layout: Layout) -> Self {
        Self {
            build_script: layout.bin().join("build-version.sh"),
            layout,
            max_instances: 20,
            ready_wait: Duration::from_secs(30),
            limits: crate::router::Limits::default(),
            ports: crate::layout::PORTS,
        }
    }
}

/// What a new instance is made with.
#[derive(Clone, Debug, Default)]
pub struct CreateRequest {
    /// `[a-z0-9-]{1,24}`.
    pub name: String,
    /// Shown to players.
    pub title: String,
    /// A built version.
    pub version: String,
    /// The match's options (the admin page's keys).
    pub options: Option<Value>,
    /// Or a preset's name.
    pub preset: Option<String>,
    /// Bytes; 2 GB when `None`.
    pub memory_max: Option<u64>,
    /// Percent of one core; 100 when `None`.
    pub cpu_quota: Option<u32>,
    /// Listed at `/s/`.
    pub public: bool,
}

/// A new instance's secrets, shown once.
#[derive(Clone, Debug)]
pub struct Created {
    /// The instance page's password.
    pub password: String,
    /// The access token.
    pub token: String,
    /// Whether the game answered within the wait.
    pub ready: bool,
}

/// What the router and the console read of a running game, from its `/status`.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Live {
    /// `lobby`, `countdown`, `playing`, `stopped`.
    pub phase: String,
    /// People connected.
    pub players: u64,
    /// The match's tick.
    pub tick: u64,
    /// The game's version.
    pub version: String,
    /// A drop-in match (task 238): people take free seats at any moment.
    pub drop_in: bool,
    /// The seats free to take now.
    pub free_seats: u64,
    /// An open world (task 260): free slots hold nothing until someone takes one.
    pub open_world: bool,
    /// Players in the world now (neither dormant nor defeated).
    pub active_players: u64,
    /// How people without a key are admitted (task 263): `key`, `open` or `password`.
    pub admission: String,
}

/// The fleet.
pub struct Fleet {
    /// Its settings.
    pub config: FleetConfig,
    registry: Mutex<Registry>,
    units: Arc<dyn Units>,
    probe: Arc<dyn Probe>,
    routes: Routes,
    busy: Mutex<()>,
    live: Mutex<BTreeMap<String, Live>>,
    games: Mutex<BTreeMap<String, String>>,
    /// The registry file's modified time and length when the routes were last built.
    registry_seen: Mutex<Option<(std::time::SystemTime, u64)>>,
    /// The version builds.
    pub builds: crate::versions::Builds,
}

fn refused(text: impl Into<String>) -> FleetError {
    FleetError::Refused(text.into())
}

impl Fleet {
    /// The fleet with its registry, units and host probe; the routes from the registry.
    pub fn new(
        config: FleetConfig,
        registry: Registry,
        units: Arc<dyn Units>,
        probe: Arc<dyn Probe>,
    ) -> Arc<Self> {
        let fleet = Arc::new(Self {
            builds: crate::versions::Builds::new(
                config.build_script.clone(),
                config.layout.clone(),
            ),
            config,
            registry: Mutex::new(registry),
            units,
            probe,
            routes: Arc::new(RwLock::new(Table::default())),
            busy: Mutex::new(()),
            live: Mutex::new(BTreeMap::new()),
            games: Mutex::new(BTreeMap::new()),
            registry_seen: Mutex::new(None),
        });
        *fleet
            .registry_seen
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = fleet.registry_stamp();
        fleet.refresh_routes();
        fleet
    }

    /// The routes the router reads.
    pub fn routes(&self) -> &Routes {
        &self.routes
    }

    /// The units.
    pub fn units(&self) -> &Arc<dyn Units> {
        &self.units
    }

    /// The host probe.
    pub fn probe(&self) -> &Arc<dyn Probe> {
        &self.probe
    }

    /// Runs `f` with the registry.
    pub fn with_registry<T>(
        &self,
        f: impl FnOnce(&Registry) -> Result<T, FleetError>,
    ) -> Result<T, FleetError> {
        let registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
        f(&registry)
    }

    /// Every instance.
    pub fn instances(&self) -> Result<Vec<Instance>, FleetError> {
        self.with_registry(Registry::instances)
    }

    /// One instance, or not found.
    pub fn instance(&self, name: &str) -> Result<Instance, FleetError> {
        self.with_registry(|r| r.instance(name))?
            .ok_or_else(|| FleetError::NotFound(name.to_owned()))
    }

    fn layout(&self) -> &Layout {
        &self.config.layout
    }

    /// The game's live figures as last read.
    pub fn live(&self, name: &str) -> Option<Live> {
        self.live.lock().ok()?.get(name).cloned()
    }

    /// Keeps a game's live figures.
    pub fn set_live(&self, name: &str, live: Option<Live>) {
        if let Ok(mut map) = self.live.lock() {
            match live {
                Some(live) => {
                    map.insert(name.to_owned(), live);
                }
                None => {
                    map.remove(name);
                }
            }
        }
    }

    /// The state of an instance's game as its manager last told it (`running`, `stopped`,
    /// `crashed`, …); `None` while its manager is down or for an adopted server.
    pub fn game_state(&self, name: &str) -> Option<String> {
        self.games.lock().ok()?.get(name).cloned()
    }

    /// Keeps the state of an instance's game.
    pub fn set_game_state(&self, name: &str, state: Option<&str>) {
        if let Ok(mut map) = self.games.lock() {
            match state {
                Some(state) => {
                    map.insert(name.to_owned(), state.to_owned());
                }
                None => {
                    map.remove(name);
                }
            }
        }
    }

    /// Asks a running instance's manager for its game's state and keeps it.
    pub fn read_game_state(&self, i: &Instance, timeout: Duration) -> Option<String> {
        let state = (i.state == State::Running && !i.external)
            .then(|| self.manager_call(i, "GET", "state", None, timeout).ok())
            .flatten()
            .filter(|a| a.status == 200)
            .and_then(|a| a.json()["game"]["state"].as_str().map(str::to_owned));
        self.set_game_state(&i.name, state.as_deref());
        state
    }

    fn registry_stamp(&self) -> Option<(std::time::SystemTime, u64)> {
        let meta = std::fs::metadata(self.layout().registry()).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    }

    /// Builds the routes again when the registry file changed since they were last built:
    /// a change made outside this process (`rom-fleet adopt` beside a running master) reaches
    /// the router at its next request, without a restart. One `stat` per call.
    pub fn follow_registry(&self) {
        let now = self.registry_stamp();
        let changed = {
            let Ok(mut seen) = self.registry_seen.lock() else {
                return;
            };
            let changed = *seen != now;
            *seen = now;
            changed
        };
        if changed {
            self.refresh_routes();
        }
    }

    /// Builds the route table from the registry.
    pub fn refresh_routes(&self) {
        let Ok(instances) = self.instances() else {
            return;
        };
        let mut table = Table::default();
        for i in instances.iter().filter(|i| i.state != State::Archived) {
            let Some(port) = i.port else { continue };
            table.routes.insert(
                i.name.clone(),
                Route {
                    game: SocketAddr::from(([127, 0, 0, 1], port)),
                    manager: (!i.external)
                        .then(|| SocketAddr::from(([127, 0, 0, 1], port + MANAGER_OFFSET))),
                    strip: i.strip,
                    down: (i.state != State::Running).then(|| i.state.key().to_owned()),
                },
            );
            if i.is_default {
                table.default = Some(i.name.clone());
            }
        }
        if let Ok(mut routes) = self.routes.write() {
            *routes = table;
        }
    }

    /// Brings the registry's states in line with the units (a unit that failed or stopped on
    /// its own), then the routes.
    pub fn reconcile(&self) {
        let Ok(instances) = self.instances() else {
            return;
        };
        for i in instances
            .iter()
            .filter(|i| i.state != State::Archived && !i.external)
        {
            let active = self.units.status(&i.name).active;
            let state = match active.as_str() {
                "active" | "activating" | "reloading" => State::Running,
                "failed" => State::Failed,
                _ if i.state == State::Running => State::Stopped,
                _ => i.state,
            };
            if state != i.state {
                crate::log(&format!("{}: now {}", i.name, state.key()));
                let _ = self.with_registry(|r| r.set_state(&i.name, state));
            }
            // A version changed on the instance's own page.
            let env_version = InstanceEnv::read(&self.layout().env_file(&i.name))
                .ok()
                .and_then(|e| e.get("ASC_VERSION").map(str::to_owned));
            if let Some(v) = env_version.filter(|v| *v != i.version && valid_version(v)) {
                let mut changed = i.clone();
                changed.version = v;
                changed.state = state;
                let _ = self.with_registry(|r| r.update(&changed));
            }
        }
        self.refresh_routes();
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, ()>, FleetError> {
        self.busy
            .try_lock()
            .map_err(|_| refused("another fleet action is under way; try again in a moment"))
    }

    /// The game's `/status` address of an instance.
    fn status_target(i: &Instance) -> String {
        if i.strip {
            "/status".into()
        } else {
            format!("/s/{}/status", i.name)
        }
    }

    /// The game's `/status`, read once.
    pub fn game_status(&self, i: &Instance, timeout: Duration) -> Option<Value> {
        let port = i.port?;
        let answer = http::call(
            SocketAddr::from(([127, 0, 0, 1], port)),
            "GET",
            &Self::status_target(i),
            &[],
            None,
            timeout,
        )
        .ok()?;
        (answer.status == 200).then(|| answer.json())
    }

    fn wait_ready(&self, i: &Instance) -> bool {
        let until = Instant::now() + self.config.ready_wait;
        loop {
            if self.game_status(i, Duration::from_secs(2)).is_some() {
                return true;
            }
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// The other running instances, as memory holders.
    fn holders(&self, except: &str) -> Result<Vec<Holder>, FleetError> {
        Ok(self
            .instances()?
            .iter()
            .filter(|i| i.name != except && i.state == State::Running)
            .map(|i| Holder {
                memory_max: i.memory_max,
                memory_now: self.units.status(&i.name).memory.unwrap_or(0),
            })
            .collect())
    }

    fn admit(&self, name: &str, memory_max: u64) -> Result<(), FleetError> {
        let others = self.holders(name)?;
        crate::host::admit(&*self.probe, &self.layout().root, &others, memory_max).map_err(refused)
    }

    /// Refused when the host has its most instances (archived ones not counted).
    fn within_count(&self) -> Result<(), FleetError> {
        let count = self
            .instances()?
            .iter()
            .filter(|i| i.state != State::Archived)
            .count();
        if count >= self.config.max_instances {
            return Err(refused(format!(
                "at most {} instances on this host",
                self.config.max_instances
            )));
        }
        Ok(())
    }

    /// The options of a create: given ones, a preset's, or none (left to the instance's page).
    fn create_options(&self, request: &CreateRequest) -> Result<Option<Value>, FleetError> {
        if let Some(options) = request.options.clone().filter(|o| !o.is_null()) {
            return Ok(Some(options));
        }
        let Some(preset) = &request.preset else {
            return Ok(None);
        };
        self.presets()
            .into_iter()
            .find(|p| p.get("name").and_then(Value::as_str) == Some(preset))
            .and_then(|p| p.get("options").cloned())
            .map(Some)
            .ok_or_else(|| FleetError::Invalid(format!("no preset named {preset}")))
    }

    /// The shared presets (`presets.json`, the games' own file).
    pub fn presets(&self) -> Vec<Value> {
        std::fs::read_to_string(self.layout().presets())
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
    }

    /// Saves or deletes a preset; the options are checked as a create checks them.
    pub fn save_preset(
        &self,
        name: &str,
        options: Option<&Value>,
    ) -> Result<Vec<Value>, FleetError> {
        if name.trim().is_empty() || name.len() > 60 || name.chars().any(|c| c.is_control()) {
            return Err(FleetError::Invalid(
                "a preset needs a name of at most 60 characters".into(),
            ));
        }
        let mut items: Vec<Value> = self
            .presets()
            .into_iter()
            .filter(|p| p.get("name").and_then(Value::as_str) != Some(name))
            .collect();
        if let Some(options) = options {
            crate::options::match_args(options)?;
            if items.len() >= 40 {
                return Err(FleetError::Invalid("at most 40 presets".into()));
            }
            items.push(json!({ "name": name, "options": options, "saved": crate::utc_now() }));
            items.sort_by_key(|p| {
                p.get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_lowercase()
            });
        }
        let path = self.layout().presets();
        let tmp = path.with_extension("json.tmp");
        std::fs::write(
            &tmp,
            serde_json::to_string_pretty(&items).unwrap_or_default() + "\n",
        )?;
        std::fs::rename(&tmp, &path)?;
        Ok(items)
    }

    /// Makes an instance: checks, a port, its files and secrets, its unit, its route.
    pub fn create(&self, request: &CreateRequest) -> Result<Created, FleetError> {
        let _busy = self.lock()?;
        let name = request.name.as_str();
        if !valid_name(name) {
            return Err(FleetError::Invalid(
                "a name is 1 to 24 of a-z, 0-9 and -".into(),
            ));
        }
        if !valid_version(&request.version) {
            return Err(FleetError::Invalid("version must look like 0.166.0".into()));
        }
        if !self.layout().game_binary(&request.version).is_file() {
            return Err(refused(format!("version {} is not built", request.version)));
        }
        if request.title.chars().count() > 80 || request.title.chars().any(|c| c.is_control()) {
            return Err(FleetError::Invalid(
                "a title has at most 80 characters".into(),
            ));
        }
        let memory_max = request.memory_max.unwrap_or(DEFAULT_MEMORY);
        let cpu_quota = request.cpu_quota.unwrap_or(DEFAULT_CPU);
        if !(256 << 20..=64 << 30).contains(&memory_max) {
            return Err(FleetError::Invalid(
                "memory_max must be from 256 MiB to 64 GiB".into(),
            ));
        }
        if !(10..=800).contains(&cpu_quota) {
            return Err(FleetError::Invalid(
                "cpu_quota must be from 10 to 800 %".into(),
            ));
        }
        if self.with_registry(|r| r.instance(name))?.is_some() {
            return Err(refused(format!(
                "the name {name} is taken (an archived instance keeps its name until purged)"
            )));
        }
        self.within_count()?;
        let args = match self.create_options(request)? {
            Some(options) => Some(crate::options::match_args(&options)?),
            None => None,
        };
        self.admit(name, memory_max)?;
        let port = self
            .with_registry(|r| r.free_port_in(self.config.ports))?
            .ok_or_else(|| refused("no free game port"))?;
        if self.layout().instance(name).exists() {
            return Err(refused(format!("a folder for {name} is in the way")));
        }
        let mut env = InstanceEnv::default();
        env.set("ASC_VERSION", &request.version)?;
        env.set("ASC_PORT", &port.to_string())?;
        env.set("ASC_MEMORY_MAX", &memory_max.to_string())?;
        env.set("ASC_CPU_QUOTA", &format!("{cpu_quota}%"))?;
        env.set("ASC_GAME", "on")?;
        if let Some(args) = &args {
            env.set("ASC_MATCH_ARGS", &args.args.join(" "))?;
            if !args.curfew.is_empty() {
                env.set("ASC_CURFEW", &args.curfew)?;
            }
        }
        let password = secret::new_token()?;
        let token = secret::new_token()?;
        std::fs::create_dir_all(self.layout().instance(name))?;
        env.write(&self.layout().env_file(name))?;
        secret::write_secret(&self.layout().admin_secret(name), &password)?;
        secret::write_secret(&self.layout().admin_token(name), &token)?;
        secret::write_secret(&self.layout().manager_key(name), &secret::new_token()?)?;
        let now = crate::utc_now();
        let instance = Instance {
            name: name.to_owned(),
            port: Some(port),
            version: request.version.clone(),
            state: State::Running,
            memory_max,
            cpu_quota,
            public: request.public,
            title: request.title.clone(),
            token_hash: secret::digest_hex(&token),
            is_default: false,
            external: false,
            strip: false,
            archived_as: None,
            created: now.clone(),
            updated: now,
        };
        self.with_registry(|r| r.insert(&instance))?;
        let started = self
            .units
            .set_limits(name, memory_max, cpu_quota)
            .and_then(|()| self.units.enable_now(name));
        if let Err(e) = started {
            let _ = self.with_registry(|r| r.set_state(name, State::Failed));
            self.refresh_routes();
            return Err(e);
        }
        self.refresh_routes();
        let ready = self.wait_ready(&instance);
        crate::log(&format!(
            "{name}: created on port {port}, version {}",
            request.version
        ));
        Ok(Created {
            password,
            token,
            ready,
        })
    }

    /// Starts an instance's manager (and so its game). An adopted instance moves in: once its
    /// own service is stopped, the fleet's manager runs it on the same folder and port.
    pub fn start(&self, name: &str) -> Result<bool, FleetError> {
        let _busy = self.lock()?;
        let mut i = self.instance(name)?;
        match i.state {
            State::Archived => return Err(refused("archived: restore it first")),
            State::Running if !i.external => return Err(refused("already running")),
            _ => {}
        }
        if i.external {
            if self.game_status(&i, Duration::from_secs(2)).is_some() {
                return Err(refused(
                    "its own service still runs: stop that service first (systemctl --user \
                     disable --now ascension.service), then start it here to move it in",
                ));
            }
            i.external = false;
            i.strip = false;
        }
        self.admit(name, i.memory_max)?;
        self.units.set_limits(name, i.memory_max, i.cpu_quota)?;
        self.units.enable_now(name)?;
        i.state = State::Running;
        self.with_registry(|r| r.update(&i))?;
        self.refresh_routes();
        Ok(self.wait_ready(&i))
    }

    fn managed(&self, name: &str) -> Result<Instance, FleetError> {
        let i = self.instance(name)?;
        if i.external {
            return Err(refused(
                "adopted: it still runs under its own service. Stop that service, then start \
                 it here to move it in",
            ));
        }
        if i.state == State::Archived {
            return Err(refused("archived: restore it first"));
        }
        Ok(i)
    }

    /// Stops an instance's manager and game (the game saves). The route answers 503.
    pub fn stop(&self, name: &str) -> Result<(), FleetError> {
        let _busy = self.lock()?;
        self.managed(name)?;
        self.units.stop(name)?;
        self.with_registry(|r| r.set_state(name, State::Stopped))?;
        self.refresh_routes();
        Ok(())
    }

    /// Restarts an instance's manager and game.
    pub fn restart(&self, name: &str) -> Result<bool, FleetError> {
        let _busy = self.lock()?;
        let i = self.managed(name)?;
        if i.state != State::Running {
            self.admit(name, i.memory_max)?;
        }
        self.units.restart(name)?;
        self.with_registry(|r| r.set_state(name, State::Running))?;
        self.refresh_routes();
        Ok(self.wait_ready(&i))
    }

    /// Calls the instance's manager with its key.
    pub fn manager_call(
        &self,
        i: &Instance,
        method: &str,
        route: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Answer, FleetError> {
        self.page_call(i, method, &format!("manager/{route}"), body, timeout)
    }

    /// Calls the instance's page API (`/s/<name>/admin/api/<route>`) with the manager's key:
    /// the manager's own routes, or the game's, passed on with its token.
    pub fn page_call(
        &self,
        i: &Instance,
        method: &str,
        route: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Answer, FleetError> {
        let port = i
            .manager_port()
            .ok_or_else(|| refused("the instance has no manager"))?;
        let key = secret::read_secret(&self.layout().manager_key(&i.name))
            .ok_or_else(|| refused("the manager's key cannot be read"))?;
        let auth = format!("Bearer {key}");
        let body = body.map(|b| serde_json::to_vec(b).unwrap_or_default());
        http::call(
            SocketAddr::from(([127, 0, 0, 1], port)),
            method,
            &format!("/s/{}/admin/api/{route}", i.name),
            &[("Authorization", &auth)],
            body.as_deref(),
            timeout,
        )
        .map_err(|_| refused("the instance's manager is not answering"))
    }

    /// Asks the manager to start or stop its game.
    pub fn game_action(&self, name: &str, action: &str) -> Result<Value, FleetError> {
        let i = self.managed(name)?;
        if i.state != State::Running {
            return Err(refused(
                "its manager is not running: start the instance first",
            ));
        }
        let answer = self.manager_call(
            &i,
            "POST",
            &format!("game/{action}"),
            Some(&json!({})),
            Duration::from_secs(120),
        )?;
        let body = answer.json();
        if answer.status != 200 {
            return Err(refused(
                body.get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("the manager refused")
                    .to_owned(),
            ));
        }
        self.set_game_state(name, body["game"]["state"].as_str());
        Ok(body)
    }

    /// The match options' choices (map styles, ages, factions, computer players) as the rules
    /// of a running game give them, for the console's create form: from an instance on
    /// `version` when one runs, else from any running instance. Refused when none runs.
    pub fn choices(&self, version: Option<&str>) -> Result<Value, FleetError> {
        let mut running: Vec<Instance> = self
            .instances()?
            .into_iter()
            .filter(|i| i.state == State::Running && !i.external)
            .collect();
        running.sort_by_key(|i| Some(i.version.as_str()) != version);
        for i in &running {
            let Ok(answer) =
                self.page_call(i, "GET", "match/options", None, Duration::from_secs(5))
            else {
                continue;
            };
            if answer.status != 200 {
                continue;
            }
            let body = answer.json();
            if body.get("choices").is_some_and(Value::is_object) {
                return Ok(json!({
                    "from": i.name,
                    "version": i.version,
                    "choices": body["choices"],
                    "defaults": body.get("current").cloned().unwrap_or(Value::Null),
                }));
            }
        }
        Err(refused(
            "no running game to read the rules' choices from: start an instance, or create \
             this one with a preset or with its options left to its own page",
        ))
    }

    /// A new version: a running instance's manager does it (and refuses during a match unless
    /// forced, and falls back when the match does not load); a stopped one just changes it.
    pub fn upgrade(&self, name: &str, version: &str, force: bool) -> Result<(), FleetError> {
        let _busy = self.lock()?;
        let mut i = self.managed(name)?;
        if !valid_version(version) {
            return Err(FleetError::Invalid("version must look like 0.166.0".into()));
        }
        if !self.layout().game_binary(version).is_file() {
            return Err(refused(format!("version {version} is not built")));
        }
        if i.version == version {
            return Err(refused(format!("already on {version}")));
        }
        if i.state == State::Running {
            let answer = self.manager_call(
                &i,
                "POST",
                "upgrade",
                Some(&json!({ "version": version, "force": force })),
                Duration::from_secs(400),
            )?;
            if answer.status != 200 {
                return Err(refused(
                    answer
                        .json()
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("the manager refused the upgrade")
                        .to_owned(),
                ));
            }
        } else {
            let path = self.layout().env_file(name);
            let mut env = InstanceEnv::read(&path)?;
            env.set("ASC_VERSION", version)?;
            env.write(&path)?;
        }
        i.version = version.to_owned();
        self.with_registry(|r| r.update(&i))?;
        Ok(())
    }

    /// Stops and disables an instance and moves its folder (with its state) under
    /// `archive/<name>-<UTC date>/`; the port is freed, the route dropped, the name kept.
    pub fn archive(&self, name: &str) -> Result<(), FleetError> {
        let _busy = self.lock()?;
        let mut i = self.managed(name)?;
        self.units.disable_now(name)?;
        let folder = format!("{name}-{}", crate::utc_stamp(crate::unix_now()));
        std::fs::create_dir_all(self.layout().archive())?;
        std::fs::rename(
            self.layout().instance(name),
            self.layout().archive().join(&folder),
        )?;
        i.state = State::Archived;
        i.port = None;
        i.is_default = false;
        i.archived_as = Some(folder);
        self.with_registry(|r| r.update(&i))?;
        self.set_live(name, None);
        self.refresh_routes();
        Ok(())
    }

    /// Brings an archived instance back under its name, on a free port, and starts it.
    pub fn restore(&self, name: &str) -> Result<bool, FleetError> {
        let _busy = self.lock()?;
        let mut i = self.instance(name)?;
        let Some(folder) = i.archived_as.clone().filter(|_| i.state == State::Archived) else {
            return Err(refused("not archived"));
        };
        if self.layout().instance(name).exists() {
            return Err(refused(format!("a folder for {name} is in the way")));
        }
        self.within_count()?;
        self.admit(name, i.memory_max)?;
        let port = self
            .with_registry(|r| r.free_port_in(self.config.ports))?
            .ok_or_else(|| refused("no free game port"))?;
        std::fs::create_dir_all(self.layout().root.join("instances"))?;
        std::fs::rename(
            self.layout().archive().join(&folder),
            self.layout().instance(name),
        )?;
        let path = self.layout().env_file(name);
        let mut env = InstanceEnv::read(&path)?;
        env.set("ASC_PORT", &port.to_string())?;
        env.write(&path)?;
        i.port = Some(port);
        i.state = State::Running;
        i.archived_as = None;
        self.with_registry(|r| r.update(&i))?;
        self.units.set_limits(name, i.memory_max, i.cpu_quota)?;
        self.units.enable_now(name)?;
        self.refresh_routes();
        Ok(self.wait_ready(&i))
    }

    /// Deletes an archived instance's files and record; `confirm` must repeat its name.
    pub fn purge(&self, name: &str, confirm: &str) -> Result<(), FleetError> {
        let _busy = self.lock()?;
        let i = self.instance(name)?;
        let Some(folder) = i.archived_as.clone().filter(|_| i.state == State::Archived) else {
            return Err(refused("only an archived instance can be purged"));
        };
        if confirm != name {
            return Err(FleetError::Invalid(
                "confirm the purge by giving the instance's name".into(),
            ));
        }
        let path = self.layout().archive().join(folder);
        if path.exists() {
            std::fs::remove_dir_all(path)?;
        }
        self.with_registry(|r| r.remove(name))?;
        Ok(())
    }

    /// A new access token (the game reads it again; nothing restarts); returned once.
    pub fn rotate_token(&self, name: &str) -> Result<String, FleetError> {
        let mut i = self.instance(name)?;
        if i.state == State::Archived {
            return Err(refused("archived: restore it first"));
        }
        let token = secret::new_token()?;
        secret::write_secret(&self.layout().admin_token(name), &token)?;
        i.token_hash = secret::digest_hex(&token);
        self.with_registry(|r| r.update(&i))?;
        Ok(token)
    }

    /// A new password for the instance's page (read at its next sign-in); returned once.
    pub fn rotate_password(&self, name: &str) -> Result<String, FleetError> {
        let i = self.instance(name)?;
        if i.state == State::Archived {
            return Err(refused("archived: restore it first"));
        }
        let password = secret::new_token()?;
        secret::write_secret(&self.layout().admin_secret(name), &password)?;
        Ok(password)
    }

    /// A one-time admin link for the instance's page, valid 60 s.
    pub fn ticket(&self, name: &str) -> Result<String, FleetError> {
        let i = self.managed(name)?;
        let key = secret::read_secret(&self.layout().manager_key(&i.name))
            .ok_or_else(|| refused("the manager's key cannot be read"))?;
        let ticket = secret::new_ticket(&key, name, crate::unix_now())?;
        Ok(format!("/s/{name}/admin/login/ticket?t={ticket}"))
    }

    /// Makes an instance the default one (answering `/ws` and `/status`), or clears it.
    pub fn set_default(&self, name: &str, on: bool) -> Result<(), FleetError> {
        let i = self.instance(name)?;
        if on && i.state == State::Archived {
            return Err(refused("archived: restore it first"));
        }
        self.with_registry(|r| {
            if on {
                r.set_default(Some(name))
            } else if i.is_default {
                r.set_default(None)
            } else {
                Ok(())
            }
        })?;
        self.refresh_routes();
        Ok(())
    }

    /// Changes the title and the public flag.
    pub fn set_listing(
        &self,
        name: &str,
        title: Option<&str>,
        public: Option<bool>,
    ) -> Result<(), FleetError> {
        let mut i = self.instance(name)?;
        if let Some(title) = title {
            if title.chars().count() > 80 || title.chars().any(|c| c.is_control()) {
                return Err(FleetError::Invalid(
                    "a title has at most 80 characters".into(),
                ));
            }
            i.title = title.to_owned();
        }
        if let Some(public) = public {
            i.public = public;
        }
        self.with_registry(|r| r.update(&i))
    }

    /// The last lines of an instance's journal, with folders and keys masked.
    pub fn journal(&self, name: &str, lines: usize) -> Result<Vec<String>, FleetError> {
        self.instance(name)?;
        let folders = vec![
            (self.layout().root.display().to_string(), "<fleet>"),
            (std::env::var("HOME").unwrap_or_default(), "<home>"),
        ];
        Ok(self
            .units
            .journal(name, lines.clamp(1, 2000))
            .iter()
            .map(|l| http::mask_line(l, &folders))
            .collect())
    }

    /// Registers a server that already runs (today's `main`) without copying anything: its
    /// state folder stays where it is, its port is kept, and it becomes the default instance.
    /// Until it moves in (its own service stopped, then "start" here) the router reaches its
    /// game directly. Returns the instance page's new password, shown once.
    pub fn adopt(
        &self,
        name: &str,
        state_dir: &Path,
        port: u16,
        version: &str,
        path_kept: bool,
        title: &str,
    ) -> Result<String, FleetError> {
        let _busy = self.lock()?;
        if !valid_name(name) {
            return Err(FleetError::Invalid(
                "a name is 1 to 24 of a-z, 0-9 and -".into(),
            ));
        }
        if !valid_version(version) {
            return Err(FleetError::Invalid("version must look like 0.166.0".into()));
        }
        if !(1024..=65535 - MANAGER_OFFSET).contains(&port) {
            return Err(FleetError::Invalid("not a port the fleet can use".into()));
        }
        if self.with_registry(|r| r.instance(name))?.is_some() {
            return Err(refused(format!("the name {name} is taken")));
        }
        if self
            .instances()?
            .iter()
            .any(|i| i.port == Some(port) || i.manager_port() == Some(port + MANAGER_OFFSET))
        {
            return Err(refused(format!("port {port} is used by another instance")));
        }
        let state_dir = std::fs::canonicalize(state_dir)
            .map_err(|_| FleetError::Invalid("the state folder cannot be found".into()))?;
        if !state_dir.is_dir() {
            return Err(FleetError::Invalid(
                "the state folder is not a folder".into(),
            ));
        }
        let now = crate::utc_now();
        let mut instance = Instance {
            name: name.to_owned(),
            port: Some(port),
            version: version.to_owned(),
            state: State::Running,
            memory_max: DEFAULT_MEMORY,
            cpu_quota: DEFAULT_CPU,
            public: false,
            title: title.to_owned(),
            token_hash: String::new(),
            is_default: false,
            external: true,
            strip: !path_kept,
            archived_as: None,
            created: now.clone(),
            updated: now,
        };
        if self
            .game_status(&instance, Duration::from_secs(5))
            .is_none()
        {
            return Err(refused(format!("no game server answers on port {port}")));
        }
        let mut env = InstanceEnv::default();
        env.set("ASC_VERSION", version)?;
        env.set("ASC_PORT", &port.to_string())?;
        env.set("ASC_STATE_DIR", &state_dir.display().to_string())?;
        env.set("ASC_MEMORY_MAX", &DEFAULT_MEMORY.to_string())?;
        env.set("ASC_CPU_QUOTA", &format!("{DEFAULT_CPU}%"))?;
        env.set("ASC_GAME", "on")?;
        let password = secret::new_token()?;
        let token = secret::new_token()?;
        std::fs::create_dir_all(self.layout().instance(name))?;
        env.write(&self.layout().env_file(name))?;
        secret::write_secret(&self.layout().admin_secret(name), &password)?;
        secret::write_secret(&self.layout().admin_token(name), &token)?;
        secret::write_secret(&self.layout().manager_key(name), &secret::new_token()?)?;
        instance.token_hash = secret::digest_hex(&token);
        self.with_registry(|r| {
            r.insert(&instance)?;
            r.set_default(Some(name))
        })?;
        self.refresh_routes();
        crate::log(&format!(
            "{name}: adopted on port {port}, the default instance"
        ));
        Ok(password)
    }
}
