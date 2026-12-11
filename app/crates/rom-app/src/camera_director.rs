// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The camera director (tasks 198 and 240): with an autopilot playing the seat, nobody moves the
//! camera, so the director does, through the render bridge's own camera calls (no input is
//! simulated). It works as a film grammar (owner, 2026-12-11):
//!
//! 1. **Short shots**: 4.5 to 7 seconds, 2.5 to 4.5 in action (a battle, a power, a launch, a jump).
//! 2. **The camera always moves within a shot**: one slow, steady move (push in, pull out, arc
//!    left or right, pan left or right, rise, descend), never the same move twice running.
//! 3. **Cuts, not travels**: a new subject is reached by a cut (`RenderBridge::focus_surface` and
//!    `cut_to` place the camera at once). Only a subject on another planet or in a star's plane
//!    is flown to, and the shots follow when the flight is over.
//! 4. **Sequences in sizes**: a subject is told in two to four shots, wide, medium, close and
//!    possibly a reaction (the enemy, the target), never two of the same size running, each from
//!    another side (the heading turns 65 to 140 degrees from shot to shot).
//! 5. **What is said is on screen**: a sequence begins with its narration line; the director does
//!    not wait for silence, and a new moment of the match waits for the end of the sequence on show; only a battle
//!    starting or an ascension cuts in, once the shot has lasted three seconds.
//! 6. **No dead air**: with nothing new, a short tour of the player's own things.
//!
//! In the space ages the moments of the event log are subjects (a starship launched, a charged
//! jump, a colony, a claim, the avatar, a stellarator); a position in a star's plane is the
//! star-system view. The ascended powers are asked for by the power stage
//! (`Director::request`, `Director::ready`), which holds the order until the camera has shown
//! the target for two shots, and the sequence goes on after it. The zoom out reaches the star
//! system and the star map in turn where the age allows it. Every shot is a `camera` event of
//! the event log (`start` and `end` with size, move and length), so a shot list can be printed.
//! The director only reads the world.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use rom_render::{RenderBridge, SurfacePos};
use rom_rules::EntityClass;
use rom_sim::{BodyId, EntityId, PlayerId, Pos, World};

use crate::event_log::EventLog;
use crate::narration::Mood;

/// Time between two zooms out (`ROM_DIRECTOR_ZOOM_SECONDS` shortens it for a trial).
const ZOOM_EVERY: Duration = Duration::from_secs(150);
/// How long the globe, the star system or the star map is shown.
const ZOOM_HOLD: Duration = Duration::from_millis(3500);
/// A power's shot: the order is given after the camera has shown the target for two shots.
const NEWS_FRESH: Duration = Duration::from_secs(20);
/// The most a flight to another planet or back from the system view is waited for.
const FLIGHT: Duration = Duration::from_secs(12);
/// The eye distance, in tiles, of a zoom out to the star system's map.
const SYSTEM_VIEW: f32 = 36_000.0;
/// No shot goes closer than this many tiles of eye distance (times the age's scale).
const MIN_SHOT: f32 = 26.0;
/// A new moment cuts in once the shot on show has lasted this long.
const INTERRUPT_AFTER: Duration = Duration::from_secs(3);

/// How much wider the shots are by age: by the age's ordinal (a small table, no names).
fn age_scale(ordinal: i64) -> f32 {
    match ordinal {
        ..=3 => 1.0,
        4..=8 => 1.7,
        _ => 2.6,
    }
}

/// How big the subject is in the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// Where it is: the place around it.
    Wide,
    /// What it is.
    Medium,
    /// The detail.
    Close,
    /// The other party: the enemy, the target.
    Reaction,
}

impl Size {
    /// The word the event log uses.
    pub fn name(self) -> &'static str {
        match self {
            Self::Wide => "wide",
            Self::Medium => "medium",
            Self::Close => "close",
            Self::Reaction => "reaction",
        }
    }
}

/// The one slow, steady move of a shot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// The camera moves toward the subject.
    PushIn,
    /// The camera moves away.
    PullOut,
    /// The camera circles to the left.
    ArcLeft,
    /// The camera circles to the right.
    ArcRight,
    /// The view slides to the left.
    PanLeft,
    /// The view slides to the right.
    PanRight,
    /// The camera climbs: farther and more from above.
    Rise,
    /// The camera sinks: closer and more from the side.
    Descend,
}

