// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Direct control of one unit (task 200), on the render thread: the camera at the eyes of the
//! unit or behind it, the pointer and keys that steer it, and the [`Steer`] samples sent to the
//! simulation thread. Nothing here gives an order: the simulation thread turns the samples into
//! the ordinary orders a click gives (move, stop, attack), at a few a second.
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
use crate::pick::{PickContext, PickEvent};
use crate::terrain::{cross, normalize};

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
}

/// What the person steers the unit under control with (task 200): sent by the render thread
/// whenever a key or button changes, and a few times a second while the view turns. Vectors are
/// in the local frame of `face` at the unit (x east, y south along the face), per mille.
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
        // In flight A and D bank the aircraft round, as Q and E do (W and S are its throttle).
        let flight = self
            .session
            .as_ref()
            .is_some_and(|s| s.view == DriveView::Flight);
        let right = self.turn[1] || (flight && self.keys[3]);
        let left = self.turn[0] || (flight && self.keys[2]);
        let turn_keys = f32::from(right) - f32::from(left);
        let turn_pointer = self
            .pointer
            .map_or(0.0, |(x, _)| pointer_turn(x, canvas.width));
        let zoom = self.zoom;
        let session = self.session.as_mut()?;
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
        let rate = KEY_TURN * turn_keys + POINTER_TURN * turn_pointer;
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
            DriveView::Chase | DriveView::Flight => {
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
            shots: self.shots,
            uses: self.uses,
        };
        let due = match &self.sent {
            None => true,
            Some((at, last)) => {
                let pressed =
                    last.keys != steer.keys || last.shots != steer.shots || last.uses != steer.uses;
                let moved = last.face != steer.face
                    || cosine(last.forward, steer.forward) < TURNED
                    || cosine(last.aim, steer.aim) < TURNED
                    || last.aim_entity != steer.aim_entity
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
