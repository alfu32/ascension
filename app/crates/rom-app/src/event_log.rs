// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The event log (task 198): `--event-log <file>` writes the notable moments of one player's
//! match, a JSON line each with the wall time and the game time, for the edit of a gameplay
//! movie to cut by. It only reads the world (no simulation change): the match start, an age
//! reached, a city founded, a battle (the first blow between two players after a quiet spell),
//! a lift-off or a landing, the first aircraft and the first spacecraft, a curfew starting or
//! ending.
//!
//! Once a game second it also writes an `activity` line, what the shown player's view did in
//! that second: hits dealt and taken (from the alerts), orders given (by the autopilot), whether
//! the camera moved (the view's level, system or planet changed) and whether a construction, a
//! training or a research is under way. The edit uses them to cut only in a lull.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rom_rules::EntityClass;
use rom_sim::{AlertKind, EntityId, PlayerId, World};

use crate::sim_thread::TICKS_PER_SECOND;

/// Ticks of calm after which a blow starts a new battle: one game minute.
pub const QUIET_TICKS: u64 = 60 * TICKS_PER_SECOND as u64;
/// The world is looked at for the slower events every this many ticks: one game second.
const LOOK_EVERY: u64 = TICKS_PER_SECOND as u64;

/// Writes one player's events.
#[derive(Debug)]
pub struct EventLog {
    file: std::fs::File,
    me: PlayerId,
    started: bool,
    age: Option<i64>,
    cities: usize,
    last_blow: Option<u64>,
    seen_alert: u64,
    airborne: BTreeSet<EntityId>,
    aircraft: bool,
    spacecraft: bool,
    curfew: bool,
    looked: u64,
    dealt: u32,
    taken: u32,
    orders: u32,
    view: String,
    moved: bool,
    camera_moved: bool,
    narrator: Option<crate::narration::Narrator>,
    low: BTreeSet<rom_rules::DefId>,
    sites: BTreeSet<EntityId>,
    units: BTreeMap<rom_rules::DefId, u32>,
    techs: BTreeSet<rom_rules::DefId>,
    marks: BTreeMap<rom_rules::DefId, i64>,
    people: u32,
    enemy_seen: bool,
    space: crate::space_watch::SpaceWatch,
    news: Vec<crate::space_watch::Moment>,
}

impl EventLog {
    /// Opens (and empties) `path` for `me`'s events.
    pub fn open(path: &Path, me: PlayerId) -> Result<Self, String> {
        let file = std::fs::File::create(path)
            .map_err(|e| format!("event log {}: {e}", path.display()))?;
        Ok(Self {
            file,
            me,
            started: false,
            age: None,
            cities: 0,
            last_blow: None,
            seen_alert: 0,
            airborne: BTreeSet::new(),
            aircraft: false,
            spacecraft: false,
            curfew: false,
            looked: 0,
            dealt: 0,
            taken: 0,
            orders: 0,
            view: String::new(),
            moved: false,
            camera_moved: false,
            narrator: None,
            low: BTreeSet::new(),
            sites: BTreeSet::new(),
            units: BTreeMap::new(),
            techs: BTreeSet::new(),
            marks: BTreeMap::new(),
            people: 0,
            enemy_seen: false,
            space: crate::space_watch::SpaceWatch::default(),
            news: Vec::new(),
        })
    }

    fn write(&mut self, world: &World, kind: &str, detail: &str) {
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        let line = serde_json::json!({
            "wall": wall,
            "tick": world.tick(),
            "game_seconds": world.tick() / TICKS_PER_SECOND as u64,
            "player": self.me.0,
            "kind": kind,
            "detail": detail,
        });
        let _ = writeln!(self.file, "{line}");
        let _ = self.file.flush();
        if let Some(narrator) = self.narrator.as_mut() {
            narrator.event(world, kind, detail);
        }
    }

    /// Adds the narrator, who writes `path` (the lines about this player).
    pub fn narrate(&mut self, path: &Path, seed: u64) -> Result<(), String> {
        self.narrator = Some(crate::narration::Narrator::open(path, self.me, seed)?);
        Ok(())
    }

