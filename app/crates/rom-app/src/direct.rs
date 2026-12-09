// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Direct control of one unit (task 200), on the simulation thread: the person's steering
//! samples ([`Steer`], from the render thread) become the ordinary orders a click gives, through
//! the person's own order sink, at a few a second:
//!
//! - while a movement key is held, a `move` to a point a short way ahead in the travel direction,
//!   renewed when the direction turns or the unit nears the point; when the keys are let go, a
//!   `stop`;
//! - a press of the fire button: an `attack` on the enemy in the sights, else on the nearest
//!   enemy in a narrow cone around the aim within reach, else (for a weapon that can) an
//!   `attack_ground` at the point aimed at;
//! - the ability key: a `jump` toward the point aimed at, for a unit that can jump.
//!
//! An aircraft (phase B) flies instead: W opens its throttle and S closes it. With the throttle
//! open it keeps flying ahead where the view looks (renewed `move` orders, so the pointer
//! steers); closed, a `stop`, and it holds over its spot. The ability key lands it on the
//! ground in the sights (`land`), or takes it up again (`lift`); the land key (L) does the
//! landing alone and the take-off key (T) the take-off alone (task 230), each through the same
//! order.
//!
//! A spaceship in a star system's plane (task 201) flies the same way in the plane, W and S
//! its thrust; the ability key sends it to hold station at the planet, moon or rock in the
//! sights (`orbit`): a planet takes it into its orbit, which ends the session.
//!
//! Every order of a session waits [`ORDER_GAP`] ticks after the one before, so a session gives
//! at most [`ORDERS_PER_SECOND`] orders a game second. Nothing here touches the simulation: in a
//! network match the orders go to the server like clicks.

use rom_render::{DriveView, FlightPhase, HudDirect, Steer};
use rom_rules::{BodyKind, EntityClass};
use rom_sim::{Command, Entity, EntityId, PlayerId, Pos, Topology, World};

use crate::selection::OrderSink;

/// The key that takes control of the one selected unit, and hands it back.
pub const CONTROL_KEY: char = 'h';
/// The most orders a session gives in a game second.
pub const ORDERS_PER_SECOND: u64 = 5;
/// Least ticks between two orders of a session.
pub const ORDER_GAP: u64 = crate::sim_thread::TICKS_PER_SECOND as u64 / ORDERS_PER_SECOND;
/// The point a move order goes to is this many hundredths of a second of the unit's travel
/// ahead, within the bounds below (milli-tiles).
const AHEAD_CENTISECONDS: i64 = 160;
const AHEAD_MIN: i64 = 2_500;
const AHEAD_MAX: i64 = 9_000;
/// The same bounds for an aircraft, which flies farther between renewals.
const FLIGHT_AHEAD: (i64, i64) = (4_000, 16_000);
/// A held direction that turned farther than this from the last move order's renews the order:
/// the cosine, per mille (about 10°).
const RENEW_COSINE: i64 = 985;
/// The cone around the aim in which the nearest enemy is taken: its cosine, per mille (about
/// 12°).
const CONE_COSINE: i64 = 978;
/// Reach added to the weapon's range when the sights look for an enemy, milli-tiles: an attack
/// order walks the unit into range.
const REACH_SLACK: i64 = 2_500;

/// A move order given by the session: the direction it went and its point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Move {
    dir: (i64, i64),
    goal: Pos,
}

/// The simulation thread's side of direct control.
#[derive(Debug, Default)]
pub struct DirectControl {
    unit: Option<EntityId>,
    view: DriveView,
    steer: Option<Steer>,
    /// Fire presses and ability presses acted on.
    shots: u32,
    uses: u32,
    shot_due: bool,
    use_due: bool,
    /// Presses of the land and take-off keys acted on, and those not yet answered (task 230).
    lands: u32,
    lifts: u32,
    land_due: bool,
    lift_due: bool,
    /// When the session last gave an order.
    last_order: Option<u64>,
    moving: Option<Move>,
    /// An attack replaced the walk: the keys held then do not walk again until they change.
    engaged: Option<[bool; 4]>,
    /// What the last press came to, for the HUD.
    note: String,
    /// An aircraft's throttle is open: it flies ahead where the view looks.
    throttle: bool,
    /// W or S went down since the last turn: the throttle opens or closes.
    throttle_up: bool,
    throttle_down: bool,
    /// Its hit points and latest weapon readiness when last seen, and the ticks it was last
    /// seen hit and firing (task 207: for an edition's recoil and hit effects).
    seen: Option<(i64, u64)>,
    hit_tick: Option<u64>,
    fired_tick: Option<u64>,
}

