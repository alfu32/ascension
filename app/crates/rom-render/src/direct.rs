// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Direct control of one unit (task 200), on the render thread: the camera at the eyes of the
//! unit or behind it, the pointer and keys that steer it, and the [`Steer`] samples sent to the
//! simulation thread. Nothing here gives an order: the simulation thread turns the samples into
//! the ordinary orders a click gives (move, stop, attack), at a few a second.
//!
//! A spaceship in a star system's plane (task 201) is chased by the system camera instead of the
//! planet camera: [`DriveCamera::pose_space`] places a copy of the zoom camera behind the ship
//! (the zoom camera itself never moves meanwhile), and the samples are framed in the system's
//! plane.
//!
//! The pointer steers by where it stands, not by how far it moved (the window cannot hold the
//! pointer): outside a small zone around the centre of the picture the view turns toward it,
//! faster the farther out it is. The reticle is drawn where the pointer is, and that is where
//! the unit aims.

use std::time::{Duration, Instant};

use rom_geo::SurfacePos;

use crate::camera::{InputEvent, Key, PointerButton};
use crate::entities::{EntityView, pick_frame};
use crate::globe::Globe;
use crate::hud_layout::HudLayout;
use crate::orbit::{MIN_DISTANCE, OrbitCamera, Pose};
use crate::pick::{PickContext, PickEvent, View};
use crate::space::{ShipPoint, ShipView, SpaceSnapshot, frame_dir_to_plane, ship_frame_pos};
use crate::terrain::{cross, normalize};
use crate::universe::PlacedBody;
use crate::zoom::{SpaceView, Target, ZoomCamera};

/// Share of the half-width around the centre of the picture where the pointer does not turn
/// the view.
const DEAD_ZONE: f32 = 0.14;
/// Turn rate with the pointer at the edge of the window, radians a second.
const POINTER_TURN: f32 = 2.4;
/// Turn rate of the turn keys (Q, E), radians a second.
const KEY_TURN: f32 = 1.8;
/// Least time between two samples that only carry a turned view or a moved aim.
const SEND_EVERY: Duration = Duration::from_millis(100);
/// Cosine of the turn of the view or the aim after which a new sample is due (about 2°).
const TURNED: f32 = 0.9994;
/// Aim on the ground that moved this far (milli-tiles) makes a new sample due.
const AIM_MOVED: i64 = 500;
/// Time constant of the camera's glide after the unit, seconds: it follows without jitter.
const GLIDE: f32 = 0.09;
/// The eye never goes lower than this above the ground under it, tiles.
const EYE_CLEARANCE: f32 = 0.3;
/// Wheel zoom of the chase camera: the least and the largest factor.
const ZOOM_RANGE: (f32, f32) = (0.6, 2.5);
/// How far behind a spaceship the chase camera sits, in system units (task 201). The system's
/// plane is drawn far larger than the ships in it, so the distance follows the plane, not the
/// ship: the ship crosses about half of it a second at a frigate's speed.
const SPACE_REACH: f32 = 300.0;
/// The least length a chased spaceship is drawn, as a share of the picture's height: drawn at
/// its true size at the chase distance, it would be a few pixels long.
pub const SPACE_SHIP_SHARE: f32 = 0.16;
/// A move of the chase camera's eye farther than this many of its distances is a jump (a ship
/// leaving a body's neighbourhood is drawn elsewhere at once): followed without a glide.
const SPACE_JUMP: f32 = 4.0;
/// The plane's normal in the system frame.
const PLANE_UP: [f32; 3] = [0.0, 1.0, 0.0];

/// How the camera sits for the unit under control; the simulation thread chooses it from the
/// unit's data (its body tag, its movement class).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DriveView {
    /// At eye height, a little behind (a soldier, a rider).
    #[default]
    FirstPerson,
    /// Behind and above (a vehicle, a ship at sea).
    Chase,
    /// Farther behind and above (an aircraft).
    Flight,
    /// Behind and above a spaceship in a star system's plane, in the system view (task 201).
    Space,
}

