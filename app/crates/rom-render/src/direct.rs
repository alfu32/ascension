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
//! An aircraft or a spaceship may also be flown from the pilot's seat (task 211): `V` or the
//! wheel past the nearest chase distance puts the eye in the cockpit, looking along the heading,
//! and the unit itself is not drawn. The seat is found from the model's bounds, never from the
//! unit's name.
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
/// The pilot's eye never goes lower than this above the ground (task 211), tiles, about a
/// standing soldier's eye: an aircraft's cockpit stands so low that the grass drawn near the eye
/// would fill the picture on the runway.
const PILOT_CLEARANCE: f32 = 1.0;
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
/// The pilot's seat (task 211): this share of the model's half-depth ahead of its middle, on
/// its long axis (the model's front is +z) …
const SEAT_FORWARD: f32 = 0.4;
/// … and this share of the model's height above its underside, a little above its middle.
const SEAT_UP: f32 = 0.65;
/// How far below the horizon the middle of the pilot's view looks, radians (about 4°): on a
/// planet this small the horizon dips well below level at flying height, and the view is pitched
/// down past it so the ground ahead fills the lower part of the picture, with the horizon and
/// what stands on it just above the middle.
const PILOT_HORIZON: f32 = 0.07;
/// Time constant of the pilot's eye after the seat, seconds: it sits fast in the cockpit.
const PILOT_GLIDE: f32 = 0.02;
/// The pilot's eye in space sits this far above the system's plane, system units: a ship is far
/// smaller than a system unit, so its seat is its place.
const SPACE_SEAT_LIFT: f32 = 1.5;
/// How far the pilot looks down from level in space, radians (about 3°): the plane's bodies stand
/// just above the middle of the picture.
const SPACE_PILOT_PITCH: f32 = 0.05;
/// The near clip distance of the pilot's view in space, system units.
const SPACE_PILOT_NEAR: f32 = 0.5;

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

impl DriveView {
    /// Whether the unit flies (an aircraft or a spaceship): its camera may be the pilot's view
    /// (task 211).
    pub fn has_pilot_view(self) -> bool {
        matches!(self, Self::Flight | Self::Space)
    }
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
    /// Whether the camera is the pilot's view (task 211), as the render thread last said in a
    /// [`Steer`] sample; `view` still says what the unit is.
    pub pilot: bool,
    /// What an aircraft is doing about the ground (task 230); `None` for any other unit.
    pub flight: Option<FlightPhase>,
}

/// An aircraft's state against the ground (task 230), for the pilot's readout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlightPhase {
    /// In the air.
    #[default]
    Flying,
    /// Standing on the ground.
    Landed,
    /// Rolling and climbing away from the ground.
    TakingOff,
    /// Coming down to its spot.
    Landing,
}

impl FlightPhase {
    /// The word the readout shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::Flying => "Flying",
            Self::Landed => "Landed",
            Self::TakingOff => "Taking off",
            Self::Landing => "Landing",
        }
    }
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
    /// Presses of the land key in this session so far (task 230).
    pub lands: u32,
    /// Presses of the take-off key in this session so far (task 230).
    pub lifts: u32,
    /// Whether the camera is the pilot's view (task 211): presentation only, echoed on the HUD.
    pub pilot: bool,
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
    /// The camera is the pilot's view (task 211); kept while the same unit stays under control.
    pilot: bool,
}

impl Session {
    /// Whether the pilot's view is on.
    fn piloted(&self) -> bool {
        self.pilot && self.view.has_pilot_view()
    }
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
    lands: u32,
    lifts: u32,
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
            lands: 0,
            lifts: 0,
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