/// What a turn of the session did.
#[derive(Debug, Default)]
pub struct Turned {
    /// Orders the sink took.
    pub given: Vec<Command>,
    /// A line for the event log: why a press did nothing, or why the session ended.
    pub notice: Option<String>,
}

fn is_enemy(world: &World, me: PlayerId, entity: &Entity) -> bool {
    let team_of = |id: PlayerId| world.players().find(|p| p.id == id).map(|p| p.team);
    entity.owner != me && entity.owner != PlayerId(0) && team_of(entity.owner) != team_of(me)
}

fn tag_id(world: &World, key: &str) -> Option<u32> {
    world
        .rules()
        .tags
        .values()
        .find(|t| t.key == key)
        .map(|t| t.id)
}

/// Integer square root of a non-negative value.
fn root(n: i64) -> i64 {
    (n.max(0) as u64).isqrt() as i64
}

/// `v` scaled to a length of 1000.
fn per_mille(v: (i64, i64)) -> Option<(i64, i64)> {
    let length = root(v.0 * v.0 + v.1 * v.1);
    (length > 0).then(|| (v.0 * 1000 / length, v.1 * 1000 / length))
}

/// The cosine of the angle between two vectors, per mille.
fn cosine(a: (i64, i64), b: (i64, i64)) -> i64 {
    let length = root(a.0 * a.0 + a.1 * a.1) * root(b.0 * b.0 + b.1 * b.1);
    if length == 0 {
        return 1000;
    }
    (a.0 * b.0 + a.1 * b.1) * 1000 / length
}

/// How the camera sits for `entity` under control, or `None` when the person may not take
/// control of it: an own unit that moves, not inside anything and not in orbit, either on a
/// planet (on its ground, or in its air for an aircraft) or, for a spacecraft, in a star
/// system's plane (task 201). From data: a spacecraft (a movement class that crosses space)
/// gets the space camera, an aircraft (a movement row that takes off) the flight camera, a unit
/// with the `biological` body tag is seen at its eyes, any other from behind.
pub fn view_for(world: &World, me: PlayerId, entity: &Entity) -> Option<DriveView> {
    let et = world.rules().entity_type(entity.type_id)?;
    let free = entity.owner == me
        && et.class == EntityClass::Unit
        && et.movement.is_some()
        && !entity.is_inside()
        && entity.container_id.is_none()
        && world.orbit(entity.id).is_none()
        && !world.airborne(entity.id)
        && world.surface(entity.pos.body).is_some();
    if !free {
        return None;
    }
    if world.is_spacecraft_type(entity.type_id) {
        let in_plane =
            world.system_space(entity.pos.body).is_some() && !world.is_orbit_bound(entity.type_id);
        return in_plane.then_some(DriveView::Space);
    }
    if world
        .body(entity.pos.body)
        .is_some_and(|b| b.kind == BodyKind::Star)
    {
        return None;
    }
    if world.is_aircraft_type(entity.type_id) {
        return Some(DriveView::Flight);
    }
    let biological = tag_id(world, "biological").is_some_and(|t| world.rules().has_tag(et.id, t));
    Some(if biological {
        DriveView::FirstPerson
    } else {
        DriveView::Chase
    })
}

impl DirectControl {
    /// The unit under control.
    pub fn unit(&self) -> Option<EntityId> {
        self.unit
    }