impl Move {
    /// The word the event log uses.
    pub fn name(self) -> &'static str {
        match self {
            Self::PushIn => "push_in",
            Self::PullOut => "pull_out",
            Self::ArcLeft => "arc_left",
            Self::ArcRight => "arc_right",
            Self::PanLeft => "pan_left",
            Self::PanRight => "pan_right",
            Self::Rise => "rise",
            Self::Descend => "descend",
        }
    }

    /// The steady rates that make this move last `secs` at eye distance `distance` tiles: dolly
    /// (ln of the distance ratio a second), turn (radians a second), pan right (tiles a second).
    pub fn rates(self, distance: f32, secs: f32) -> (f32, f32, f32) {
        let ln = |ratio: f32| ratio.ln() / secs;
        let arc = 35.0_f32.to_radians() / secs;
        let pan = 0.35 * distance / secs;
        match self {
            Self::PushIn => (ln(0.72), 0.0, 0.0),
            Self::PullOut => (ln(1.4), 0.0, 0.0),
            Self::Rise => (ln(1.8), 0.0, 0.0),
            Self::Descend => (ln(0.55), 0.0, 0.0),
            Self::ArcLeft => (0.0, -arc, 0.0),
            Self::ArcRight => (0.0, arc, 0.0),
            Self::PanLeft => (0.0, 0.0, -pan),
            Self::PanRight => (0.0, 0.0, pan),
        }
    }
}

/// One shot of a sequence: where, how big, from which side, with which move, for how long.
#[derive(Clone, Debug)]
pub struct Shot {
    /// The size of the subject in the frame.
    pub size: Size,
    /// The move made during it.
    pub mv: Move,
    /// Its length in seconds.
    pub secs: f32,
    /// What the camera looks at.
    pub pos: Pos,
    /// The eye distance in tiles when it begins.
    pub distance: f32,
    /// The heading in degrees.
    pub heading: f32,
    /// The subject it belongs to.
    pub subject: &'static str,
}

/// Lengths of the shots in seconds: calm, 4.5 to 7 (about 5.7 on average), and action, 2.5 to 4.5 (about 3.5).
const CALM_LENGTHS: [f32; 8] = [5.5, 6.5, 4.5, 7.0, 6.0, 5.0, 7.0, 4.5];
const ACTION_LENGTHS: [f32; 5] = [3.0, 4.0, 3.5, 4.5, 2.5];
/// Heading steps in degrees between shots: each turns the view 65 to 140 degrees, so no two
/// shots in a row, nor the one before, look from the same side.
const HEADING_STEPS: [f32; 4] = [65.0, 110.0, 80.0, 140.0];

/// Whether a subject is action: it cuts faster.
fn is_action(kind: &str) -> bool {
    matches!(
        kind,
        "battle" | "power" | "starship" | "jump" | "avatar fight" | "craft"
    )
}

/// Whether a subject cuts in on a sequence under way: a battle starting or an ascension (the
/// avatar's fight and arrival; the powers are requests and always do).
fn is_urgent(kind: &str) -> bool {
    matches!(kind, "battle" | "avatar fight" | "avatar arrival" | "power")
}

/// The choices of the film grammar that carry from one sequence to the next: the last size and
/// move (no repeats), the heading, and the cycle of lengths.
#[derive(Debug, Default)]
pub struct Style {
    last_move: Option<Move>,
    last_size: Option<Size>,
    heading: f32,
    steps: usize,
    calm: usize,
    action: usize,
}

impl Style {
    /// The shots that tell a subject of `kind` at `pos`: one per size of `plan`, the first
    /// dropped when it repeats the last shot's size. `base` is the medium eye distance in tiles
    /// and `react` where the reaction shot looks.
    pub fn sequence(
        &mut self,
        plan: &[Size],
        kind: &'static str,
        pos: Pos,
        react: Option<Pos>,
        base: f32,
    ) -> Vec<Shot> {
        let mut plan = plan.to_vec();
        if plan.len() > 1 && Some(plan[0]) == self.last_size {
            plan.remove(0);
        }
        let action = is_action(kind);
        let mut shots = Vec::new();
        for size in plan {
            let secs = if action {
                let s = ACTION_LENGTHS[self.action % ACTION_LENGTHS.len()];
                self.action += 1;
                s
            } else {
                let s = CALM_LENGTHS[self.calm % CALM_LENGTHS.len()];
                self.calm += 1;
                s
            };
            let preferred: &[Move] = match size {
                Size::Wide => &[Move::Descend, Move::PushIn, Move::ArcLeft, Move::Rise],
                Size::Medium => &[
                    Move::ArcRight,
                    Move::PanLeft,
                    Move::PushIn,
                    Move::ArcLeft,
                    Move::PanRight,
                ],
                Size::Close => &[
                    Move::PushIn,
                    Move::PanRight,
                    Move::ArcLeft,
                    Move::Descend,
                    Move::PanLeft,
                ],
                Size::Reaction => &[Move::PullOut, Move::PanLeft, Move::ArcRight, Move::Rise],
            };
            // The choices take turns, so every move comes up; a move never follows itself.
            let mv = (0..preferred.len())
                .map(|i| preferred[(self.steps + i) % preferred.len()])
                .find(|m| Some(*m) != self.last_move)
                .unwrap_or(Move::PushIn);
            self.heading =
                (self.heading + HEADING_STEPS[self.steps % HEADING_STEPS.len()]).rem_euclid(360.0);
            self.steps += 1;
            let (distance, at) = match size {
                Size::Wide => (base * 1.7, pos),
                Size::Medium => (base, pos),
                Size::Close => (base * 0.6, pos),
                Size::Reaction => (base * 0.9, react.unwrap_or(pos)),
            };
            self.last_move = Some(mv);
            self.last_size = Some(size);
            shots.push(Shot {
                size,
                mv,
                secs,
                pos: at,
                distance,
                heading: self.heading,
                subject: kind,
            });
        }
        shots
    }
}

