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

use rom_render::{RenderBridge, SurfacePos};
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
/// Time between two zooms out (`ROM_DIRECTOR_ZOOM_SECONDS` shortens it for a trial).
const ZOOM_EVERY: Duration = Duration::from_secs(210);
/// How long the globe is shown.
const ZOOM_HOLD: Duration = Duration::from_secs(5);
/// Eye distance from the target, in tiles, that frames each kind of shot: a building fills about
/// a third of the frame's height, an army about a quarter, a battle its fighters; the town wide.
const HOME: f32 = 48.0;
/// No shot goes closer than this many tiles of eye distance (times the age's scale): about a
/// town block, 28 tiles across, fits the frame.
const MIN_SHOT: f32 = 26.0;
/// How much wider the shots are by age: by the age's ordinal (a small table, no names). The
/// cities of later ages cover more ground, and the view range grows with the age: ancient to
/// classical tight (ordinals 0 to 3), medieval to industrial wider (4 to 8), later wider still.
fn age_scale(ordinal: i64) -> f32 {
    match ordinal {
        ..=3 => 1.0,
        4..=8 => 1.7,
        _ => 2.6,
    }
}
/// A turn about the subject to see what the last view hid: 60 to 120 degrees, eased over 1.6 s,
/// one way, once a shot, started as the camera arrives. The angles are chosen so that the view
/// angle is not the same twice running.
const TURN_FOR: Duration = Duration::from_millis(1600);
const TURN_ANGLES: [f32; 4] = [90.0, 120.0, 70.0, 105.0];
/// A peek around: about this often when nothing new happens; the pan is a third of a screen wide
/// and takes two seconds each way (well under a quarter of a screen a second).
const PEEK_EVERY: Duration = Duration::from_secs(75);
const PEEK_LEG: Duration = Duration::from_secs(2);

#[derive(Debug)]
enum Zoom {
    No,
    Out,
    Hold(Instant),
    In,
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
    distance: f32,
    scale: f32,
    zoom_every: Duration,
    /// A zoom under way: its target and the reversals counted when it began.
    zooming: Option<(f32, u32)>,
    sampled: u64,
    /// When the camera arrived at the shot being held, and whether it has turned for it.
    arrived: Instant,
    turning: Option<(Instant, f32)>,
    turned: bool,
    headings: Vec<f32>,
    /// A peek around under way (its pan is in the queue), and when the next one may start.
    peeking: bool,
    next_peek: Instant,
    shot_pos: Option<Pos>,
}

/// What the camera could show.
struct Subject {
    kind: &'static str,
    key: u64,
    pos: Pos,
    line: String,
    mood: Mood,
    distance: f32,
}

fn lower(name: &str) -> String {
    name.to_lowercase()
}