    /// Takes control of `id`, or says why not.
    pub fn enter(&mut self, world: &World, me: PlayerId, id: EntityId) -> Result<(), String> {
        let entity = world.entity(id).ok_or("That unit is gone")?;
        let view = view_for(world, me, entity).ok_or(
            "Direct control takes one own unit on a planet's ground or in its air, or a ship in a \
             system's space: select one and press H",
        )?;
        *self = Self {
            unit: Some(id),
            view,
            ..Self::default()
        };
        Ok(())
    }

    /// Hands the unit back: a unit walking for the session stops where it is; anything else it
    /// does (an attack) it goes on with, with its own automatic behaviour.
    pub fn leave(&mut self, sink: &mut OrderSink<'_>, me: PlayerId) -> Option<Command> {
        let unit = self.unit.take()?;
        let walking = self.moving.is_some();
        *self = Self::default();
        let stop = order(me, unit, "stop", None, None);
        (walking && sink.entity(unit).is_some() && sink.submit(stop.clone()).is_ok())
            .then_some(stop)
    }

    /// The event line when control begins: the keys in short.
    pub fn greeting(&self) -> &'static str {
        match self.view {
            DriveView::Flight => {
                "Direct control: W and S the throttle, the pointer steers, click fires; H or Esc \
                 hands it back"
            }
            DriveView::Space => {
                "Direct control: W and S the thrust, the pointer steers, click fires; H or Esc \
                 hands the ship back"
            }
            _ => {
                "Direct control: W A S D move, the pointer aims, click fires; H or Esc hands it \
                 back"
            }
        }
    }

    /// Takes a steering sample from the render thread.
    pub fn steer(&mut self, steer: Steer) {
        if self.unit.map(|u| u.0) != Some(steer.entity) {
            return;
        }
        if steer.shots != self.shots {
            self.shots = steer.shots;
            self.shot_due = true;
        }
        if steer.uses != self.uses {
            self.uses = steer.uses;
            self.use_due = true;
        }
        if steer.lands != self.lands {
            self.lands = steer.lands;
            self.land_due = true;
        }
        if steer.lifts != self.lifts {
            self.lifts = steer.lifts;
            self.lift_due = true;
        }
        let before = self.steer.as_ref().map_or([false; 4], |s| s.keys);
        self.throttle_up |= steer.keys[0] && !before[0];
        self.throttle_down |= steer.keys[1] && !before[1];
        self.steer = Some(steer);
    }

    /// One tick of the session, before the world steps: gives the order the input calls for,
    /// at most one every [`ORDER_GAP`] ticks; ends the session when the unit is lost.
    pub fn turn(&mut self, sink: &mut OrderSink<'_>, me: PlayerId) -> Turned {
        let mut turned = Turned::default();
        let Some(id) = self.unit else {
            return turned;
        };
        let Some(unit) = sink.entity(id).filter(|e| view_for(sink, me, e).is_some()) else {
            *self = Self::default();
            let why = match sink.entity(id) {
                None => "the unit is lost",
                Some(_) if sink.orbit(id).is_some() => "the ship is in orbit",
                Some(e) if e.container_id.is_some() || e.is_inside() => "the unit went aboard",
                Some(_) => "the unit left the places it can be steered in",
            };
            turned.notice = Some(format!("Direct control ended: {why}"));
            return turned;
        };
        let unit = unit.clone();
        let tick = sink.tick();
        self.watch(&unit, tick);
        if self.last_order.is_some_and(|at| tick < at + ORDER_GAP) {
            return turned;
        }
        let Some(steer) = self.steer.clone() else {
            return turned;
        };
        let flies = matches!(self.view, DriveView::Flight | DriveView::Space);
        let command = if self.shot_due {
            self.shot_due = false;
            match fire(sink, me, &unit, &steer, self.view) {
                Ok(command) => {
                    self.moving = None;
                    self.engaged = Some(steer.keys);
                    self.throttle = false;
                    Some(command)
                }
                Err(why) => {
                    turned.notice = Some(why);
                    None
                }
            }
        } else if self.use_due || self.land_due || self.lift_due {
            let used = if std::mem::take(&mut self.land_due) {
                land_order(sink, me, &unit, &steer, self.view)
            } else if std::mem::take(&mut self.lift_due) {
                lift_order(sink, me, &unit, self.view)
            } else {
                self.use_due = false;
                match self.view {
                    DriveView::Flight => flight_ability(sink, me, &unit, &steer),
                    DriveView::Space => space_ability(sink, me, &unit, &steer),
                    _ => ability(sink, me, &unit, &steer),
                }
            };
            match used {
                Ok(command) => {
                    self.moving = None;
                    self.engaged = Some(steer.keys);
                    self.throttle = false;
                    Some(command)
                }
                Err(why) => {
                    turned.notice = Some(why);
                    None
                }
            }
        } else if flies {
            self.fly(sink, me, &unit, &steer)
        } else {
            self.walk(sink, me, &unit, &steer)
        };
        if let Some(command) = command {
            self.note = describe(&command);
            if sink.submit(command.clone()).is_ok() {
                turned.given.push(command);
            }
            self.last_order = Some(tick);
        } else if let Some(notice) = &turned.notice {
            self.note.clone_from(notice);
        }
        turned
    }

    /// The walk the held keys ask for: a new move when the direction turned or the point is
    /// near, a stop when the keys were let go.
    fn walk(
        &mut self,
        world: &World,
        me: PlayerId,
        unit: &Entity,
        steer: &Steer,
    ) -> Option<Command> {
        if let Some(keys) = self.engaged {
            if keys == steer.keys {
                return None;
            }
            self.engaged = None;
        }
        let along = |sign: bool, v: (i32, i32)| {
            let s = i64::from(sign);
            (i64::from(v.0) * s, i64::from(v.1) * s)
        };
        let [ahead, back, left, right] = steer.keys;
        let (f, b) = (along(ahead, steer.forward), along(back, steer.forward));
        let (r, l) = (along(right, steer.right), along(left, steer.right));
        let wanted = per_mille((f.0 - b.0 + r.0 - l.0, f.1 - b.1 + r.1 - l.1));
        match wanted {
            // The sample is in another face's frame: the next one will be in the unit's.
            Some(_) if steer.face != unit.pos.face => None,
            Some(dir) => {
                let reach = look_ahead(world, unit);
                let renew = match &self.moving {
                    None => true,
                    Some(last) => {
                        cosine(last.dir, dir) < RENEW_COSINE
                            || world
                                .distance(unit.pos, last.goal)
                                .is_none_or(|d| (d as i64) < reach / 2)
                    }
                };
                if !renew {
                    return None;
                }
                let goal = world.offset(unit.pos, dir.0 * reach / 1000, dir.1 * reach / 1000);
                self.moving = Some(Move { dir, goal });
                Some(order(me, unit.id, "move", None, Some(goal)))
            }
            None => self
                .moving
                .take()
                .map(|_| order(me, unit.id, "stop", None, None)),
        }
    }

    /// An aircraft's flight, or a spaceship's in its system's plane: with the throttle open a new
    /// move ahead where the view looks when the view turned or the point is near; when it
    /// closes, a stop (the aircraft holds over its spot, the ship where it is). W opens the
    /// throttle and S closes it, as presses, not holds.
    fn fly(
        &mut self,
        world: &World,
        me: PlayerId,
        unit: &Entity,
        steer: &Steer,
    ) -> Option<Command> {
        if std::mem::take(&mut self.throttle_up) {
            self.throttle = true;
            self.engaged = None;
        }
        if std::mem::take(&mut self.throttle_down) {
            self.throttle = false;
        }
        if !self.throttle {
            return self
                .moving
                .take()
                .map(|_| order(me, unit.id, "stop", None, None));
        }
        if steer.face != unit.pos.face {
            return None;
        }
        let dir = per_mille((i64::from(steer.forward.0), i64::from(steer.forward.1)))?;
        let reach = look_ahead(world, unit);
        let renew = self.moving.is_none_or(|last| {
            cosine(last.dir, dir) < RENEW_COSINE
                || world
                    .distance(unit.pos, last.goal)
                    .is_none_or(|d| (d as i64) < reach / 2)
        });
        if !renew {
            return None;
        }
        let goal = within_plane(
            world,
            world.offset(unit.pos, dir.0 * reach / 1000, dir.1 * reach / 1000),
        );
        // At the rim of a system's plane: nothing more ahead.
        if world
            .distance(unit.pos, goal)
            .is_some_and(|d| (d as i64) < reach / 4)
        {
            return self
                .moving
                .take()
                .map(|_| order(me, unit.id, "stop", None, None));
        }
        self.moving = Some(Move { dir, goal });
        Some(order(me, unit.id, "move", None, Some(goal)))
    }

    /// Notes, before the world steps `tick`, whether the unit lost hit points or fired since the
    /// last look (a weapon's readiness moved later): both happened in the step before.
    fn watch(&mut self, unit: &Entity, tick: u64) {
        let ready = unit.cooldowns.values().copied().max().unwrap_or(0);
        if let Some((hp, last_ready)) = self.seen {
            if unit.hp < hp {
                self.hit_tick = Some(tick.saturating_sub(1));
            }
            if ready > last_ready {
                self.fired_tick = Some(tick.saturating_sub(1));
            }
        }
        self.seen = Some((unit.hp, ready));
    }

    /// The HUD of the session: the unit, its health and reload, what it does, the keys.
    pub fn hud(&self, world: &World, me: PlayerId) -> Option<HudDirect> {
        let unit = world.entity(self.unit?)?;
        let rules = world.rules();
        let faction = world
            .players()
            .find(|p| p.id == me)
            .map_or(rom_rules::DefId(0), |p| p.faction);
        let et = rules.entity_type(unit.type_id)?;
        let tick = world.tick();
        let reload_pct = et.weapons.iter().max_by_key(|w| (w.damage, w.id)).map(|w| {
            let ready = unit.cooldowns.get(&w.id).copied().unwrap_or(0);
            let left = ready.saturating_sub(tick);
            let full = w.cooldown_ticks.max(1) as u64;
            (100 - left.min(full) * 100 / full) as u32
        });
        let state = match unit.orders().front() {
            Some(o) if o.kind == "attack" => match o.target_entity.and_then(|t| world.entity(t)) {
                Some(t) => format!("Attacking {}", rules.display_name(t.type_id, faction)),
                None => "Attacking".into(),
            },
            Some(o) if o.kind == "attack_ground" => "Firing at the ground".into(),
            Some(o) if o.kind == "move" => "Moving".into(),
            Some(o) if o.kind == "jump" => "Jumping".into(),
            Some(o) if o.kind == "land" => "Landing".into(),
            Some(o) if o.kind == "lift" => "Taking off".into(),
            Some(o) if o.kind == "orbit" => "Holding station".into(),
            Some(_) => "Busy".into(),
            None if !self.note.is_empty() && self.note.starts_with("No") => self.note.clone(),
            None if world.is_aircraft_landed(unit.id) => "Landed".into(),
            None if self.view == DriveView::Flight => "Holding over its spot".into(),
            None => "Holding".into(),
        };
        let state = match (self.view, self.throttle) {
            (DriveView::Flight, true) => format!("{state}, throttle open"),
            (DriveView::Space, true) => format!("{state}, thrust on"),
            _ => state,
        };
        // Task 211: V (or the wheel past the nearest distance) switches to the pilot's view.
        let pilot = self.steer.as_ref().is_some_and(|s| s.pilot) && self.view.has_pilot_view();
        let camera = if pilot {
            "Left click: fire at the reticle    V or wheel out: chase camera"
        } else {
            "Left click: fire at the reticle    V or wheel in: pilot's view"
        };
        let mut hints = match self.view {
            DriveView::Flight => vec![
                "W: throttle open    S: throttle closed (hold)".to_owned(),
                "Pointer toward an edge, A D or Q E: steer".to_owned(),
                camera.to_owned(),
                "L: land where the reticle is    T: take off".to_owned(),
            ],
            DriveView::Space => vec![
                "W: thrust on    S: thrust off (hold)".to_owned(),
                "Pointer toward an edge, A D or Q E: steer".to_owned(),
                camera.to_owned(),
                "Space: hold station at the planet, moon or rock in the sights".to_owned(),
            ],
            _ => vec![
                "W A S D: move    Q E or the pointer toward an edge: turn".to_owned(),
                "Left click: fire at what the reticle is on    Wheel: camera distance".to_owned(),
            ],
        };
        if matches!(self.view, DriveView::FirstPerson | DriveView::Chase)
            && world.jump_range(unit.id) > 0
        {
            hints.push("Space: jump toward the reticle".into());
        }
        hints.push(if self.view == DriveView::Space {
            "H or Esc: hand the ship back".into()
        } else {
            "H or Esc: hand the unit back".into()
        });
        let flight = (self.view == DriveView::Flight).then(|| flight_phase(world, unit));
        Some(HudDirect {
            entity: unit.id.0,
            view: self.view,
            name: rules.display_name(unit.type_id, faction).to_owned(),
            hp: (unit.hp, unit.max_hp),
            reload_pct,
            state,
            hints,
            type_id: unit.type_id.0,
            fired_tick: self.fired_tick,
            hit_tick: self.hit_tick,
            pilot,
            flight,
        })
    }
}

