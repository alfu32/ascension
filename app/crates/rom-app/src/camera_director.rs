// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The camera director (task 198): with an autopilot playing the seat, nobody moves the camera, so
//! the director does, through the render bridge's own camera calls (no input is simulated for the
//! moves; the zoom uses the bridge's wheel event). It shows what a viewer would want to see: the
//! newest construction or training building, the army on the move, a battle the player is in, a
//! new city, a lift-off, a ship or an aircraft; after an age advance and every few minutes a short
//! zoom out and back. Moves are smooth, each shot is held for at least eight seconds, and nothing
//! moves while a narration line is on screen. It only reads the world.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use rom_render::{InputEvent, RenderBridge, SurfacePos};
use rom_rules::EntityClass;
use rom_sim::{BodyId, EntityId, PlayerId, Pos, World};

use crate::event_log::EventLog;
use crate::narration::Mood;

/// The least time a shot is held, after the camera has arrived.
const HOLD: Duration = Duration::from_secs(8);
/// How long a smooth move takes.
const TRAVEL: Duration = Duration::from_millis(1600);
/// Steps of a smooth move.
const STEPS: u32 = 20;
/// With nothing new to show for this long, the director goes back to something of the player's.
const IDLE: Duration = Duration::from_secs(40);
/// Time between two zooms out.
const ZOOM_EVERY: Duration = Duration::from_secs(210);
/// Wheel steps of the zoom out, and the time between them.
const ZOOM_STEPS: u32 = 6;
const ZOOM_PACE: Duration = Duration::from_millis(220);
/// How long the globe is shown.
const ZOOM_HOLD: Duration = Duration::from_secs(5);

#[derive(Debug)]
enum Zoom {
    No,
    Out(u32, Instant),
    Hold(Instant),
    In(u32, Instant),
}

/// Moves one player's camera to what is worth seeing.
#[derive(Debug)]
pub struct Director {
    me: PlayerId,
    queue: VecDeque<(Instant, SurfacePos)>,
    at: Option<SurfacePos>,
    held_until: Instant,
    last_look: u64,
    shown: BTreeMap<&'static str, u64>,
    rotation: usize,
    zoom: Zoom,
    next_zoom: Instant,
    age: Option<i64>,
    started: bool,
}

/// What the camera could show.
struct Subject {
    kind: &'static str,
    key: u64,
    pos: Pos,
    line: String,
    mood: Mood,
}

fn lower(name: &str) -> String {
    name.to_lowercase()
}

impl Director {
    /// A director for `me`.
    pub fn new(me: PlayerId) -> Self {
        let now = Instant::now();
        Self {
            me,
            queue: VecDeque::new(),
            at: None,
            held_until: now + HOLD,
            last_look: 0,
            shown: BTreeMap::new(),
            rotation: 0,
            zoom: Zoom::No,
            next_zoom: now + ZOOM_EVERY,
            age: None,
            started: false,
        }
    }

    /// One look after a loop turn: finishes a move or a zoom under way, or picks the next shot.
    pub fn turn(
        &mut self,
        world: &World,
        viewed: BodyId,
        bridge: &RenderBridge,
        log: &mut Option<EventLog>,
    ) {
        let now = Instant::now();
        // A move under way: its steps are due one after another.
        while self.queue.front().is_some_and(|(due, _)| *due <= now) {
            if let Some((_, at)) = self.queue.pop_front() {
                bridge.focus_surface(at);
            }
        }
        if !self.queue.is_empty() {
            return;
        }
        match self.zoom {
            Zoom::Out(done, due) if now >= due => {
                bridge.push_input(InputEvent::Wheel { steps: -1.0 });
                self.zoom = if done + 1 >= ZOOM_STEPS {
                    Zoom::Hold(now + ZOOM_HOLD)
                } else {
                    Zoom::Out(done + 1, now + ZOOM_PACE)
                };
                return;
            }
            Zoom::Hold(until) if now >= until => {
                self.zoom = Zoom::In(0, now);
                return;
            }
            Zoom::In(done, due) if now >= due => {
                bridge.push_input(InputEvent::Wheel { steps: 1.0 });
                if done + 1 >= ZOOM_STEPS {
                    self.zoom = Zoom::No;
                    self.held_until = now + HOLD;
                    if let Some(at) = self.at {
                        bridge.focus_surface(at);
                    }
                } else {
                    self.zoom = Zoom::In(done + 1, now + ZOOM_PACE);
                }
                return;
            }
            Zoom::No => {}
            _ => return,
        }
        let tick = world.tick();
        if tick < self.last_look + 20 {
            return;
        }
        self.last_look = tick;
        if !self.started {
            self.started = true;
            // The first look: what is already there is not news.
            self.remember_existing(world);
            self.at = self.capital(world).map(surface_of);
        }
        if now < self.held_until || log.as_ref().is_some_and(|l| l.speaking() || !l.can_speak()) {
            return;
        }
        // After an age advance, and every few minutes, the whole world.
        let age = world
            .players()
            .find(|p| p.id == self.me)
            .and_then(|p| world.rules().ages.get(&p.age))
            .map(|a| a.ordinal);
        let advanced = self
            .age
            .replace(age.unwrap_or(0))
            .is_some_and(|was| Some(was) != age);
        if advanced || now >= self.next_zoom {
            self.next_zoom = now + ZOOM_EVERY;
            self.zoom = Zoom::Out(0, now);
            self.held_until = now + HOLD;
            if let Some(log) = log.as_mut() {
                log.shot(
                    world,
                    Mood::Excited,
                    "Let's see how the whole world looks.".into(),
                    "world",
                );
            }
            return;
        }
        let subjects = self.subjects(world, viewed);
        let new = subjects
            .iter()
            .find(|s| self.shown.get(s.kind).is_none_or(|key| *key != s.key));
        let choice = match new {
            Some(subject) => Some(subject),
            None if now >= self.held_until + IDLE => {
                self.rotation += 1;
                subjects.get(self.rotation % subjects.len().max(1))
            }
            None => None,
        };
        let Some(subject) = choice else {
            return;
        };
        let target = surface_of(subject.pos);
        self.shown.insert(subject.kind, subject.key);
        self.go(target, now);
        self.held_until = now + TRAVEL + HOLD;
        if let Some(log) = log.as_mut() {
            log.shot(world, subject.mood, subject.line.clone(), subject.kind);
        }
    }