    /// Whether the camera is the pilot's view of an aircraft or a spaceship (task 211).
    pub(crate) fn pilot(&self) -> bool {
        self.session.as_ref().is_some_and(Session::piloted)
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
                        pilot: false,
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
                    Key::DriveLand if down => self.lands += 1,
                    Key::DriveLift if down => self.lifts += 1,
                    Key::PilotView if down => {
                        if let Some(session) = self.session.as_mut() {
                            session.pilot = !session.pilot && session.view.has_pilot_view();
                        }
                    }
                    _ => {}
                }
            }
            InputEvent::Wheel { steps } | InputEvent::TurnWheel { steps } => self.wheel(steps),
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

    /// The wheel under control: the chase camera's distance; in past the nearest distance, the
    /// pilot's view of an aircraft or a spaceship (task 211), and out again, the chase camera at
    /// its nearest.
    fn wheel(&mut self, steps: f32) {
        if let Some(session) = self.session.as_mut().filter(|s| s.view.has_pilot_view()) {
            if session.pilot {
                session.pilot = steps >= 0.0;
                return;
            }
            if steps > 0.0 && self.zoom <= ZOOM_RANGE.0 {
                session.pilot = true;
                return;
            }
        }
        self.zoom = (self.zoom * 0.9_f32.powf(steps)).clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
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
            DriveView::Flight if session.pilot => {
                let eye = above_ground(pilot_seat(view, globe), globe, PILOT_CLEARANCE);
                let look = pilot_look(
                    forward,
                    normalize(eye),
                    globe.radius(),
                    dot(eye, eye).sqrt(),
                );
                (eye, add(eye, scale(look, 10.0)), PILOT_GLIDE)
            }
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
        let clearance = if session.piloted() {
            PILOT_CLEARANCE
        } else {
            EYE_CLEARANCE
        };
        let eye = above_ground(eye, globe, clearance);
        let wanted = Pose {
            eye,
            target,
            up: session.dir,
        };
        let shown = match session.pose {
            // A jump (a new session, a teleport) is not glided.
            Some(last) if dot(sub(last.eye, eye), sub(last.eye, eye)) < 400.0 => {
                let t = 1.0 - (-seconds / glide).exp();
                let shown = above_ground(mix(last.eye, eye, t), globe, clearance);
                Pose {
                    eye: shown,
                    // The pilot looks the way the seat looks, from wherever the eye is.
                    target: if session.piloted() {
                        add(shown, sub(target, eye))
                    } else {
                        mix(last.target, target, t)
                    },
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
            lands: self.lands,
            lifts: self.lifts,
            pilot: session.piloted(),
        };
        self.send(now, steer)
    }

    /// `steer` as the sample for the simulation thread, when it is due: at once when a key or
    /// button changed, else at most every [`SEND_EVERY`] when the view or the aim turned.
    fn send(&mut self, now: Instant, steer: Steer) -> Option<PickEvent> {
        let due = match &self.sent {
            None => true,
            Some((at, last)) => {
                let pressed = last.keys != steer.keys
                    || last.shots != steer.shots
                    || last.uses != steer.uses
                    || last.lands != steer.lands
                    || last.lifts != steer.lifts
                    || last.pilot != steer.pilot;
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
        let pilot = session.piloted();
        let reach = SPACE_REACH * factor;
        let (eye, target) = if pilot {
            // From the ship's seat, along its heading (task 211); as far ahead as the chase
            // camera looks, so the system is drawn at the same level.
            let eye = space_seat(at);
            let (sin, cos) = SPACE_PILOT_PITCH.sin_cos();
            let look = sub(scale(forward, cos), scale(PLANE_UP, sin));
            (eye, add(eye, scale(look, 1.6 * SPACE_REACH)))
        } else {
            (
                add(
                    add(at, scale(PLANE_UP, 0.36 * reach)),
                    scale(forward, -reach),
                ),
                // A little down past the ship, so it stands below the middle of the picture.
                add(
                    add(at, scale(PLANE_UP, -0.04 * reach)),
                    scale(forward, 0.6 * reach),
                ),
            )
        };
        let shown = match session.pose {
            Some(last)
                if dot(sub(last.eye, eye), sub(last.eye, eye)) < (SPACE_JUMP * reach).powi(2) =>
            {
                let t = 1.0 - (-seconds / if pilot { PILOT_GLIDE } else { GLIDE }).exp();
                let shown = mix(last.eye, eye, t);
                Pose {
                    eye: shown,
                    target: if pilot {
                        add(shown, sub(target, eye))
                    } else {
                        mix(last.target, target, t)
                    },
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
            near: if pilot {
                SPACE_PILOT_NEAR
            } else {
                (distance * 0.02).max(0.05)
            },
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
            lands: self.lands,
            lifts: self.lifts,
            pilot: session.piloted(),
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

    /// The unit not to draw on a planet: the one under control in first person or in the
    /// pilot's view of an aircraft (task 211), where the eye is.
    pub(crate) fn unseen(&self) -> Option<u32> {
        self.session
            .as_ref()
            .filter(|s| {
                s.view == DriveView::FirstPerson || (s.view == DriveView::Flight && s.pilot)
            })
            .map(|s| s.entity)
    }

    /// The ship not to draw in space: the one under control in the pilot's view (task 211).
    pub(crate) fn unseen_ship(&self) -> Option<u32> {
        self.session
            .as_ref()
            .filter(|s| s.view == DriveView::Space && s.pilot)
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

/// The pilot's seat of the aircraft `view` (task 211), in the render frame: from the model's
/// bounds, [`SEAT_FORWARD`] of its half-depth ahead of its middle on its long axis (a unit's
/// model faces its heading with its +z) and [`SEAT_UP`] of its height above its underside;
/// without a model, from the box it is drawn as.
pub(crate) fn pilot_seat(view: &EntityView, globe: &dyn crate::entities::Footing) -> [f32; 3] {
    let frame = crate::entities::entity_frame(view, globe);
    let heading = crate::entities::heading_of(&frame, view.facing_deg);
    let (depth, floor, top) = match view.model {
        Some(model) => (model.size[2], model.floor, model.size[1].max(model.floor)),
        None => (
            crate::entities::unit_width(view),
            0.0,
            crate::entities::unit_height(view),
        ),
    };
    let ahead = SEAT_FORWARD * depth / 2.0;
    let up = floor + SEAT_UP * (top - floor);
    add(
        add(frame.origin, scale(heading, ahead)),
        scale(frame.up, up),
    )
}

/// The pilot's line of sight over a planet of `radius` from an eye `eye_radius` from its centre
/// (task 211): `forward` along the ground at the eye's `up`, pitched down past the horizon's dip
/// by [`PILOT_HORIZON`].
fn pilot_look(forward: [f32; 3], up: [f32; 3], radius: f32, eye_radius: f32) -> [f32; 3] {
    let forward = along_ground(forward, up).unwrap_or(forward);
    let dip = (radius / eye_radius.max(radius)).clamp(-1.0, 1.0).acos();
    let (sin, cos) = (dip + PILOT_HORIZON).sin_cos();
    normalize(sub(scale(forward, cos), scale(up, sin)))
}

/// The pilot's eye of a spaceship at `at` in its system's frame (task 211).
fn space_seat(at: [f32; 3]) -> [f32; 3] {
    add(at, scale(PLANE_UP, SPACE_SEAT_LIFT))
}

/// `eye` lifted to stay `clearance` tiles above the ground under it.
fn above_ground(eye: [f32; 3], globe: &Globe, clearance: f32) -> [f32; 3] {
    let length = dot(eye, eye).sqrt().max(1e-6);
    let dir = scale(eye, 1.0 / length);
    let pos = globe.pos_of(dir);
    let floor = globe.radius()
        + globe.surface_height(pos.face, pos.x as f32 / 1000.0, pos.y as f32 / 1000.0)
        + clearance;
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

    fn session(entity: u32, view: DriveView) -> DriveCamera {
        let mut drive = DriveCamera::default();
        let direct = HudDirect {
            entity,
            view,
            ..HudDirect::default()
        };
        drive.sync(Some(&direct));
        drive
    }

    fn press(drive: &mut DriveCamera, key: Key) {
        drive.input(InputEvent::KeyDown(key));
        drive.input(InputEvent::KeyUp(key));
    }

    /// Task 211: V and the wheel switch an aircraft or a spaceship between the chase camera and
    /// the pilot's view; the choice holds while the same unit is under control.
    #[test]
    fn v_and_the_wheel_switch_to_the_pilots_view_and_back() {
        let mut drive = session(7, DriveView::Flight);
        assert!(!drive.pilot());
        press(&mut drive, Key::PilotView);
        assert!(drive.pilot());
        assert_eq!(drive.unseen(), Some(7), "the own model is hidden");
        // Kept while the same unit stays under control.
        let same = HudDirect {
            entity: 7,
            view: DriveView::Flight,
            ..HudDirect::default()
        };
        assert_eq!(drive.sync(Some(&same)), None);
        assert!(drive.pilot());
        press(&mut drive, Key::PilotView);
        assert!(!drive.pilot());
        assert_eq!(drive.unseen(), None, "the chase camera shows the aircraft");
        // The wheel: in to the nearest chase distance, then one more step in is the pilot's view.
        for _ in 0..40 {
            drive.input(InputEvent::Wheel { steps: 1.0 });
            if drive.pilot() {
                break;
            }
            assert!(drive.zoom >= ZOOM_RANGE.0);
        }
        assert!(drive.pilot(), "past the nearest distance");
        assert_eq!(drive.zoom, ZOOM_RANGE.0);
        drive.input(InputEvent::Wheel { steps: 1.0 });
        assert!(drive.pilot(), "further in stays in the cockpit");
        drive.input(InputEvent::Wheel { steps: -1.0 });
        assert!(
            !drive.pilot(),
            "out leaves it, at the nearest chase distance"
        );
        assert_eq!(drive.zoom, ZOOM_RANGE.0);
        drive.input(InputEvent::Wheel { steps: -1.0 });
        assert!(!drive.pilot() && drive.zoom > ZOOM_RANGE.0);
        // Another unit starts with the chase camera.
        press(&mut drive, Key::PilotView);
        let other = HudDirect {
            entity: 8,
            view: DriveView::Space,
            ..HudDirect::default()
        };
        drive.sync(Some(&other));
        assert!(!drive.pilot());
        press(&mut drive, Key::PilotView);
        assert!(drive.pilot());
        assert_eq!((drive.unseen(), drive.unseen_ship()), (None, Some(8)));
        // A soldier and a vehicle have no pilot's view: V and the wheel do what they did.
        for view in [DriveView::FirstPerson, DriveView::Chase] {
            let mut drive = session(9, view);
            press(&mut drive, Key::PilotView);
            for _ in 0..40 {
                drive.input(InputEvent::Wheel { steps: 1.0 });
            }
            assert!(!drive.pilot());
            assert_eq!(drive.zoom, ZOOM_RANGE.0);
        }
    }

    /// A planet of even ground `n` tiles a face side, and a jet over it facing `facing` degrees,
    /// in the air (`flight` 1) or on the ground (0), lifted as the renderer lifts it.
    fn jet_over(globe: &Globe, facing: f32, flight: f32) -> EntityView {
        let mut jet = EntityView {
            id: 7,
            kind: 1,
            owner: 1,
            face: 0,
            x: 20.5,
            y: 20.5,
            facing_deg: facing,
            hp_frac: 1.0,
            building: false,
            line_piece: false,
            footprint: (1, 1),
            radius: 0.4,
            carrying: false,
            kept: 0,
            capacity: 0,
            aboard: 0,
            swimming: false,
            lift: 0.0,
            pod: 0.0,
            engines: false,
            carry_node: false,
            under_construction: None,
            construction: None,
            // A model built flying: 3.2 tiles long, its underside 3.6 tiles over its origin.
            model: Some(crate::entities::ModelRef {
                index: 0,
                size: [2.2, 4.1, 3.2],
                floor: 3.6,
            }),
            altitude: 0.0,
            shot: None,
            aim: None,
            spacecraft: false,
            flight,
            aircraft: true,
            hover: crate::entities::Hover::Circle,
            cloud: None,
            activity: Default::default(),
        };
        crate::entities::lift_aircraft(std::slice::from_mut(&mut jet), globe, 0.0, None, Some(7));
        jet
    }

    fn even_planet(n: u32) -> Globe {
        let tiles = 6 * (n * n) as usize;
        Globe::new(&crate::PlanetScene {
            sea_level: None,
            n,
            kinds: vec![crate::terrain::TileKind::Land; tiles],
            heights: vec![120; tiles],
            feature_colors: Default::default(),
            starts: Vec::new(),
            nodes: Vec::new(),
            sun: Default::default(),
        })
    }

    /// Task 211: in the pilot's view of an aircraft the eye sits ahead of the model's middle and
    /// a little above it, and looks along its heading (pitched down past the horizon); the chase
    /// camera sits behind it.
    #[test]
    fn the_pilot_sits_ahead_of_the_middle_and_looks_along_the_heading() {
        let globe = even_planet(48);
        let canvas = HudLayout::new(1600, 900, None);
        let base = OrbitCamera::new(globe.radius(), globe.radius() * 3.0);
        for facing in [0.0, 30.0, 135.0, 250.0] {
            let jet = jet_over(&globe, facing, 1.0);
            let (centre, _, size) = pick_frame(&jet, &globe);
            let frame = crate::entities::entity_frame(&jet, &globe);
            let heading = crate::entities::heading_of(&frame, facing);
            let up = frame.up;
            // The model's middle, from its bounds: its underside to its top.
            let model = jet.model.expect("a model");
            let middle = add(frame.origin, scale(up, (model.floor + model.size[1]) / 2.0));
            let mut drive = session(7, DriveView::Flight);
            let chase = drive
                .pose(&base, 0.0, &[jet], &globe, &canvas)
                .and_then(|o| o.pose)
                .expect("posed");
            assert!(
                dot(sub(chase.eye, centre), heading) < -1.0,
                "the chase camera is behind"
            );
            press(&mut drive, Key::PilotView);
            // Long enough for the eye to settle in the seat.
            let mut pilot = chase;
            for _ in 0..20 {
                pilot = drive
                    .pose(&base, 0.05, &[jet], &globe, &canvas)
                    .and_then(|o| o.pose)
                    .expect("posed");
            }
            let ahead = dot(sub(pilot.eye, middle), heading);
            let above = dot(sub(pilot.eye, middle), up);
            assert!(
                ahead > 0.1 * size[2] && ahead < 0.5 * size[2],
                "{facing}: ahead {ahead}"
            );
            assert!(
                above > 0.0 && above < model.size[1] - model.floor,
                "{facing}: above {above}"
            );
            let look = normalize(sub(pilot.target, pilot.eye));
            let along = along_ground(look, up).expect("not straight down");
            assert!(
                dot(along, heading) > 0.999,
                "{facing}: looks along the heading"
            );
            // Pitched down past the horizon's dip by PILOT_HORIZON: the horizon stands that far
            // above the middle of the picture.
            let eye_up = normalize(pilot.eye);
            let dip = (globe.radius() / dot(pilot.eye, pilot.eye).sqrt()).acos();
            let pitch = -dot(look, eye_up).asin();
            assert!(
                dip > 0.0 && (pitch - dip - PILOT_HORIZON).abs() < 1e-3,
                "{facing}: {pitch} {dip}"
            );
        }
    }

    /// Task 211: on the ground (before take-off) and over high ground the pilot's eye stays
    /// above the surface.
    #[test]
    fn the_pilots_eye_never_goes_below_the_surface_at_take_off() {
        let globe = even_planet(48);
        let canvas = HudLayout::new(1600, 900, None);
        let base = OrbitCamera::new(globe.radius(), globe.radius() * 3.0);
        for flight in [0.0, 0.1, 0.3, 0.6, 1.0] {
            let jet = jet_over(&globe, 60.0, flight);
            let mut drive = session(7, DriveView::Flight);
            press(&mut drive, Key::PilotView);
            for step in 0..10 {
                let eye = drive
                    .pose(&base, 0.05, &[jet], &globe, &canvas)
                    .and_then(|o| o.pose)
                    .expect("posed")
                    .eye;
                let pos = globe.pos_of(normalize(eye));
                let ground = globe.radius()
                    + globe.surface_height(pos.face, pos.x as f32 / 1000.0, pos.y as f32 / 1000.0);
                let clearance = dot(eye, eye).sqrt() - ground;
                assert!(
                    clearance >= PILOT_CLEARANCE - 1e-3,
                    "flight {flight}, step {step}: {clearance}"
                );
            }
        }
        // Even a seat placed under the ground is lifted out of it.
        let mut buried = jet_over(&globe, 0.0, 0.0);
        buried.altitude -= 5.0;
        let seat = pilot_seat(&buried, &globe);
        let lifted = above_ground(seat, &globe, PILOT_CLEARANCE);
        assert!(dot(lifted, lifted) > dot(seat, seat));
    }

    /// Task 211: in the pilot's view of a spaceship the eye is at the ship, just above the
    /// system's plane, looking along its heading; the chase camera is far behind it.
    #[test]
    fn the_space_pilot_sits_in_the_ship_and_looks_along_its_heading() {
        use crate::orbit::OrbitCamera;
        use crate::universe::sample_scene;
        use crate::zoom::{Home, Level, ZoomScale};
        use std::sync::Arc;
        let radius = 122.0;
        let orbit = OrbitCamera::at(0.0, 0.0, 40.0, 0.0, radius, 3.0 * radius);
        let zoom = ZoomCamera::new(
            Arc::new(sample_scene()),
            ZoomScale::new(radius, 3.0 * radius),
            Some(Home {
                system: 1,
                body: 2,
                dir: orbit.dir,
            }),
            Level::System,
        );
        let canvas = HudLayout::new(1600, 900, None);
        for facing in [0.0_f32, 70.0, 200.0] {
            let ship = ShipView {
                id: 40,
                kind: 1,
                owner: 1,
                system: 1,
                body: None,
                x: 2000.0,
                y: -500.0,
                facing_deg: facing,
                hp_frac: 1.0,
                model: None,
            };
            let space = SpaceSnapshot {
                tick: 10,
                ships: vec![ship],
                ..SpaceSnapshot::default()
            };
            let mut drive = session(40, DriveView::Space);
            let chased = drive
                .pose_space(&zoom, &space, 0.0, 10.0, &canvas)
                .expect("chased");
            assert!(chased.is_chased());
            let (_, chase) = drive.track.view.expect("a view");
            let (at, heading) = drive.drawn_space().expect("drawn");
            let theta = facing.to_radians();
            assert!(dot(heading, [theta.cos(), 0.0, theta.sin()]) > 0.999);
            assert!(
                dot(sub(chase.eye, at), heading) < -100.0,
                "the chase camera is behind"
            );
            press(&mut drive, Key::PilotView);
            drive.pose_space(&zoom, &space, 1.0, 10.0, &canvas);
            let (_, pilot) = drive.track.view.expect("a view");
            let offset = sub(pilot.eye, at);
            assert!(
                dot(offset, offset).sqrt() < 2.0 * SPACE_SEAT_LIFT,
                "at the ship"
            );
            assert!(dot(offset, PLANE_UP) > 0.0, "above the plane");
            let look = normalize(sub(pilot.target, pilot.eye));
            let along = along_ground(look, PLANE_UP).expect("level");
            assert!(dot(along, heading) > 0.999, "{facing}: along the heading");
            assert!(dot(look, PLANE_UP) < 0.0 && dot(look, PLANE_UP) > -0.1);
            assert!(pilot.near <= SPACE_PILOT_NEAR);
            assert_eq!(
                drive.unseen_ship(),
                Some(40),
                "the ship itself is not drawn"
            );
        }
    }
}