fn order(
    me: PlayerId,
    executor: EntityId,
    kind: &str,
    target_entity: Option<EntityId>,
    target_pos: Option<Pos>,
) -> Command {
    Command {
        player: me,
        executor,
        kind: kind.into(),
        subject: None,
        target_entity,
        target_pos,
        queue: false,
        text: None,
        facing: None,
    }
}

fn describe(command: &Command) -> String {
    match command.kind.as_str() {
        "move" => "Moving",
        "stop" => "Holding",
        "attack" => "Attacking",
        "attack_ground" => "Firing at the ground",
        "jump" => "Jumping",
        "land" => "Landing",
        "lift" => "Taking off",
        "orbit" => "Holding station",
        _ => "",
    }
    .into()
}

/// `pos` kept inside the plane of a system (a flat surface), a tile short of its rim; any other
/// position as it is.
fn within_plane(world: &World, pos: Pos) -> Pos {
    let Some(Topology::Flat { width, height }) = world.surface(pos.body).map(|s| s.topology())
    else {
        return pos;
    };
    let keep = |v: i32, tiles: u32| {
        let most = (i64::from(tiles) * 1000 - 1000).max(1000);
        i64::from(v).clamp(1000, most) as i32
    };
    Pos {
        x: keep(pos.x, width),
        y: keep(pos.y, height),
        ..pos
    }
}