/// The unit under direct control, as the HUD shows it (task 200).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HudDirect {
    /// Entity id of the unit.
    pub entity: u32,
    /// How the camera sits.
    pub view: DriveView,
    /// Display name.
    pub name: String,
    /// Current and maximum hit points.
    pub hp: (i64, i64),
    /// How far its main weapon has reloaded, in percent; `None` without a weapon.
    pub reload_pct: Option<u32>,
    /// What it does now ("Moving", "Attacking Rifleman", …).
    pub state: String,
    /// The keys, one line each.
    pub hints: Vec<String>,
    /// Its entity type: its definition id in the rules (task 207).
    pub type_id: u32,
    /// The tick it last fired in, as the simulation thread saw it; `None` if not seen to fire.
    pub fired_tick: Option<u64>,
    /// The tick its hit points last fell in; `None` if not seen hit.
    pub hit_tick: Option<u64>,
}

/// What the person steers the unit under control with (task 200): sent by the render thread
/// whenever a key or button changes, and a few times a second while the view turns. Vectors are
/// in the local frame of `face` at the unit (x east, y south along the face), per mille; for a
/// spaceship, in its system's plane (x east, y south, face 0).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Steer {
    /// The unit under control.
    pub entity: u32,
    /// The face whose frame the vectors use (the unit's, as drawn).
    pub face: u8,
    /// The view's forward along the ground.
    pub forward: (i32, i32),
    /// The view's right along the ground.
    pub right: (i32, i32),
    /// Movement keys held: forward, back, left, right.
    pub keys: [bool; 4],
    /// Where the reticle points along the ground.
    pub aim: (i32, i32),
    /// The entity under the reticle, never the unit itself.
    pub aim_entity: Option<u32>,
    /// The ground under the reticle.
    pub aim_ground: Option<SurfacePos>,
    /// The body of a star system under the reticle (a planet, a moon, a rock), for a spaceship
    /// (task 201); its universe id.
    pub aim_body: Option<u32>,
    /// Presses of the fire button in this session so far.
    pub shots: u32,
    /// Presses of the ability key in this session so far.
    pub uses: u32,
}

#[derive(Debug)]
struct Session {
    entity: u32,
    view: DriveView,
    /// The view's forward along the ground, in the render frame; set from the unit's facing on
    /// the first frame it is drawn.
    forward: Option<[f32; 3]>,
    /// The camera as shown, gliding after the wanted one.
    pose: Option<Pose>,
    /// The unit's face and its local axes there, from the last frame.
    face: u8,
    axes: ([f32; 3], [f32; 3], [f32; 3]),
    /// Direction from the planet centre to the unit.
    dir: [f32; 3],
}

/// A spaceship under control in its system's plane (task 201): its track in the space
/// snapshots and where the chase camera drew it.
#[derive(Debug, Default)]
struct SpaceTrack {
    /// The two newest places of the ship the space snapshots gave, with their ticks.
    previous: Option<(u64, ShipView)>,
    latest: Option<(u64, ShipView)>,
    /// The bodies of the ship's system as placed (an id), when the zoom camera holds another.
    placed: Option<(u32, Vec<PlacedBody>)>,
    /// The ship as drawn this frame, its place in the system frame and its system's outermost
    /// orbit.
    drawn: Option<(ShipView, [f32; 3], f32)>,
    /// The system it is in (an index of the scene's systems) and the chase view, last frame.
    view: Option<(usize, SpaceView)>,
}

/// The render thread's side of direct control.
#[derive(Debug)]
pub(crate) struct DriveCamera {
    session: Option<Session>,
    pointer: Option<(f32, f32)>,
    keys: [bool; 4],
    turn: [bool; 2],
    shots: u32,
    uses: u32,
    zoom: f32,
    sent: Option<(Instant, Steer)>,
    aim_entity: Option<u32>,
    track: SpaceTrack,
}

impl Default for DriveCamera {
    fn default() -> Self {
        Self {
            session: None,
            pointer: None,
            keys: [false; 4],
            turn: [false; 2],
            shots: 0,
            uses: 0,
            zoom: 1.0,
            sent: None,
            aim_entity: None,
            track: SpaceTrack::default(),
        }
    }
}