    /// Logs a zoom of the camera director: `zoom` for a start or an end, `zoom_at` for the
    /// distance now (every two seconds), so the log shows every move and hold.
    pub fn zoom_event(&mut self, world: &World, kind: &str, detail: &str) {
        self.camera_moved |= kind == "zoom";
        self.write(world, kind, detail);
    }

    /// The camera director moves to `subject`: logged as an event and a camera move of this
    /// second, and said by the narrator as the camera goes.
    pub fn shot(
        &mut self,
        world: &World,
        mood: crate::narration::Mood,
        text: String,
        subject: &str,
    ) {
        self.camera_moved = true;
        if let Some(narrator) = self.narrator.as_mut() {
            narrator.shot(world, mood, text, subject);
        }
    }

    /// One shot of the camera director, as a `camera` event: `start size=… move=… secs=…
    /// subject=…` when it begins and `end …` (with its real length) when it is over, so a shot
    /// list can be printed from the log (task 240).
    pub fn camera_event(&mut self, world: &World, detail: &str) {
        self.camera_moved = true;
        self.write(world, "camera", detail);
    }

    /// The moments of the space ages and ascended play written since the last call, with where
    /// they happen, for the camera director.
    pub fn take_news(&mut self) -> Vec<crate::space_watch::Moment> {
        std::mem::take(&mut self.news)
    }

    /// Counts the orders the player's autopilot gave, and has them narrated.
    pub fn note_orders(&mut self, world: &World, given: &[rom_sim::Command]) {
        self.orders += given.len() as u32;
        for command in given.iter().filter(|c| c.kind == rom_sim::GO_THROUGH) {
            let pos = world.entity(command.executor).map(|e| e.pos);
            self.moment(world, ("stellarator", "travelled".into(), pos));
        }
        if let Some(narrator) = self.narrator.as_mut() {
            narrator.commands(world, given);
        }
    }

    /// Looks at the world after a loop turn and writes what happened since the last look.
    /// `view` words the camera's view (level, system and planet); `moved` is when it changes.
    pub fn observe(&mut self, world: &World, view: impl FnOnce() -> String) {
        let tick = world.tick();
        if let Some(narrator) = self.narrator.as_mut() {
            narrator.flush(world);
        }
        if !self.started {
            self.started = true;
            self.write(world, "start", "match start");
        }
        // Battles: a blow on this player after a quiet spell (the alerts name the attacker).
        let mut newest = self.seen_alert;
        let mut battles = Vec::new();
        for alert in world.alerts() {
            if alert.tick <= self.seen_alert {
                continue;
            }
            newest = newest.max(alert.tick);
            if let AlertKind::Attack { attacker, .. } = &alert.kind
                && *attacker == self.me
            {
                self.dealt += 1;
            }
            if alert.player != self.me {
                continue;
            }
            if matches!(alert.kind, AlertKind::Attack { .. }) {
                self.taken += 1;
            }
            if let AlertKind::Attack { attacker, .. } = &alert.kind
                && attacker.0 != 0
                && self
                    .last_blow
                    .is_none_or(|last| alert.tick.saturating_sub(last) >= QUIET_TICKS)
            {
                battles.push(format!(
                    "player {} strikes player {}",
                    attacker.0, self.me.0
                ));
            }
            if matches!(alert.kind, AlertKind::Attack { .. }) {
                self.last_blow = Some(alert.tick);
            }
        }
        self.seen_alert = newest;
        for detail in battles {
            self.write(world, "battle", &detail);
        }
        if tick < self.looked + LOOK_EVERY && self.age.is_some() {
            return;
        }
        self.looked = tick;
        let now = view();
        self.moved = !self.view.is_empty() && now != self.view;
        self.view = now;
        self.look(world);
        self.activity(world);
        if tick.saturating_sub(self.last_blow.unwrap_or(tick)) >= 45 * TICKS_PER_SECOND as u64
            && let Some(narrator) = self.narrator.as_mut()
        {
            narrator.calm(world);
        }
    }