/// The point a move goes to: how far the unit travels in [`AHEAD_CENTISECONDS`], bounded.
fn look_ahead(world: &World, unit: &Entity) -> i64 {
    let speed = world
        .rules()
        .entity_type(unit.type_id)
        .and_then(|et| et.movement.as_ref())
        .map_or(0, |m| m.speed);
    let (least, most) =
        if world.is_aircraft_type(unit.type_id) || world.is_spacecraft_type(unit.type_id) {
            FLIGHT_AHEAD
        } else {
            (AHEAD_MIN, AHEAD_MAX)
        };
    (speed * AHEAD_CENTISECONDS / 100).clamp(least, most)
}

/// What an aircraft does about the ground: in the air, standing, or on its way up or down (the
/// order it follows tells a take-off from a landing; it is landing from the order on, as it flies
/// to its spot first).
fn flight_phase(world: &World, unit: &Entity) -> FlightPhase {
    let front = unit.orders().front().map(|o| o.kind.as_str());
    match (world.flight_climbed(unit.id), front) {
        (_, Some("land")) => FlightPhase::Landing,
        (None, _) => FlightPhase::Flying,
        (Some(0), None) => FlightPhase::Landed,
        (Some(_), _) => FlightPhase::TakingOff,
    }
}

/// A press of the land key (task 230): an aircraft in the air lands where [`flight_ability`]
/// would; anything else cannot.
fn land_order(
    world: &World,
    me: PlayerId,
    unit: &Entity,
    steer: &Steer,
    view: DriveView,
) -> Result<Command, String> {
    if view != DriveView::Flight {
        return Err("No landing for this unit".into());
    }
    if world.is_aircraft_landed(unit.id) {
        return Err("Already on the ground".into());
    }
    land_at(world, me, unit, steer)
}