impl Director {
    /// A director for `me`.
    pub fn new(me: PlayerId) -> Self {
        let now = Instant::now();
        let zoom_every = std::env::var("ROM_DIRECTOR_ZOOM_SECONDS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .map_or(ZOOM_EVERY, Duration::from_secs);
        Self {
            me,
            queue: VecDeque::new(),
            at: None,
            held_until: now + HOLD,
            last_look: 0,
            shown: BTreeMap::new(),
            rotation: 0,
            zoom: Zoom::No,
            next_zoom: now + zoom_every,
            age: None,
            started: false,
            distance: HOME,
            scale: 1.0,
            zoom_every,
            zooming: None,
            sampled: 0,
            arrived: now,
            turning: None,
            turned: false,
            headings: vec![0.0],
            peeking: false,
            next_peek: now + PEEK_EVERY,
            shot_pos: None,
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
        if self.peeking {
            self.peeking = false;
            self.held_until = now + HOLD;
            if let Some(log) = log.as_mut() {
                log.zoom_event(world, "pan", "end back at the shot");
            }
        }
        // A zoom move runs by itself in the render thread: nothing else is asked meanwhile.
        if bridge.zoom_busy() {
            return;
        }
        if let Some((target, reversals)) = self.zooming.take() {
            let detail = format!(
                "end target={target:.1} at={:.1} reversals={}",
                bridge.orbit_distance().unwrap_or(0.0),
                bridge.zoom_reversals() - reversals
            );
            if let Some(log) = log.as_mut() {
                log.zoom_event(world, "zoom", &detail);
            }
        }
        match self.zoom {
            Zoom::Out => {
                self.zoom = Zoom::Hold(now + ZOOM_HOLD);
                return;
            }
            Zoom::Hold(until) if now >= until => {
                self.start_zoom(self.distance, bridge, world, log);
                self.zoom = Zoom::In;
                return;
            }
            Zoom::Hold(_) => return,
            Zoom::In => {
                self.zoom = Zoom::No;
                self.held_until = now + HOLD;
                if let Some(at) = self.at {
                    bridge.focus_surface(at);
                }
                return;
            }
            Zoom::No => {}
        }
        self.hold(world, viewed, bridge, log, now);
        let tick = world.tick();
        if tick < self.last_look + 20 {
            return;
        }
        self.last_look = tick;
        if tick / 40 != self.sampled {
            self.sampled = tick / 40;
            if let (Some(log), Some(d)) = (log.as_mut(), bridge.orbit_distance()) {
                log.zoom_event(world, "zoom_at", &format!("d={d:.1}"));
            }
        }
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
        // The shots of the new age band are framed wider from the age zoom out on.
        self.scale = age_scale(age.unwrap_or(0));
        if advanced || now >= self.next_zoom {
            self.next_zoom = now + self.zoom_every;
            self.stop_turn(bridge, world, log);
            self.start_zoom(1.0e6, bridge, world, log);
            self.zoom = Zoom::Out;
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
            if now >= self.next_peek && self.turning.is_none() && !subjects.is_empty() {
                self.next_peek = now + PEEK_EVERY;
                self.peek(world, viewed, now, log);
            }
            return;
        };
        let target = surface_of(subject.pos);
        self.shown.insert(subject.kind, subject.key);
        self.stop_turn(bridge, world, log);
        self.go(target, now);
        self.arrived = now + TRAVEL;
        self.turned = false;
        self.shot_pos = Some(subject.pos);
        self.distance = subject.distance;
        self.start_zoom(subject.distance, bridge, world, log);
        self.held_until = now + TRAVEL + HOLD;
        if let Some(log) = log.as_mut() {
            log.shot(world, subject.mood, subject.line.clone(), subject.kind);
        }
    }

    /// One eased zoom move to `target` (the render thread does it, in one direction, and says
    /// when it is done); logged. Within 10 % of the distance already, nothing starts.
    fn start_zoom(
        &mut self,
        target: f32,
        bridge: &RenderBridge,
        world: &World,
        log: &mut Option<EventLog>,
    ) {
        let from = bridge.orbit_distance().unwrap_or(target);
        let target = if target < 1.0e5 {
            target.max(MIN_SHOT) * self.scale
        } else {
            target
        };
        if target < 1.0e5 && (target / from).ln().abs() < 0.10 {
            return;
        }
        self.zooming = Some((target, bridge.zoom_reversals()));
        bridge.set_zoom_target(Some(target));
        if let Some(log) = log.as_mut() {
            log.zoom_event(
                world,
                "zoom",
                &format!("start target={target:.1} from={from:.1}"),
            );
        }
    }

    /// A slow glance away from the shot and back: a pan a third of a screen wide toward the
    /// enemy once seen, else a resource field being worked, else the coast, else the territory's
    /// edge; two seconds out, two seconds there, two seconds back, each leg one way.
    fn peek(&mut self, world: &World, viewed: BodyId, now: Instant, log: &mut Option<EventLog>) {
        let (Some(from), Some(shot)) = (self.at, self.shot_pos) else {
            return;
        };
        let rules = world.rules();
        let reach = 0.36 * f64::from(self.distance) * 1000.0;
        let toward = |p: Pos| -> Option<(f64, f64)> {
            let (dx, dy) = (f64::from(p.x - shot.x), f64::from(p.y - shot.y));
            let len = dx.hypot(dy);
            (p.body == shot.body && p.face == shot.face && len > 1.0).then(|| (dx / len, dy / len))
        };
        let near = |owner_is_me: bool, pred: &dyn Fn(&rom_sim::Entity) -> bool| {
            world
                .entities()
                .filter(|e| e.pos.body == viewed && pred(e) && (e.owner == self.me) == owner_is_me)
                .filter(|e| owner_is_me || e.owner.0 != 0)
                .filter_map(|e| toward(e.pos).map(|d| (e.pos, d)))
                .min_by_key(|(p, _)| {
                    i64::from((p.x - shot.x).abs()) + i64::from((p.y - shot.y).abs())
                })
        };
        let (what, dir) = if let Some((_, d)) = near(false, &|_| true) {
            ("the enemy", d)
        } else if let Some((_, d)) = near(true, &|e| {
            rules
                .entity_types
                .get(&e.type_id)
                .is_some_and(|t| t.gather_site.is_some())
        }) {
            ("a field being worked", d)
        } else if let Some(d) = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)]
            .into_iter()
            .find(|(dx, dy)| {
                world
                    .terrain_on_body(
                        shot.body,
                        shot.face,
                        shot.x / 1000 + (dx * 25.0) as i32,
                        shot.y / 1000 + (dy * 25.0) as i32,
                    )
                    .is_some_and(|t| {
                        rules
                            .terrains
                            .get(&t)
                            .is_some_and(|t| t.layer == rom_rules::Layer::Fluid)
                    })
            })
        {
            ("the coast", d)
        } else {
            ("the edge of the territory", (1.0, 0.0))
        };
        let to = SurfacePos {
            face: from.face,
            x: (from.x + (dir.0 * reach) as i64).max(0),
            y: (from.y + (dir.1 * reach) as i64).max(0),
        };
        let leg = |a: SurfacePos, b: SurfacePos, start: Duration, queue: &mut VecDeque<_>| {
            for step in 1..=STEPS {
                let t = f64::from(step) / f64::from(STEPS);
                let eased = t * t * (3.0 - 2.0 * t);
                let lerp = |p: i64, q: i64| p + ((q - p) as f64 * eased) as i64;
                queue.push_back((
                    now + start + PEEK_LEG * step / STEPS,
                    SurfacePos {
                        face: a.face,
                        x: lerp(a.x, b.x),
                        y: lerp(a.y, b.y),
                    },
                ));
            }
        };
        leg(from, to, Duration::ZERO, &mut self.queue);
        leg(to, from, PEEK_LEG * 2, &mut self.queue);
        self.peeking = true;
        self.held_until = now + PEEK_LEG * 3 + HOLD;
        if let Some(log) = log.as_mut() {
            log.zoom_event(
                world,
                "pan",
                &format!("start toward {what}: out, dwell, back"),
            );
        }
    }