#[derive(Debug)]
enum Zoom {
    No,
    Out,
    Hold(Instant),
    In,
}

/// The shot on show.
#[derive(Debug)]
struct Run {
    shot: Shot,
    started: Instant,
    until: Instant,
}

/// Moves one player's camera to what is worth seeing.
#[derive(Debug)]
pub struct Director {
    me: PlayerId,
    shown: BTreeMap<&'static str, u64>,
    last_look: u64,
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
    /// Moments of the space ages and ascended play to show, with when they were seen.
    news: VecDeque<(Instant, Subject)>,
    /// Power shots asked for, in order.
    requests: VecDeque<Request>,
    /// The power shot on show: its id and when the order may be given.
    ready_at: Option<(u64, Instant)>,
    /// A sequence waiting for a flight to its planet to end.
    waiting: Option<(Subject, Instant)>,
    /// Whether the camera is in a system view (a shot in a star's plane), so the next surface
    /// shot flies down first.
    in_system: bool,
    /// Zoom outs made, to alternate the star system and the star map.
    zoom_outs: u32,
    style: Style,
    run: Option<Run>,
    queue: VecDeque<Shot>,
    /// Where the camera looks now, and the kind of the last subject (tours do not repeat it).
    at: Option<SurfacePos>,
    last_kind: Option<&'static str>,
    tours: u32,
    /// The shots made, for tests and the shot list.
    shots_made: u32,
}

/// A power's shot asked for by the power stage.
#[derive(Debug, Clone)]
pub struct Request {
    /// Identifies the order the shot is for.
    pub id: u64,
    /// Where the power acts.
    pub pos: Pos,
    /// What is said as the camera goes there.
    pub line: String,
    /// How it is said.
    pub mood: Mood,
}