/// A press of the take-off key (task 230): an aircraft on the ground takes off (`lift`).
fn lift_order(
    world: &World,
    me: PlayerId,
    unit: &Entity,
    view: DriveView,
) -> Result<Command, String> {
    if view != DriveView::Flight {
        return Err("No take-off for this unit".into());
    }
    if !world.is_grounded(unit.id) {
        return Err("Already in the air".into());
    }
    Ok(order(me, unit.id, "lift", None, None))
}

/// A press of the ability key on an aircraft: on or near the ground it takes off (`lift`); in
/// the air it lands on the ground in the sights, or straight ahead without ground in them.
fn flight_ability(
    world: &World,
    me: PlayerId,
    unit: &Entity,
    steer: &Steer,
) -> Result<Command, String> {
    if world.is_grounded(unit.id) {
        return Ok(order(me, unit.id, "lift", None, None));
    }
    land_at(world, me, unit, steer)
}

/// A `land` order on the ground in the sights, or straight ahead without ground in them.
fn land_at(world: &World, me: PlayerId, unit: &Entity, steer: &Steer) -> Result<Command, String> {
    let aimed = steer
        .aim_ground
        .and_then(|at| World::pos_of(at).ok())
        .map(|mut p| {
            p.body = unit.pos.body;
            p
        });
    let at = match aimed {
        Some(point) => point,
        None if steer.face == unit.pos.face => {
            let reach = look_ahead(world, unit);
            world.offset(
                unit.pos,
                i64::from(steer.forward.0) * reach / 1000,
                i64::from(steer.forward.1) * reach / 1000,
            )
        }
        None => return Err("No ground in the sights to land on".into()),
    };
    if world
        .landing_spot(Some(unit.id), unit.type_id, at)
        .is_none()
    {
        return Err("No room to land there".into());
    }
    Ok(order(me, unit.id, "land", None, Some(at)))
}