    /// The activity line of the second that ended.
    fn activity(&mut self, world: &World) {
        let busy = world.entities().any(|e| {
            e.owner == self.me
                && (e.build_progress.is_some()
                    || world.rules().entity_types.get(&e.type_id).is_some_and(|t| {
                        t.class == rom_rules::EntityClass::Building
                            && e.orders()
                                .front()
                                .is_some_and(|o| o.status == rom_sim::OrderStatus::Active)
                    }))
        });
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        let line = serde_json::json!({
            "wall": wall,
            "tick": world.tick(),
            "game_seconds": world.tick() / TICKS_PER_SECOND as u64,
            "player": self.me.0,
            "kind": "activity",
            "dealt": self.dealt,
            "taken": self.taken,
            "orders": self.orders,
            "moved": self.moved || self.camera_moved,
            "busy": busy,
        });
        let _ = writeln!(self.file, "{line}");
        let _ = self.file.flush();
        (self.dealt, self.taken, self.orders) = (0, 0, 0);
        self.camera_moved = false;
    }

    /// What the player's state gives to say: a building finished, a batch of units, research
    /// done, a stock milestone, the people growing, an enemy in sight. Quiet during the first
    /// minute, when everything is new.
    fn progress(&mut self, world: &World) {
        let rules = world.rules();
        let started = world.tick() >= 1_200;
        let mut sites = BTreeSet::new();
        let mut units: BTreeMap<rom_rules::DefId, u32> = BTreeMap::new();
        let mut finished = None;
        let mut near = Vec::new();
        for e in world.entities().filter(|e| e.owner == self.me) {
            let Some(kind) = rules.entity_types.get(&e.type_id) else {
                continue;
            };
            if e.build_progress.is_some() {
                sites.insert(e.id);
            } else if self.sites.contains(&e.id) {
                finished = Some(e.type_id);
            }
            if kind.class == EntityClass::Unit {
                *units.entry(e.type_id).or_default() += 1;
                if !kind.weapons.is_empty() || kind.builder.is_none() {
                    near.push(e.pos);
                }
            }
        }
        if started && let Some(id) = finished {
            self.write(world, "built", &rules.def(id).name.clone());
        }
        self.sites = sites;
        if started
            && let Some((&id, &now)) = units
                .iter()
                .find(|(id, now)| **now >= self.units.get(id).copied().unwrap_or(0) + 2)
        {
            let more = now - self.units.get(&id).copied().unwrap_or(0);
            self.write(world, "batch", &format!("{more} {}", rules.def(id).name));
        }
        self.units = units;
        if let Some(player) = world.players().find(|p| p.id == self.me) {
            let learned: Vec<_> = player
                .techs
                .keys()
                .copied()
                .filter(|t| !self.techs.contains(t))
                .collect();
            if started && let Some(&tech) = learned.first() {
                self.write(world, "researched", &rules.def(tech).name.clone());
            }
            self.techs.extend(learned);
            for (&resource, &amount) in &player.resources {
                if !rules.resources.contains_key(&resource) {
                    continue;
                }
                let mark = self.marks.entry(resource).or_insert(0);
                let step = [500, 1_000, 2_500, 5_000, 10_000]
                    .into_iter()
                    .rev()
                    .find(|m| amount >= *m)
                    .unwrap_or(0);
                if started && step > *mark {
                    let detail = format!("{step} {}", rules.def(resource).name);
                    *mark = step;
                    self.write(world, "stock", &detail);
                } else if step > *mark {
                    *mark = step;
                }
            }
        }
        let people = world
            .entities()
            .filter(|e| {
                e.owner == self.me
                    && rules
                        .entity_types
                        .get(&e.type_id)
                        .is_some_and(|t| t.class == EntityClass::Unit)
            })
            .count() as u32;
        if started && people / 20 > self.people / 20 {
            self.write(world, "people", &people.to_string());
        }
        self.people = people;
        // An enemy near my units or cities: the first sight of one.
        if started && !self.enemy_seen && !near.is_empty() {
            let me = self.me;
            let sighted = world.entities().any(|e| {
                e.owner != me
                    && e.owner.0 != 0
                    && near.iter().any(|p| {
                        p.body == e.pos.body
                            && p.face == e.pos.face
                            && (p.x - e.pos.x).abs() < 24_000
                            && (p.y - e.pos.y).abs() < 24_000
                    })
            });
            if sighted {
                self.enemy_seen = true;
                self.write(world, "enemy", "an enemy in sight");
            }
        }
    }

    /// Writes one moment of the space ages and keeps it for the camera director.
    fn moment(&mut self, world: &World, moment: crate::space_watch::Moment) {
        self.write(world, moment.0, &moment.1);
        self.news.push(moment);
        if self.news.len() > 64 {
            self.news.remove(0);
        }
    }