    /// Queues a smooth move to `target`: along the tiles of the face, eased; a jump across faces.
    fn go(&mut self, target: SurfacePos, now: Instant) {
        match self.at {
            Some(from) if from.face == target.face => {
                for step in 1..=STEPS {
                    let t = f64::from(step) / f64::from(STEPS);
                    let eased = t * t * (3.0 - 2.0 * t);
                    let lerp = |a: i64, b: i64| a + ((b - a) as f64 * eased) as i64;
                    let at = SurfacePos {
                        face: target.face,
                        x: lerp(from.x, target.x),
                        y: lerp(from.y, target.y),
                    };
                    self.queue.push_back((now + TRAVEL * step / STEPS, at));
                }
            }
            _ => self.queue.push_back((now, target)),
        }
        self.at = Some(target);
    }

    fn capital(&self, world: &World) -> Option<Pos> {
        self.cities(world).into_iter().next().map(|(_, pos)| pos)
    }

    fn cities(&self, world: &World) -> Vec<(EntityId, Pos)> {
        world
            .entities()
            .filter(|e| {
                e.owner == self.me
                    && world
                        .rules()
                        .entity_types
                        .get(&e.type_id)
                        .is_some_and(|t| t.territory.as_ref().is_some_and(|t| t.is_city))
            })
            .map(|e| (e.id, e.pos))
            .collect()
    }

    /// Marks what stands at the start as already shown.
    fn remember_existing(&mut self, world: &World) {
        if let Some(newest) = self.cities(world).iter().map(|(id, _)| id.0).max() {
            self.shown.insert("city", u64::from(newest));
        }
        if let Some(newest) = world
            .entities()
            .filter(|e| e.owner == self.me)
            .map(|e| e.id.0)
            .max()
        {
            self.shown.insert("build", u64::from(newest));
            self.shown.insert("craft", u64::from(newest));
        }
    }