/// A press of the ability key on a spaceship (task 201): it holds station at the body in the
/// sights, else at the nearest one in the cone around the aim (an `orbit` order on the body's
/// marker); a planet takes it into its orbit.
fn space_ability(
    world: &World,
    me: PlayerId,
    unit: &Entity,
    steer: &Steer,
) -> Result<Command, String> {
    let system = world
        .system_space(unit.pos.body)
        .ok_or("No system's space here")?;
    let marker_of = |body: rom_sim::BodyId| {
        world.body_marker(body).filter(|m| {
            world
                .entity(*m)
                .is_some_and(|e| e.pos.body == unit.pos.body)
        })
    };
    let aimed = steer
        .aim_body
        .map(rom_sim::BodyId)
        .filter(|b| world.body(*b).is_some_and(|b| b.system == system))
        .and_then(marker_of);
    let aim = (i64::from(steer.aim.0), i64::from(steer.aim.1));
    let in_cone = || {
        world
            .bodies()
            .iter()
            .filter(|b| b.system == system && b.kind != BodyKind::Star)
            .filter_map(|b| {
                let marker = marker_of(b.id)?;
                let at = world.entity(marker)?.pos;
                let v = world.vector(unit.pos, at)?;
                let distance = world.distance(unit.pos, at)?;
                (cosine(v, aim) >= CONE_COSINE).then_some((distance, marker))
            })
            .min()
            .map(|(_, marker)| marker)
    };
    let marker = aimed
        .or_else(in_cone)
        .ok_or("No planet, moon or rock in the sights")?;
    Ok(order(me, unit.id, "orbit", Some(marker), None))
}