/// A session began or ended this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Began,
    Ended,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    a.map(|c| c * s)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// `v` along the ground at `up`, made unit; `None` when it stands straight up or down.
fn along_ground(v: [f32; 3], up: [f32; 3]) -> Option<[f32; 3]> {
    let flat = sub(v, scale(up, dot(v, up)));
    (dot(flat, flat) > 1e-10).then(|| normalize(flat))
}

/// A render-frame vector along the ground in a face's local frame, per mille.
fn local(v: [f32; 3], ex: [f32; 3], ey: [f32; 3]) -> (i32, i32) {
    let (x, y) = (dot(v, ex), dot(v, ey));
    let length = (x * x + y * y).sqrt().max(1e-6);
    (
        (x / length * 1000.0).round() as i32,
        (y / length * 1000.0).round() as i32,
    )
}

fn cosine(a: (i32, i32), b: (i32, i32)) -> f32 {
    let dot = (a.0 * b.0 + a.1 * b.1) as f32;
    let length = ((a.0 * a.0 + a.1 * a.1) as f32 * (b.0 * b.0 + b.1 * b.1) as f32).sqrt();
    if length <= 0.0 { 1.0 } else { dot / length }
}

/// The turn the pointer asks for at canvas x `x` of a canvas `width` wide, from -1 (full left)
/// to 1 (full right): nothing inside the dead zone, rising to full at the edge.
pub fn pointer_turn(x: f32, width: f32) -> f32 {
    let half = (width / 2.0).max(1.0);
    let off = ((x - half) / half).clamp(-1.0, 1.0);
    let beyond = ((off.abs() - DEAD_ZONE) / (1.0 - DEAD_ZONE)).max(0.0);
    off.signum() * beyond.powf(1.5)
}

impl DriveCamera {
    /// Whether a unit is under control.
    pub(crate) fn active(&self) -> bool {
        self.session.is_some()
    }