    /// What could be shown now, the most interesting first.
    fn subjects(&self, world: &World, viewed: BodyId) -> Vec<Subject> {
        let rules = world.rules();
        let mut out = Vec::new();
        let terrain = |pos: Pos| {
            world
                .terrain_on_body(pos.body, pos.face, pos.x / 1000, pos.y / 1000)
                .map_or_else(|| "land".to_owned(), |t| lower(&rules.def(t).name))
        };
        // A battle the player is in: the newest blow on it.
        if let Some(alert) = world.alerts().iter().rfind(|a| {
            a.player == self.me
                && a.pos.body == viewed
                && matches!(a.kind, rom_sim::AlertKind::Attack { .. })
        }) {
            out.push(Subject {
                kind: "battle",
                key: alert.tick / 600,
                pos: alert.pos,
                line: format!("They are attacking by the {}!", terrain(alert.pos)),
                mood: Mood::Alarmed,
            });
        }
        let mine = || {
            world
                .entities()
                .filter(|e| e.owner == self.me && e.pos.body == viewed)
        };
        if let Some((id, pos)) = self.cities(world).into_iter().max_by_key(|(id, _)| id.0) {
            out.push(Subject {
                kind: "city",
                key: u64::from(id.0),
                pos,
                line: "Look, my new city!".into(),
                mood: Mood::Proud,
            });
        }
        if let Some(e) = mine()
            .filter(|e| world.airborne(e.id))
            .max_by_key(|e| e.id.0)
        {
            out.push(Subject {
                kind: "craft",
                key: u64::from(e.id.0),
                pos: e.pos,
                line: "Let's watch the lift-off!".into(),
                mood: Mood::Excited,
            });
        }
        if let Some(e) = mine()
            .filter(|e| world.is_aircraft_type(e.type_id) || world.is_spacecraft_type(e.type_id))
            .max_by_key(|e| e.id.0)
        {
            out.push(Subject {
                kind: "craft",
                key: u64::from(e.id.0),
                pos: e.pos,
                line: format!("Let's watch my {} fly.", lower(&rules.def(e.type_id).name)),
                mood: Mood::Excited,
            });
        }
        // The newest building going up, or one at work (training or researching).
        let working = |e: &&rom_sim::Entity| {
            e.build_progress.is_some()
                || (rules
                    .entity_types
                    .get(&e.type_id)
                    .is_some_and(|t| t.class == EntityClass::Building)
                    && e.orders()
                        .front()
                        .is_some_and(|o| o.status == rom_sim::OrderStatus::Active))
        };
        if let Some(e) = mine()
            .filter(|e| working(e))
            .filter(|e| {
                rules
                    .entity_types
                    .get(&e.type_id)
                    .is_some_and(|t| t.class == EntityClass::Building)
            })
            .max_by_key(|e| e.id.0)
        {
            out.push(Subject {
                kind: "build",
                key: u64::from(e.id.0),
                pos: e.pos,
                line: format!(
                    "Let's look at my new {}.",
                    lower(&rules.def(e.type_id).name)
                ),
                mood: Mood::Neutral,
            });
        }
        // The army, when several fighters are on the move.
        let moving: Vec<Pos> = mine()
            .filter(|e| {
                rules.entity_types.get(&e.type_id).is_some_and(|t| {
                    t.class == EntityClass::Unit && !t.weapons.is_empty() && t.builder.is_none()
                })
            })
            .filter(|e| !e.orders().is_empty())
            .map(|e| e.pos)
            .collect();
        if moving.len() >= 3 {
            let n = moving.len() as i64;
            let sum = |f: fn(&Pos) -> i32| moving.iter().map(|p| i64::from(f(p))).sum::<i64>() / n;
            let pos = Pos {
                x: sum(|p| p.x) as i32,
                y: sum(|p| p.y) as i32,
                ..moving[0]
            };
            out.push(Subject {
                kind: "army",
                key: moving.len() as u64 / 4,
                pos,
                line: format!("My army is on the move by the {}.", terrain(pos)),
                mood: Mood::Excited,
            });
        }
        if let Some(pos) = self.capital(world) {
            out.push(Subject {
                kind: "capital",
                key: 0,
                pos,
                line: "Back to the heart of my city.".into(),
                mood: Mood::Neutral,
            });
        }
        out
    }
}

fn surface_of(pos: Pos) -> SurfacePos {
    SurfacePos {
        face: pos.face,
        x: i64::from(pos.x),
        y: i64::from(pos.y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The director finds the player's capital to show, queues a smooth move across a face, and
    /// leaves the camera alone while a shot is held.
    #[test]
    fn the_director_finds_a_shot_and_moves_smoothly() {
        let (_, game) = crate::match_setup::universe_game_for_tests();
        let world = &game.world;
        let me = crate::selection::PLAYER;
        let viewed = world.entities().find(|e| e.owner == me).unwrap().pos.body;
        let mut director = Director::new(me);
        let subjects = director.subjects(world, viewed);
        assert!(
            subjects.iter().any(|s| s.kind == "capital"),
            "no capital to show"
        );
        let from = SurfacePos {
            face: 0,
            x: 0,
            y: 0,
        };
        let to = SurfacePos {
            face: 0,
            x: 40_000,
            y: 20_000,
        };
        director.at = Some(from);
        director.go(to, Instant::now());
        assert_eq!(director.queue.len(), STEPS as usize);
        let xs: Vec<i64> = director.queue.iter().map(|(_, at)| at.x).collect();
        assert!(xs.windows(2).all(|w| w[0] <= w[1]) && xs.last() == Some(&40_000));
        // Held: a look right after the start moves nothing and says nothing.
        let bridge = RenderBridge::detached();
        let mut director = Director::new(me);
        director.turn(world, viewed, &bridge, &mut None);
        assert!(director.queue.is_empty());
    }
}