/// What the camera could show.
#[derive(Debug)]
struct Subject {
    kind: &'static str,
    key: u64,
    pos: Pos,
    line: String,
    mood: Mood,
    distance: f32,
    /// The power shot this is, if it is one.
    request: Option<u64>,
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
            shown: BTreeMap::new(),
            last_look: 0,
            rotation: 0,
            zoom: Zoom::No,
            next_zoom: now + zoom_every,
            age: None,
            started: false,
            distance: 48.0,
            scale: 1.0,
            zoom_every,
            zooming: None,
            sampled: 0,
            news: VecDeque::new(),
            requests: VecDeque::new(),
            ready_at: None,
            waiting: None,
            in_system: false,
            zoom_outs: 0,
            style: Style::default(),
            run: None,
            queue: VecDeque::new(),
            at: None,
            last_kind: None,
            tours: 0,
            shots_made: 0,
        }
    }

    /// Asks for a shot of where a power acts; the order waits until [`Director::ready`].
    pub fn request(&mut self, request: Request) {
        self.requests.push_back(request);
    }

    /// Whether the camera has shown the target of power shot `id` long enough for its order to
    /// be given.
    pub fn ready(&self, id: u64) -> bool {
        self.ready_at
            .is_some_and(|(shown, at)| shown == id && Instant::now() >= at)
    }

    /// One look after a loop turn: ends the shot whose time is up, starts the next, or picks the
    /// next subject.
    pub fn turn(
        &mut self,
        world: &World,
        viewed: BodyId,
        bridge: &RenderBridge,
        log: &mut Option<EventLog>,
    ) {
        let now = Instant::now();
        if let Some(log) = log.as_mut() {
            for (kind, detail, pos) in log.take_news() {
                if let Some(subject) = news_subject(world, kind, &detail, pos) {
                    self.news.push_back((now, subject));
                }
            }
        }
        if !self.started {
            self.started = true;
            // The first look: what is already there is not news.
            self.remember_existing(world);
        }
        // A zoom out runs by itself in the render thread: nothing else is asked meanwhile.
        if self.zoom_turn(world, bridge, log, now) {
            return;
        }
        // The shot on show: until its time is up, or a new moment cuts in.
        if let Some(run) = &self.run {
            // Only an urgent moment cuts a sequence short; the rest waits for its end (task 245).
            let waiting = !self.requests.is_empty()
                || self.news.iter().any(|(_, subject)| is_urgent(subject.kind));
            let interrupt = waiting && now >= run.started + INTERRUPT_AFTER;
            if now < run.until && !interrupt {
                return;
            }
            if interrupt {
                self.queue.clear();
            }
            self.end_shot(world, bridge, log, now);
        }
        // A flight to another planet: the sequence is shot once its globe is the view.
        if let Some((subject, since)) = self.waiting.take() {
            let state = bridge.view_state();
            let landed = state.surface == Some(subject.pos.body.0)
                && matches!(
                    state.level,
                    rom_render::Level::Surface | rom_render::Level::Globe
                );
            if (landed && viewed == subject.pos.body) || since.elapsed() >= FLIGHT {
                self.in_system = false;
                self.tell(subject, world, bridge, log, now);
            } else {
                self.waiting = Some((subject, since));
            }
            return;
        }
        if let Some(shot) = self.queue.pop_front() {
            self.start_shot(shot, world, bridge, log, now);
            return;
        }
        let tick = world.tick();
        if tick < self.last_look + 10 {
            return;
        }
        self.last_look = tick;
        if tick / 40 != self.sampled {
            self.sampled = tick / 40;
            if let (Some(log), Some(d)) = (log.as_mut(), bridge.orbit_distance()) {
                log.zoom_event(world, "zoom_at", &format!("d={d:.1}"));
            }
        }
        // A power's shot, then the moments of the space ages.
        if let Some(request) = self.requests.pop_front() {
            let subject = Subject {
                kind: "power",
                key: request.id,
                pos: request.pos,
                line: request.line,
                mood: request.mood,
                distance: 22.0,
                request: Some(request.id),
            };
            self.begin(subject, world, viewed, bridge, log, now);
            return;
        }
        self.news
            .retain(|(seen, _)| now.duration_since(*seen) < NEWS_FRESH);
        if let Some((_, subject)) = self.news.pop_front() {
            self.begin(subject, world, viewed, bridge, log, now);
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
        self.scale = age_scale(age.unwrap_or(0));
        if advanced || now >= self.next_zoom {
            self.next_zoom = now + self.zoom_every;
            self.start_world(age.unwrap_or(0), world, bridge, log);
            return;
        }
        // What is new, else a tour of the player's own things: never dead air.
        let subjects = self.subjects(world, viewed);
        let new = subjects
            .iter()
            .find(|s| self.shown.get(s.kind).is_none_or(|key| *key != s.key));
        let (chosen, tour) = match new {
            Some(subject) => (Some(subject), false),
            None => {
                self.rotation += 1;
                let others: Vec<&Subject> = subjects
                    .iter()
                    .filter(|s| Some(s.kind) != self.last_kind)
                    .collect();
                let pool = if others.is_empty() {
                    subjects.iter().collect()
                } else {
                    others
                };
                (pool.get(self.rotation % pool.len().max(1)).copied(), true)
            }
        };
        let Some(subject) = chosen else { return };
        self.shown.insert(subject.kind, subject.key);
        let mut subject = Subject {
            line: subject.line.clone(),
            ..*subject
        };
        if tour {
            // A tour is told in pictures; only every third one is said.
            self.tours += 1;
            if !self.tours.is_multiple_of(3) {
                subject.line.clear();
            }
        }
        self.begin(subject, world, viewed, bridge, log, now);
    }

    /// Starts the telling of a subject: in another planet's globe it first flies there (and
    /// from the system view back down); the shots follow when the flight is over.
    fn begin(
        &mut self,
        subject: Subject,
        world: &World,
        viewed: BodyId,
        bridge: &RenderBridge,
        log: &mut Option<EventLog>,
        now: Instant,
    ) {
        if world.system_space(subject.pos.body).is_none()
            && (subject.pos.body != viewed || self.in_system)
        {
            bridge.fly_to_body(subject.pos.body.0);
            self.at = None;
            self.waiting = Some((subject, now));
            return;
        }
        self.tell(subject, world, bridge, log, now);
    }

    /// Plans the shots of a subject, says its line and starts the first shot.
    fn tell(
        &mut self,
        subject: Subject,
        world: &World,
        bridge: &RenderBridge,
        log: &mut Option<EventLog>,
        now: Instant,
    ) {
        self.last_kind = Some(subject.kind);
        let system = world.system_space(subject.pos.body).is_some();
        let react = self.reaction(world, &subject);
        let plan: &[Size] = match (subject.request, react, subject.kind) {
            (Some(_), ..) => &[Size::Wide, Size::Medium, Size::Close, Size::Reaction],
            (None, Some(_), _) => &[Size::Wide, Size::Medium, Size::Close, Size::Reaction],
            (None, None, "battle" | "avatar fight") => &[Size::Wide, Size::Medium, Size::Close],
            _ if system => &[Size::Wide, Size::Medium],
            _ => &[Size::Wide, Size::Medium, Size::Close],
        };
        // The base eye distance: a surface subject is framed by its own size, scaled by the age.
        let base = subject.distance.max(MIN_SHOT) * self.scale;
        let shots = self
            .style
            .sequence(plan, subject.kind, subject.pos, react, base);
        if let Some(id) = subject.request {
            // The order is given after the first two shots; the rest show the target after.
            let before: f32 = shots.iter().take(2).map(|s| s.secs).sum();
            self.ready_at = Some((id, now + Duration::from_secs_f32(before)));
        }
        if system {
            bridge.fly_to_body(subject.pos.body.0);
            self.in_system = true;
            self.at = None;
        }
        if !subject.line.is_empty()
            && let Some(log) = log.as_mut()
        {
            log.shot(world, subject.mood, subject.line.clone(), subject.kind);
        }
        let mut shots = shots.into_iter();
        if let Some(first) = shots.next() {
            self.queue.extend(shots);
            self.start_shot(first, world, bridge, log, now);
        }
    }

    /// Where the reaction shot looks: the nearest enemy of a battle, else nothing (a power's
    /// reaction stays on its target).
    fn reaction(&self, world: &World, subject: &Subject) -> Option<Pos> {
        if subject.kind != "battle" {
            return None;
        }
        let me = self.me;
        let near = |p: &Pos| {
            i64::from((p.x - subject.pos.x).abs()) + i64::from((p.y - subject.pos.y).abs())
        };
        world
            .entities()
            .filter(|e| e.owner != me && e.owner.0 != 0 && e.pos.body == subject.pos.body)
            .map(|e| e.pos)
            .filter(|p| p.face == subject.pos.face && near(p) > 6_000)
            .min_by_key(near)
    }

    /// Starts a shot: the camera is placed at once (a cut), the move begins, and the shot is
    /// logged. A shot in the system view only moves; the camera is where the flight took it.
    fn start_shot(
        &mut self,
        shot: Shot,
        world: &World,
        bridge: &RenderBridge,
        log: &mut Option<EventLog>,
        now: Instant,
    ) {
        let system = world.system_space(shot.pos.body).is_some();
        if !system {
            let at = surface_of(shot.pos);
            bridge.focus_surface(at);
            bridge.cut_to(shot.distance, Some(shot.heading));
            self.at = Some(at);
            self.distance = shot.distance / self.scale.max(1.0);
        }
        let (dolly, turn, pan) = shot.mv.rates(shot.distance, shot.secs);
        bridge.set_dolly_rate(Some(dolly).filter(|r| *r != 0.0));
        bridge.set_turn_rate(Some(turn).filter(|r| *r != 0.0));
        bridge.set_pan_rate(Some((pan, 0.0)).filter(|(r, _)| *r != 0.0));
        if let Some(log) = log.as_mut() {
            log.camera_event(
                world,
                &format!(
                    "start size={} move={} secs={:.1} subject={}",
                    shot.size.name(),
                    shot.mv.name(),
                    shot.secs,
                    shot.subject
                ),
            );
        }
        // What was really shown is what the next sequence must differ from.
        self.style.last_size = Some(shot.size);
        self.style.last_move = Some(shot.mv);
        self.shots_made += 1;
        self.run = Some(Run {
            until: now + Duration::from_secs_f32(shot.secs),
            started: now,
            shot,
        });
    }

    /// Ends the shot on show: the moves stop and the end is logged with the real length.
    fn end_shot(
        &mut self,
        world: &World,
        bridge: &RenderBridge,
        log: &mut Option<EventLog>,
        now: Instant,
    ) {
        bridge.set_dolly_rate(None);
        bridge.set_turn_rate(None);
        bridge.set_pan_rate(None);
        if let Some(run) = self.run.take()
            && let Some(log) = log.as_mut()
        {
            log.camera_event(
                world,
                &format!(
                    "end size={} move={} secs={:.1} subject={}",
                    run.shot.size.name(),
                    run.shot.mv.name(),
                    now.duration_since(run.started).as_secs_f32(),
                    run.shot.subject
                ),
            );
        }
    }

    /// The world views: a zoom out to the globe, the star system or the star map, held a moment,
    /// then back to the shot's distance. Returns whether a zoom is under way.
    fn zoom_turn(
        &mut self,
        world: &World,
        bridge: &RenderBridge,
        log: &mut Option<EventLog>,
        now: Instant,
    ) -> bool {
        if bridge.zoom_busy() {
            return true;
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
            Zoom::No => false,
            Zoom::Out => {
                self.zoom = Zoom::Hold(now + ZOOM_HOLD);
                true
            }
            Zoom::Hold(until) if now >= until => {
                self.start_zoom(self.distance, bridge, world, log);
                self.zoom = Zoom::In;
                true
            }
            Zoom::Hold(_) => true,
            Zoom::In => {
                self.zoom = Zoom::No;
                self.in_system = false;
                if let Some(at) = self.at {
                    bridge.focus_surface(at);
                }
                if let Some(log) = log.as_mut() {
                    log.camera_event(world, "end size=world move=zoom_in secs=0.0 subject=world");
                }
                false
            }
        }
    }

    /// Starts a zoom out to the world: the globe before the Fusion age, then the star system and
    /// the star map in turn; it says so as it goes.
    fn start_world(
        &mut self,
        ordinal: i64,
        world: &World,
        bridge: &RenderBridge,
        log: &mut Option<EventLog>,
    ) {
        let space = ordinal >= 9;
        let (target, line, subject) = match (space, self.zoom_outs % 2) {
            (true, 0) => (SYSTEM_VIEW, "Let's look at my star system.", "system"),
            (true, _) => (1.0e6, "Let's open the star map.", "star map"),
            _ => (1.0e6, "Let's see how the whole world looks.", "world"),
        };
        self.zoom_outs += 1;
        self.start_zoom(target, bridge, world, log);
        self.zoom = Zoom::Out;
        self.in_system = space;
        if let Some(log) = log.as_mut() {
            log.camera_event(
                world,
                &format!(
                    "start size=world move=zoom_out secs={:.1} subject={subject}",
                    ZOOM_HOLD.as_secs_f32()
                ),
            );
            log.shot(world, Mood::Excited, line.into(), subject);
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
        let target = if target < 1.0e4 {
            target.max(MIN_SHOT) * self.scale
        } else {
            target
        };
        if target < 1.0e4 && (target / from).ln().abs() < 0.10 {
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
        if let Some(alert) = world
            .alerts()
            .iter()
            .rfind(|a| a.player == self.me && matches!(a.kind, rom_sim::AlertKind::Attack { .. }))
        {
            out.push(Subject {
                kind: "battle",
                distance: 30.0,
                key: alert.tick / 600,
                pos: alert.pos,
                line: format!("They are attacking by the {}!", terrain(alert.pos)),
                mood: Mood::Alarmed,
                request: None,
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
                request: None,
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
                request: None,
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
                request: None,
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
                request: None,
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
                request: None,
            });
        }
        // Starships out in a star's plane: the fleet.
        if let Some(e) = world
            .entities()
            .filter(|e| {
                e.owner == self.me
                    && world.is_spacecraft_type(e.type_id)
                    && world.system_space(e.pos.body).is_some()
            })
            .max_by_key(|e| e.id.0)
        {
            out.push(Subject {
                kind: "fleet",
                distance: 26.0,
                key: u64::from(e.id.0),
                pos: e.pos,
                line: "My fleet crosses the star system.".into(),
                mood: Mood::Excited,
                request: None,
            });
        }
        // An ascended player's avatar on the ascended planet.
        if let Some(avatar) = world.avatar(self.me).and_then(|id| world.entity(id)) {
            out.push(Subject {
                kind: "avatar",
                distance: 22.0,
                key: u64::from(avatar.id.0),
                pos: avatar.pos,
                line: "Let's see how my avatar fares.".into(),
                mood: Mood::Neutral,
                request: None,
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
                request: None,
            });
        }
        out
    }
}

/// The shot a moment of the space ages and ascended play calls for, if it has a place: the words
/// are templates over the names the moment carries.
fn news_subject(
    world: &World,
    kind: &'static str,
    detail: &str,
    pos: Option<Pos>,
) -> Option<Subject> {
    let pos = pos?;
    let (shot, key, distance, line, mood) = match kind {
        "starship" => (
            "starship",
            world.tick(),
            26.0,
            format!("Watch my {}!", detail.trim_end_matches(" launched")),
            Mood::Excited,
        ),
        "jump" => (
            "jump",
            world.tick(),
            26.0,
            format!("My fleet makes its jump: {detail}."),
            Mood::Excited,
        ),
        "colony" => (
            "colony",
            world.tick(),
            30.0,
            format!("A new {detail}!"),
            Mood::Proud,
        ),
        "claim" => (
            "claim",
            world.tick(),
            26.0,
            format!("My ship holds the world: {detail}."),
            Mood::Proud,
        ),
        "avatar" if detail == "avatar fight" => (
            "avatar fight",
            world.tick() / 200,
            22.0,
            "My avatar is in a fight!".into(),
            Mood::Alarmed,
        ),
        "avatar" => (
            "avatar arrival",
            world.tick(),
            22.0,
            "This is my avatar on the ascended world.".into(),
            Mood::Neutral,
        ),
        "stellarator" => (
            "stellarator",
            world.tick(),
            24.0,
            format!("The stellarator is {detail}."),
            Mood::Excited,
        ),
        _ => return None,
    };
    Some(Subject {
        kind: shot,
        key,
        pos,
        line,
        mood,
        distance,
        request: None,
    })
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

    fn pos() -> Pos {
        Pos {
            body: BodyId(1),
            face: 0,
            x: 40_000,
            y: 40_000,
        }
    }

    /// Every kind of subject over a long session, told by the style.
    fn session() -> Vec<Vec<Shot>> {
        let mut style = Style::default();
        let kinds = [
            "city", "battle", "build", "power", "army", "capital", "starship", "build", "fleet",
            "avatar", "colony", "battle", "capital", "city",
        ];
        let plans: [&[Size]; 3] = [
            &[Size::Wide, Size::Medium, Size::Close],
            &[Size::Wide, Size::Medium, Size::Close, Size::Reaction],
            &[Size::Wide, Size::Medium],
        ];
        (0..60)
            .map(|i| {
                style.sequence(
                    plans[i % 3],
                    kinds[i % kinds.len()],
                    pos(),
                    Some(pos()),
                    40.0,
                )
            })
            .collect()
    }

    /// Shots last 4.5 to 7 seconds, 2.5 to 4.5 in action, about 5 on average; none passes 10.
    #[test]
    fn shots_are_short() {
        let shots: Vec<Shot> = session().into_iter().flatten().collect();
        let calm: Vec<f32> = shots
            .iter()
            .filter(|s| !is_action(s.subject))
            .map(|s| s.secs)
            .collect();
        assert!(calm.iter().all(|s| (4.5..=7.0).contains(s)), "{calm:?}");
        let mean = calm.iter().sum::<f32>() / calm.len() as f32;
        assert!((4.5..=6.0).contains(&mean), "mean {mean}");
        assert!(
            shots
                .iter()
                .filter(|s| is_action(s.subject))
                .all(|s| (2.5..=4.5).contains(&s.secs))
        );
        assert!(shots.iter().all(|s| s.secs <= 10.0));
    }

    /// Only a battle, a power or an ascension's moment cuts a sequence short.
    #[test]
    fn only_urgent_moments_cut_in() {
        for kind in ["battle", "power", "avatar fight", "avatar arrival"] {
            assert!(is_urgent(kind), "{kind}");
        }
        for kind in ["starship", "jump", "colony", "claim", "stellarator", "city"] {
            assert!(!is_urgent(kind), "{kind}");
        }
    }

    /// Every shot moves, never the same move twice running, and the moves are varied.
    #[test]
    fn moves_vary() {
        let shots: Vec<Shot> = session().into_iter().flatten().collect();
        for pair in shots.windows(2) {
            assert_ne!(pair[0].mv, pair[1].mv, "{:?} {:?}", pair[0], pair[1]);
        }
        for shot in &shots {
            let (dolly, turn, pan) = shot.mv.rates(shot.distance, shot.secs);
            assert!(
                dolly != 0.0 || turn != 0.0 || pan != 0.0,
                "{shot:?} stands still"
            );
        }
        let kinds: std::collections::BTreeSet<_> = shots.iter().map(|s| s.mv.name()).collect();
        assert!(kinds.len() >= 6, "{kinds:?}");
    }

    /// No two shots in a row have the same size, within a sequence or across two, and a
    /// sequence has two to four shots; the view turns from shot to shot.
    #[test]
    fn sizes_and_sides_alternate() {
        let sequences = session();
        assert!(sequences.iter().all(|s| (1..=4).contains(&s.len())));
        let shots: Vec<&Shot> = sequences.iter().flatten().collect();
        for pair in shots.windows(2) {
            assert_ne!(pair[0].size, pair[1].size, "{:?} {:?}", pair[0], pair[1]);
        }
        let turn = |a: f32, b: f32| {
            let d = (a - b).abs() % 360.0;
            d.min(360.0 - d)
        };
        for three in shots.windows(3) {
            assert!(turn(three[0].heading, three[1].heading) >= 40.0);
            assert!(turn(three[0].heading, three[2].heading) >= 40.0);
        }
        // Wide shots are farther than medium, medium than close.
        let first = &sequences[0];
        assert!(first[0].distance > first[1].distance && first[1].distance > first[2].distance);
    }

    /// The director finds the player's capital to show and starts its shots with cuts: the first
    /// look begins a shot, and it is logged as a camera event with its size and move.
    #[test]
    fn the_director_cuts_to_a_subject_and_logs_the_shot() {
        let (_, mut game) = crate::match_setup::universe_game_for_tests();
        for _ in 0..40 {
            game.world.step();
        }
        let world = &game.world;
        let me = crate::selection::PLAYER;
        let viewed = world.entities().find(|e| e.owner == me).unwrap().pos.body;
        let mut director = Director::new(me);
        assert!(
            director
                .subjects(world, viewed)
                .iter()
                .any(|s| s.kind == "capital")
        );
        let bridge = RenderBridge::detached();
        let path = std::env::temp_dir().join(format!("rom-director-{}.jsonl", std::process::id()));
        let mut log = Some(EventLog::open(&path, me).unwrap());
        director.turn(world, viewed, &bridge, &mut log);
        assert_eq!(director.shots_made, 1);
        let run = director.run.as_ref().expect("a shot is on show");
        assert!(run.shot.secs <= 7.0 && !director.queue.is_empty());
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(text.contains("\"kind\":\"camera\"") && text.contains("start size=wide move="));
    }

    /// A moment of the space ages with a place is a shot of it, in words from its own names; a
    /// moment without one is not.
    #[test]
    fn news_makes_shots() {
        let (_, game) = crate::match_setup::universe_game_for_tests();
        let world = &game.world;
        let me = crate::selection::PLAYER;
        let pos = world.entities().find(|e| e.owner == me).unwrap().pos;
        let shot = |kind, detail: &str, at| news_subject(world, kind, detail, at);
        let starship = shot("starship", "colony ship launched", Some(pos)).unwrap();
        assert_eq!(starship.line, "Watch my colony ship!");
        assert_eq!(starship.kind, "starship");
        assert!(
            shot("jump", "jump to Vega", Some(pos))
                .unwrap()
                .line
                .contains("Vega")
        );
        assert!(shot("colony", "colony on Kepler", Some(pos)).is_some());
        assert_eq!(
            shot("avatar", "avatar fight", Some(pos)).unwrap().mood,
            Mood::Alarmed
        );
        assert!(shot("starship", "x launched", None).is_none());
        assert!(shot("power", "terraform", Some(pos)).is_none());
    }

    /// A power's shot is told first; the order may be given after its first two shots, and the
    /// last two show the target after.
    #[test]
    fn a_power_shot_waits_for_the_camera() {
        let (_, mut game) = crate::match_setup::universe_game_for_tests();
        for _ in 0..40 {
            game.world.step();
        }
        let world = &game.world;
        let me = crate::selection::PLAYER;
        let pos = world.entities().find(|e| e.owner == me).unwrap().pos;
        let bridge = RenderBridge::detached();
        let mut director = Director::new(me);
        director.request(Request {
            id: 7,
            pos,
            line: "Here a new world will be born.".into(),
            mood: Mood::Excited,
        });
        assert!(!director.ready(7));
        let before = Instant::now();
        director.turn(world, pos.body, &bridge, &mut None);
        let (id, at) = director.ready_at.expect("the power's shot was told");
        assert_eq!(id, 7);
        let wait = at.duration_since(before).as_secs_f32();
        assert!((4.0..=8.0).contains(&wait), "{wait}");
        assert_eq!(director.queue.len(), 3, "four shots in all");
        assert!(!director.ready(7) && !director.ready(8));
    }
}