    /// Whether the unit under control is a spaceship, chased in the system view (task 201).
    pub(crate) fn in_space(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.view == DriveView::Space)
    }

    /// The turn asked for now, radians a second: the turn keys (and A and D in flight and in
    /// space, where W and S are the throttle) and the pointer toward a side of the picture.
    fn turn_rate(&self, canvas: &HudLayout) -> f32 {
        let steers = self
            .session
            .as_ref()
            .is_some_and(|s| matches!(s.view, DriveView::Flight | DriveView::Space));
        let right = self.turn[1] || (steers && self.keys[3]);
        let left = self.turn[0] || (steers && self.keys[2]);
        let keys = f32::from(right) - f32::from(left);
        let pointer = self
            .pointer
            .map_or(0.0, |(x, _)| pointer_turn(x, canvas.width));
        KEY_TURN * keys + POINTER_TURN * pointer
    }

    /// Starts or ends the session the HUD snapshot names.
    pub(crate) fn sync(&mut self, direct: Option<&HudDirect>) -> Option<Change> {
        match (direct, &mut self.session) {
            (None, None) => None,
            (None, Some(_)) => {
                *self = Self {
                    pointer: self.pointer,
                    zoom: self.zoom,
                    ..Self::default()
                };
                Some(Change::Ended)
            }
            (Some(d), Some(session)) if session.entity == d.entity => {
                session.view = d.view;
                None
            }
            (Some(d), _) => {
                let began = self.session.is_none();
                *self = Self {
                    pointer: self.pointer,
                    zoom: self.zoom,
                    session: Some(Session {
                        entity: d.entity,
                        view: d.view,
                        forward: None,
                        pose: None,
                        face: 0,
                        axes: ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
                        dir: [0.0, 1.0, 0.0],
                    }),
                    ..Self::default()
                };
                began.then_some(Change::Began)
            }
        }
    }

    /// Takes one input event while a unit is under control; returns the pick it passes on to
    /// the simulation thread (a letter key, Escape).
    pub(crate) fn input(&mut self, event: InputEvent) -> Option<PickEvent> {
        match event {
            InputEvent::PointerMoved { x, y } => self.pointer = Some((x, y)),
            InputEvent::PointerLeft => self.pointer = None,
            InputEvent::ButtonDown {
                button: PointerButton::Left,
                x,
                y,
                ..
            } => {
                self.pointer = Some((x, y));
                self.shots += 1;
            }
            InputEvent::KeyDown(key) | InputEvent::KeyUp(key) => {
                let down = matches!(event, InputEvent::KeyDown(_));
                match key {
                    Key::PanForward | Key::FlyUp => self.keys[0] = down,
                    Key::PanBack | Key::FlyDown => self.keys[1] = down,
                    Key::PanLeft => self.keys[2] = down,
                    Key::PanRight => self.keys[3] = down,
                    Key::TurnLeft => self.turn[0] = down,
                    Key::TurnRight => self.turn[1] = down,
                    Key::DriveUse if down => self.uses += 1,
                    _ => {}
                }
            }
            InputEvent::Wheel { steps } | InputEvent::TurnWheel { steps } => {
                self.zoom = (self.zoom * 0.9_f32.powf(steps)).clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
            }
            InputEvent::ReleaseAll => {
                self.keys = [false; 4];
                self.turn = [false; 2];
            }
            InputEvent::Hotkey { ch, mods } => {
                return Some(PickEvent::Hotkey {
                    ch,
                    modifiers: mods,
                });
            }
            InputEvent::Escape => return Some(PickEvent::Escape),
            InputEvent::ButtonDown { .. } | InputEvent::ButtonUp { .. } => {}
            InputEvent::PointAt { .. } => {}
        }
        None
    }

    /// Where the reticle is, in canvas pixels: at the pointer, kept inside the picture of the
    /// world; at the centre of that picture without a pointer.
    pub(crate) fn reticle(&self, canvas: &HudLayout, hud_visible: bool) -> Option<(f32, f32)> {
        self.session.as_ref()?;
        let area = if hud_visible {
            canvas.world_area()
        } else {
            crate::hud_layout::Rect::new(0.0, 0.0, canvas.width, canvas.height)
        };
        let centre = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        Some(match self.pointer {
            Some((x, y)) => (
                x.clamp(area.x, area.x + area.w),
                y.clamp(area.y + 4.0, area.y + area.h - 4.0),
            ),
            None => centre,
        })
    }

    /// Turns the view for `seconds` and places the camera at the unit: the planet camera
    /// `base` with a free pose, or `None` when no unit is under control or it is not drawn yet.
    pub(crate) fn pose(
        &mut self,
        base: &OrbitCamera,
        seconds: f32,
        entities: &[EntityView],
        globe: &Globe,
        canvas: &HudLayout,
    ) -> Option<OrbitCamera> {
        let rate = self.turn_rate(canvas);
        let zoom = self.zoom;
        let session = self
            .session
            .as_mut()
            .filter(|s| s.view != DriveView::Space)?;
        let Ok(index) = entities.binary_search_by_key(&session.entity, |e| e.id) else {
            // Not drawn this frame: keep the last picture.
            return session.pose.map(|pose| posed(base, pose, session.dir));
        };
        let view = &entities[index];
        let frame = globe.ground_frame(view.face, view.x, view.y);
        let up = frame.up;
        let (centre, _, size) = pick_frame(view, globe);
        let foot = sub(centre, scale(up, size[1] / 2.0));
        let facing = crate::entities::heading_of(&frame, view.facing_deg);
        let mut forward = session
            .forward
            .and_then(|f| along_ground(f, up))
            .or_else(|| along_ground(facing, up))
            .unwrap_or(frame.ex);
        if rate != 0.0 {
            let right = normalize(cross(forward, up));
            let (sin, cos) = (rate * seconds).sin_cos();
            forward = normalize(add(scale(forward, cos), scale(right, sin)));
        }
        session.forward = Some(forward);
        session.face = view.face;
        session.axes = (frame.ex, up, frame.ey);
        session.dir = normalize(foot);
        let height = size[1].max(0.2);
        let extent = size[0].max(size[1]).max(size[2]).max(0.3);
        let (eye, target, glide) = match session.view {
            DriveView::FirstPerson => {
                let eye = add(
                    add(foot, scale(up, height * 0.92 + 0.08)),
                    scale(forward, -(0.15 + extent * 0.15)),
                );
                let target = add(add(eye, scale(forward, 10.0)), scale(up, -0.9));
                (eye, target, GLIDE * 0.5)
            }
            DriveView::Chase | DriveView::Flight | DriveView::Space => {
                let reach = if session.view == DriveView::Flight {
                    3.0 * extent + 5.0
                } else {
                    2.2 * extent + 2.6
                } * zoom;
                let eye = add(
                    add(foot, scale(up, height + 0.38 * reach)),
                    scale(forward, -reach),
                );
                // The view looks a little down past the unit, so it stands below the middle of
                // the picture and the reticle in the middle points ahead of it.
                let target = add(
                    add(foot, scale(up, height * 0.55 - 0.05 * reach)),
                    scale(forward, 1.0 + 0.5 * reach),
                );
                (eye, target, GLIDE)
            }
        };
        let eye = above_ground(eye, globe);
        let wanted = Pose {
            eye,
            target,
            up: session.dir,
        };
        let shown = match session.pose {
            // A jump (a new session, a teleport) is not glided.
            Some(last) if dot(sub(last.eye, eye), sub(last.eye, eye)) < 400.0 => {
                let t = 1.0 - (-seconds / glide).exp();
                Pose {
                    eye: above_ground(mix(last.eye, eye, t), globe),
                    target: mix(last.target, target, t),
                    up: session.dir,
                }
            }
            _ => wanted,
        };
        session.pose = Some(shown);
        Some(posed(base, shown, session.dir))
    }

    /// The sample for the simulation thread, when one is due: at once when a key or button
    /// changed, else at most every [`SEND_EVERY`] when the view or the aim turned. `ctx` is the
    /// picture as drawn this frame.
    pub(crate) fn sample(
        &mut self,
        now: Instant,
        ctx: &PickContext,
        canvas: &HudLayout,
        hud_visible: bool,
    ) -> Option<PickEvent> {
        let session = self.session.as_ref()?;
        let forward = session.forward?;
        let (ex, up, ey) = session.axes;
        let right = normalize(cross(forward, up));
        let (px, py) = self.reticle(canvas, hud_visible)?;
        // The unit itself never stands in its own sights.
        let others: Vec<EntityView> = ctx
            .entities
            .iter()
            .filter(|e| e.id != session.entity)
            .copied()
            .collect();
        let sights = PickContext {
            entities: &others,
            ..*ctx
        };
        let aim_entity = sights.entity_at(px, py);
        let aim_ground = sights.ground_hit(px, py).map(|(_, pos)| pos);
        let aim = along_ground(ctx.view.ray(px, py), up).unwrap_or(forward);
        self.aim_entity = aim_entity;
        let steer = Steer {
            entity: session.entity,
            face: session.face,
            forward: local(forward, ex, ey),
            right: local(right, ex, ey),
            keys: self.keys,
            aim: local(aim, ex, ey),
            aim_entity,
            aim_ground,
            aim_body: None,
            shots: self.shots,
            uses: self.uses,
        };
        self.send(now, steer)
    }

    /// `steer` as the sample for the simulation thread, when it is due: at once when a key or
    /// button changed, else at most every [`SEND_EVERY`] when the view or the aim turned.
    fn send(&mut self, now: Instant, steer: Steer) -> Option<PickEvent> {
        let due = match &self.sent {
            None => true,
            Some((at, last)) => {
                let pressed =
                    last.keys != steer.keys || last.shots != steer.shots || last.uses != steer.uses;
                let moved = last.face != steer.face
                    || cosine(last.forward, steer.forward) < TURNED
                    || cosine(last.aim, steer.aim) < TURNED
                    || last.aim_entity != steer.aim_entity
                    || last.aim_body != steer.aim_body
                    || match (last.aim_ground, steer.aim_ground) {
                        (Some(a), Some(b)) => {
                            a.face != b.face
                                || (a.x - b.x).abs() > AIM_MOVED
                                || (a.y - b.y).abs() > AIM_MOVED
                        }
                        (a, b) => a.is_some() != b.is_some(),
                    };
                pressed || (moved && now.duration_since(*at) >= SEND_EVERY)
            }
        };
        if !due {
            return None;
        }
        self.sent = Some((now, steer.clone()));
        Some(PickEvent::Steer(Box::new(steer)))
    }

    /// Turns the view for `seconds` and places the system camera behind the spaceship under
    /// control (task 201): a copy of `zoom` anchored to the ship's system and looking from behind
    /// and above it, or `None` when no spaceship is under control or it is not in `space` yet.
    /// The ship is drawn where it is at `render_tick`, between the two newest snapshots.
    pub(crate) fn pose_space(
        &mut self,
        zoom: &ZoomCamera,
        space: &SpaceSnapshot,
        seconds: f32,
        render_tick: f64,
        canvas: &HudLayout,
    ) -> Option<ZoomCamera> {
        let rate = self.turn_rate(canvas);
        let factor = self.zoom;
        let session = self
            .session
            .as_mut()
            .filter(|s| s.view == DriveView::Space)?;
        let track = &mut self.track;
        if let Ok(index) = space.ships.binary_search_by_key(&session.entity, |s| s.id)
            && track.latest.as_ref().is_none_or(|(t, _)| *t != space.tick)
        {
            track.previous = track.latest.take();
            track.latest = Some((space.tick, space.ships[index]));
        }
        let (tick, latest) = track.latest?;
        // Not in this snapshot (between two systems): the last picture holds.
        if space
            .ships
            .binary_search_by_key(&session.entity, |s| s.id)
            .is_err()
        {
            let (system, view) = track.view?;
            let placed = track.placed.as_ref().map(|(_, p)| p.as_slice());
            return Some(zoom.chased(system, placed, view));
        }
        let ship = match &track.previous {
            Some((before_tick, before))
                if *before_tick < tick
                    && before.system == latest.system
                    && before.body == latest.body =>
            {
                let span = (tick - before_tick) as f64;
                let t = ((render_tick - *before_tick as f64) / span).clamp(0.0, 1.0) as f32;
                let turn =
                    (latest.facing_deg - before.facing_deg + 540.0).rem_euclid(360.0) - 180.0;
                ShipView {
                    x: before.x + (latest.x - before.x) * t,
                    y: before.y + (latest.y - before.y) * t,
                    facing_deg: before.facing_deg + turn * t,
                    ..latest
                }
            }
            _ => latest,
        };
        let scene = zoom.scene();
        let system = scene.system_index(ship.system)?;
        if system == zoom.system() {
            track.placed = None;
        } else if track
            .placed
            .as_ref()
            .is_none_or(|(id, _)| *id != ship.system)
        {
            track.placed = Some((ship.system, scene.place_system(ship.system)));
        }
        let placed = track
            .placed
            .as_ref()
            .map_or(zoom.placed(), |(_, p)| p.as_slice());
        let outermost = scene.system_outermost(ship.system);
        let at = ship_frame_pos(scene, placed, outermost, &ship);
        let theta = ship.facing_deg.to_radians();
        let facing = [theta.cos(), 0.0, theta.sin()];
        let mut forward = session
            .forward
            .and_then(|f| along_ground(f, PLANE_UP))
            .unwrap_or(facing);
        if rate != 0.0 {
            let right = normalize(cross(forward, PLANE_UP));
            let (sin, cos) = (rate * seconds).sin_cos();
            forward = normalize(add(scale(forward, cos), scale(right, sin)));
        }
        session.forward = Some(forward);
        session.face = 0;
        session.axes = ([1.0, 0.0, 0.0], PLANE_UP, [0.0, 0.0, 1.0]);
        let reach = SPACE_REACH * factor;
        let eye = add(
            add(at, scale(PLANE_UP, 0.36 * reach)),
            scale(forward, -reach),
        );
        // A little down past the ship, so it stands below the middle of the picture.
        let target = add(
            add(at, scale(PLANE_UP, -0.04 * reach)),
            scale(forward, 0.6 * reach),
        );
        let shown = match session.pose {
            Some(last)
                if dot(sub(last.eye, eye), sub(last.eye, eye)) < (SPACE_JUMP * reach).powi(2) =>
            {
                let t = 1.0 - (-seconds / GLIDE).exp();
                Pose {
                    eye: mix(last.eye, eye, t),
                    target: mix(last.target, target, t),
                    up: PLANE_UP,
                }
            }
            _ => Pose {
                eye,
                target,
                up: PLANE_UP,
            },
        };
        session.pose = Some(shown);
        let distance = dot(sub(shown.target, shown.eye), sub(shown.target, shown.eye)).sqrt();
        let view = SpaceView {
            eye: shown.eye,
            target: shown.target,
            up: PLANE_UP,
            near: (distance * 0.02).max(0.05),
            far: distance + crate::universe::SYSTEM_RADIUS * 3.0,
        };
        track.drawn = Some((ship, at, outermost));
        track.view = Some((system, view));
        let placed = track.placed.as_ref().map(|(_, p)| p.as_slice());
        Some(zoom.chased(system, placed, view))
    }

    /// The spaceship under control as it is drawn this frame (task 201), for the space snapshot
    /// the picture is drawn from: between its two newest places.
    pub(crate) fn drawn_ship(&self) -> Option<&ShipView> {
        self.session
            .as_ref()
            .filter(|s| s.view == DriveView::Space)?;
        self.track.drawn.as_ref().map(|(ship, _, _)| ship)
    }

    /// The sample for the simulation thread in space (task 201), when one is due: the view's
    /// forward and the aim framed in the system's plane, the ship under the reticle in `view`
    /// (the chased camera's, on the canvas) among `ships` (never the ship itself), and the body
    /// under it.
    pub(crate) fn sample_space(
        &mut self,
        now: Instant,
        chased: &ZoomCamera,
        (view, ships, slack): (&View, &[ShipPoint], f32),
        canvas: &HudLayout,
        hud_visible: bool,
    ) -> Option<PickEvent> {
        let session = self
            .session
            .as_ref()
            .filter(|s| s.view == DriveView::Space)?;
        let forward = session.forward?;
        let entity = session.entity;
        let (ship, at, outermost) = self.track.drawn?;
        let (px, py) = self.reticle(canvas, hud_visible)?;
        let others: Vec<ShipPoint> = ships.iter().filter(|s| s.id != entity).copied().collect();
        let aim_entity = crate::space::nearest_ship(view, &others, (px, py), slack);
        let aim_body = match chased.target_at(view, px, py) {
            Some(Target::Body(index)) => chased.scene().bodies.get(index).map(|b| b.id),
            _ => None,
        };
        let aim = chased
            .plane_under(view, px, py)
            .and_then(|point| along_ground(sub(point, at), PLANE_UP))
            .unwrap_or(forward);
        let right = normalize(cross(forward, PLANE_UP));
        let plane = |dir: [f32; 3]| {
            let (x, y) = frame_dir_to_plane(&ship, at, dir, outermost);
            let length = x.hypot(y).max(1e-6);
            (
                (x / length * 1000.0).round() as i32,
                (y / length * 1000.0).round() as i32,
            )
        };
        self.aim_entity = aim_entity;
        let steer = Steer {
            entity,
            face: 0,
            forward: plane(forward),
            right: plane(right),
            keys: self.keys,
            aim: plane(aim),
            aim_entity,
            aim_ground: None,
            aim_body,
            shots: self.shots,
            uses: self.uses,
        };
        self.send(now, steer)
    }

    /// Where the spaceship under control is drawn this frame and where it heads, in the system
    /// frame (task 207).
    pub(crate) fn drawn_space(&self) -> Option<([f32; 3], [f32; 3])> {
        self.session
            .as_ref()
            .filter(|s| s.view == DriveView::Space)?;
        let (ship, at, _) = self.track.drawn.as_ref()?;
        let theta = ship.facing_deg.to_radians();
        Some((*at, [theta.cos(), 0.0, theta.sin()]))
    }

    /// The unit not to draw: the one under control in first person, where the eye is.
    pub(crate) fn unseen(&self) -> Option<u32> {
        self.session
            .as_ref()
            .filter(|s| s.view == DriveView::FirstPerson)
            .map(|s| s.entity)
    }

    /// The entity in the sights at the last sample.
    pub(crate) fn aimed(&self) -> Option<u32> {
        self.session.as_ref().and(self.aim_entity)
    }
}