    fn stop_turn(&mut self, bridge: &RenderBridge, world: &World, log: &mut Option<EventLog>) {
        if self.turning.take().is_some() {
            bridge.set_turn_rate(None);
            if let Some(log) = log.as_mut() {
                log.zoom_event(world, "rotate", "end");
            }
        }
    }

    /// The turn that shows the other side of a shot, as the camera arrives; at most one a shot.
    fn hold(
        &mut self,
        world: &World,
        _viewed: BodyId,
        bridge: &RenderBridge,
        log: &mut Option<EventLog>,
        now: Instant,
    ) {
        if let Some((start, total)) = self.turning {
            let u = (now.duration_since(start).as_secs_f32() / TURN_FOR.as_secs_f32()).min(1.0);
            if u >= 1.0 {
                self.stop_turn(bridge, world, log);
            } else {
                // A rate that eases in and out and adds up to `total` radians.
                let rate = total * 6.0 * u * (1.0 - u) / TURN_FOR.as_secs_f32();
                bridge.set_turn_rate(Some(rate.max(1.0e-4)));
            }
            return;
        }
        let calm = log.as_ref().is_none_or(|l| !l.speaking_for_under(1.0));
        if !self.turned
            && calm
            && now >= self.arrived
            && self.held_until > now + Duration::from_secs(3)
        {
            // An angle that leaves the view unlike the last two.
            let last = self
                .headings
                .iter()
                .rev()
                .take(2)
                .copied()
                .collect::<Vec<_>>();
            let degrees = TURN_ANGLES
                .into_iter()
                .find(|a| {
                    let next = (self.headings.last().copied().unwrap_or(0.0) + a).rem_euclid(360.0);
                    last.iter().all(|h| {
                        let d = (next - h).abs() % 360.0;
                        d.min(360.0 - d) >= 40.0
                    })
                })
                .unwrap_or(TURN_ANGLES[0]);
            let next = (self.headings.last().copied().unwrap_or(0.0) + degrees).rem_euclid(360.0);
            self.headings.push(next);
            self.turning = Some((now, degrees.to_radians()));
            self.turned = true;
            bridge.set_turn_rate(Some(1.0e-4));
            if let Some(log) = log.as_mut() {
                log.zoom_event(
                    world,
                    "rotate",
                    &format!("start dir=+1 degrees={degrees:.0}"),
                );
            }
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
                distance: 30.0,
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
                distance: 30.0,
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
                distance: 26.0,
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
                distance: 26.0,
                key: u64::from(e.id.0),
                pos: e.pos,
                line: format!("Let's watch my {} fly.", lower(&rules.def(e.type_id).name)),
                mood: Mood::Excited,
            });
        }
        // The newest building (going up, at work or just finished).
        if let Some(e) = mine()
            .filter(|e| {
                rules.entity_types.get(&e.type_id).is_some_and(|t| {
                    t.class == EntityClass::Building
                        && !t.territory.as_ref().is_some_and(|t| t.is_city)
                })
            })
            .max_by_key(|e| e.id.0)
        {
            out.push(Subject {
                kind: "build",
                distance: 18.0,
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
                distance: 34.0,
                key: moving.len() as u64 / 4,
                pos,
                line: format!("My army is on the move by the {}.", terrain(pos)),
                mood: Mood::Excited,
            });
        }
        if let Some(pos) = self.capital(world) {
            out.push(Subject {
                kind: "capital",
                distance: 48.0,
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