/// A press of the fire button: the enemy in the sights, else the nearest one in the cone around
/// the aim within reach, else the ground aimed at for a weapon that fires at the ground (not in
/// space, which has no ground).
fn fire(
    world: &World,
    me: PlayerId,
    unit: &Entity,
    steer: &Steer,
    view: DriveView,
) -> Result<Command, String> {
    let et = world
        .rules()
        .entity_type(unit.type_id)
        .ok_or("No such unit")?;
    let Some(range) = et.weapons.iter().map(|w| w.range_max).max() else {
        return Err("No weapon to fire".into());
    };
    // A fast unit (an aircraft) looks as far as it travels between renewals.
    let reach = range + REACH_SLACK.max(look_ahead(world, unit));
    let enemy = |id: EntityId| {
        world
            .entity(id)
            .filter(|e| is_enemy(world, me, e))
            .map(|e| e.id)
    };
    if let Some(target) = steer.aim_entity.map(EntityId).and_then(enemy) {
        return Ok(order(me, unit.id, "attack", Some(target), None));
    }
    let aim = (i64::from(steer.aim.0), i64::from(steer.aim.1));
    if steer.face == unit.pos.face {
        let seen: std::collections::BTreeSet<EntityId> = world
            .visible_entities(me)
            .into_iter()
            .filter_map(|s| match s {
                rom_sim::Sighting::Live(e) => Some(e.id),
                rom_sim::Sighting::Remembered(_) => None,
            })
            .collect();
        let nearest = world
            .entities_in_radius(unit.pos, reach.clamp(0, i64::from(u32::MAX)) as u32)
            .into_iter()
            .filter(|id| seen.contains(id))
            .filter_map(enemy)
            .filter_map(|id| {
                let e = world.entity(id)?;
                let v = world.vector(unit.pos, e.pos)?;
                let distance = world.distance(unit.pos, e.pos).unwrap_or(u64::MAX);
                (cosine(v, aim) >= CONE_COSINE).then_some((distance, id))
            })
            .min();
        if let Some((_, target)) = nearest {
            return Ok(order(me, unit.id, "attack", Some(target), None));
        }
    }
    if view != DriveView::Space
        && world.attacks_ground(unit.type_id)
        && let Some(at) = steer.aim_ground
        && let Ok(mut point) = World::pos_of(at)
    {
        point.body = unit.pos.body;
        if world
            .distance(unit.pos, point)
            .is_some_and(|d| d as i64 <= range)
        {
            return Ok(order(me, unit.id, "attack_ground", None, Some(point)));
        }
    }
    Err("No enemy in the sights".into())
}

/// A press of the ability key: a jump toward the point aimed at, as far as the unit jumps.
fn ability(world: &World, me: PlayerId, unit: &Entity, steer: &Steer) -> Result<Command, String> {
    let range = world.jump_range(unit.id);
    if range <= 0 {
        return Err("No ability to use".into());
    }
    let wait = world.jump_cooldown_left(unit.id);
    if wait > 0 {
        return Err(format!(
            "Not ready to jump for {} s",
            wait.div_ceil(u64::from(crate::sim_thread::TICKS_PER_SECOND))
        ));
    }
    let aimed = steer
        .aim_ground
        .and_then(|at| World::pos_of(at).ok())
        .map(|mut p| {
            p.body = unit.pos.body;
            p
        })
        .filter(|p| {
            world
                .distance(unit.pos, *p)
                .is_some_and(|d| d as i64 <= range)
        });
    let goal = match aimed {
        Some(point) => point,
        None => {
            if steer.face != unit.pos.face {
                return Err("No ground in the sights".into());
            }
            let reach = range * 9 / 10;
            world.offset(
                unit.pos,
                i64::from(steer.aim.0) * reach / 1000,
                i64::from(steer.aim.1) * reach / 1000,
            )
        }
    };
    Ok(order(me, unit.id, "jump", None, Some(goal)))
}

#[cfg(test)]
mod tests;