/// The planet camera `base` showing `pose`, with `dir` the local up for the sky and the light.
fn posed(base: &OrbitCamera, pose: Pose, dir: [f32; 3]) -> OrbitCamera {
    OrbitCamera {
        dir,
        distance: MIN_DISTANCE,
        pose: Some(pose),
        ..*base
    }
}

/// `eye` lifted to stay above the ground under it.
fn above_ground(eye: [f32; 3], globe: &Globe) -> [f32; 3] {
    let length = dot(eye, eye).sqrt().max(1e-6);
    let dir = scale(eye, 1.0 / length);
    let pos = globe.pos_of(dir);
    let floor = globe.radius()
        + globe.surface_height(pos.face, pos.x as f32 / 1000.0, pos.y as f32 / 1000.0)
        + EYE_CLEARANCE;
    if length < floor {
        scale(dir, floor)
    } else {
        eye
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_turns_the_view_only_outside_the_dead_zone() {
        assert_eq!(pointer_turn(500.0, 1000.0), 0.0);
        assert_eq!(pointer_turn(560.0, 1000.0), 0.0);
        assert!(pointer_turn(700.0, 1000.0) > 0.0);
        assert!(pointer_turn(300.0, 1000.0) < 0.0);
        assert!((pointer_turn(1000.0, 1000.0) - 1.0).abs() < 1e-6);
        assert!((pointer_turn(0.0, 1000.0) + 1.0).abs() < 1e-6);
        // Farther out turns faster.
        assert!(pointer_turn(900.0, 1000.0) > pointer_turn(750.0, 1000.0));
    }

    #[test]
    fn keys_and_presses_are_counted_and_letters_pass_on() {
        let mut drive = DriveCamera::default();
        let direct = HudDirect {
            entity: 7,
            ..HudDirect::default()
        };
        assert_eq!(drive.sync(Some(&direct)), Some(Change::Began));
        assert!(drive.active());
        assert_eq!(drive.input(InputEvent::KeyDown(Key::PanForward)), None);
        assert_eq!(drive.input(InputEvent::KeyDown(Key::PanRight)), None);
        assert_eq!(drive.keys, [true, false, false, true]);
        drive.input(InputEvent::KeyUp(Key::PanForward));
        assert_eq!(drive.keys, [false, false, false, true]);
        let click = InputEvent::ButtonDown {
            button: PointerButton::Left,
            x: 10.0,
            y: 20.0,
            mods: Default::default(),
        };
        drive.input(click);
        drive.input(click);
        drive.input(InputEvent::KeyDown(Key::DriveUse));
        assert_eq!((drive.shots, drive.uses), (2, 1));
        assert_eq!(
            drive.input(InputEvent::Hotkey {
                ch: 'h',
                mods: Default::default()
            }),
            Some(PickEvent::Hotkey {
                ch: 'h',
                modifiers: Default::default()
            })
        );
        assert_eq!(drive.input(InputEvent::Escape), Some(PickEvent::Escape));
        drive.input(InputEvent::ReleaseAll);
        assert_eq!(drive.keys, [false; 4]);
        // The same unit again changes nothing; none ends the session.
        assert_eq!(drive.sync(Some(&direct)), None);
        assert_eq!(drive.sync(None), Some(Change::Ended));
        assert!(!drive.active());
        assert_eq!((drive.shots, drive.uses), (0, 0));
    }
}