    fn look(&mut self, world: &World) {
        let rules = world.rules();
        for moment in self.space.look(world, self.me) {
            self.moment(world, moment);
        }
        if let Some(player) = world.players().find(|p| p.id == self.me)
            && let Some(age) = rules.ages.get(&player.age)
        {
            let was = self.age.replace(age.ordinal);
            if was.is_some_and(|was| was != age.ordinal) {
                let detail = format!("age {}: {}", age.ordinal + 1, rules.def(player.age).name);
                self.write(world, "age", &detail);
            }
        }
        self.progress(world);
        // A base resource that has run low (after the first minute).
        if let Some(player) = world.players().find(|p| p.id == self.me) {
            for (&resource, &amount) in &player.resources {
                if !rules.resources.contains_key(&resource) || world.tick() < 1_200 {
                    continue;
                }
                if amount < 40 {
                    if self.low.insert(resource) {
                        self.write(world, "low", &rules.def(resource).name.clone());
                    }
                } else if amount > 120 {
                    self.low.remove(&resource);
                }
            }
        }
        let mut cities = 0;
        let mut airborne = BTreeSet::new();
        let (mut aircraft, mut spacecraft) = (false, false);
        for entity in world.entities().filter(|e| e.owner == self.me) {
            let Some(kind) = rules.entity_types.get(&entity.type_id) else {
                continue;
            };
            if kind.territory.as_ref().is_some_and(|t| t.is_city) {
                cities += 1;
            }
            if world.airborne(entity.id) {
                airborne.insert(entity.id);
            }
            aircraft |= world.is_aircraft_type(entity.type_id);
            spacecraft |= world.is_spacecraft_type(entity.type_id);
        }
        if self.cities != 0 && cities > self.cities {
            self.write(world, "city", &format!("city {cities} founded"));
        }
        self.cities = cities;
        let lifted = airborne.difference(&self.airborne).count();
        let landed = self.airborne.difference(&airborne).count();
        self.airborne = airborne;
        if lifted > 0 {
            self.write(world, "liftoff", &format!("{lifted} lifted off"));
        }
        if landed > 0 {
            self.write(world, "landing", &format!("{landed} landed"));
        }
        if aircraft && !self.aircraft {
            self.aircraft = true;
            self.write(world, "aircraft", "first aircraft");
        }
        if spacecraft && !self.spacecraft {
            self.spacecraft = true;
            self.write(world, "spacecraft", "first spacecraft");
        }
        let curfew = world.curfew();
        if curfew != self.curfew {
            self.curfew = curfew;
            let (kind, detail) = if curfew {
                ("curfew", "curfew starts")
            } else {
                ("curfew", "curfew ends")
            };
            self.write(world, kind, detail);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A played match writes its start and some events as JSON lines.
    #[test]
    fn a_match_writes_its_events() {
        let (_, mut game) = crate::match_setup::universe_game_for_tests();
        let path = std::env::temp_dir().join(format!("rom-event-log-{}.jsonl", std::process::id()));
        let mut log = EventLog::open(&path, crate::selection::PLAYER).unwrap();
        let rules = std::sync::Arc::clone(game.world.rules());
        let spec = crate::computer::Spec::parse("balanced:easiest").unwrap();
        let mut pilot =
            crate::autopilot::Autopilot::new(&rules, crate::selection::PLAYER, &spec, 5).unwrap();
        for _ in 0..6_000 {
            let given = pilot.turn(&mut crate::selection::OrderSink::Lead(&mut game.world));
            log.note_orders(&game.world, &given);
            game.world.step();
            log.observe(&game.world, String::new);
        }
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let kinds: Vec<String> = text
            .lines()
            .map(|l| {
                let v: serde_json::Value = serde_json::from_str(l).unwrap();
                assert!(v["wall"].as_f64().unwrap() > 1.0e9);
                v["kind"].as_str().unwrap().to_owned()
            })
            .collect();
        assert_eq!(kinds[0], "start");
        assert!(kinds.len() > 1, "{kinds:?}");
        assert!(kinds.iter().any(|k| k == "activity"), "{kinds:?}");
    }
}
