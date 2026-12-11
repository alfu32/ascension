// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Units turn to face what they shoot at (task 203). The simulation turns a unit only when it
//! walks, so one that stopped keeps its last heading while it fires. The views carry the point a
//! standing fighter aims at ([`AimView`]); the render thread turns its drawn model toward it at
//! the unit's turn rate, holds it there while it fires and turns it back to its simulation facing
//! when the fight ends or it moves off. Presentation only: nothing here reaches the simulation,
//! and a unit that aims at nothing is drawn exactly as the snapshots give it.

use std::collections::BTreeMap;

use crate::entities::{EntityView, Footing};

/// Below this many degrees from its goal a turn is done.
const SETTLED_DEG: f32 = 0.5;

/// What a standing fighter aims at, as a snapshot reports it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimView {
    /// Face of the point aimed at.
    pub face: u8,
    /// East position of the point, tiles.
    pub x: f32,
    /// South position of the point, tiles.
    pub y: f32,
    /// How fast the unit turns, degrees per game second (`et_movement.turn_rate`).
    pub turn_rate: f32,
}

/// A unit drawn turned away from its simulation facing.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Turned {
    /// The facing it is drawn with, degrees.
    facing: f32,
    /// Its turn rate, degrees per game second.
    rate: f32,
}

/// The facings the render thread draws units with while they turn to aim and back.
#[derive(Clone, Debug, Default)]
pub struct Aiming {
    turned: BTreeMap<u32, Turned>,
    /// Render tick of the last frame.
    tick: Option<f64>,
}

impl Aiming {
    /// Turns the units of `views` that aim at something toward it, and those that stopped
    /// aiming back to the facing their view has, by the game time since the last call
    /// (`render_tick`, 20 ticks a game second, so pause and game speed hold and hurry it).
    /// `steered`, the unit under direct control (task 200), keeps the facing it is steered to.
    pub fn apply(
        &mut self,
        views: &mut [EntityView],
        ground: &dyn Footing,
        render_tick: f64,
        steered: Option<u32>,
    ) {
        let seconds = self
            .tick
            .map_or(0.0, |last| ((render_tick - last).max(0.0) / 20.0) as f32);
        self.tick = Some(render_tick);
        if self.turned.is_empty() && views.iter().all(|v| v.aim.is_none()) {
            return;
        }
        let mut kept = BTreeMap::new();
        for view in views.iter_mut() {
            let aim = view
                .aim
                .filter(|_| turns_to_aim(view) && Some(view.id) != steered);
            let goal = aim.and_then(|aim| bearing(view, &aim, ground));
            let state = match (aim, self.turned.get(&view.id)) {
                (Some(aim), Some(state)) => Turned {
                    rate: aim.turn_rate,
                    ..*state
                },
                (Some(aim), None) => Turned {
                    facing: view.facing_deg,
                    rate: aim.turn_rate,
                },
                (None, Some(state)) => *state,
                (None, None) => continue,
            };
            let goal = goal.unwrap_or(view.facing_deg);
            let facing = turn_toward(state.facing, goal, state.rate * seconds);
            // Back on its simulation facing, it follows the snapshots again.
            if aim.is_none() && angle_between(facing, goal) < SETTLED_DEG {
                continue;
            }
            view.facing_deg = facing;
            kept.insert(view.id, Turned { facing, ..state });
        }
        self.turned = kept;
    }
}

/// Whether `view` is drawn turning to aim: a unit on the ground. Buildings and fixed defences,
/// aircraft and ships keep their facing.
fn turns_to_aim(view: &EntityView) -> bool {
    !view.building
        && !view.aircraft
        && !view.spacecraft
        && view.altitude <= 0.0
        && view.cloud.is_none()
        && view.pod <= 0.0
}

/// The facing, degrees clockwise from the face's x axis, from `view` toward the point of
/// `aim`, measured along the ground under `view` (across a face edge too); `None` when the
/// point is where it stands.
fn bearing(view: &EntityView, aim: &AimView, ground: &dyn Footing) -> Option<f32> {
    let frame = ground.frame(view.face, view.x, view.y);
    let to = ground.point(aim.face, aim.x, aim.y, (0.0, 0.0), 0.0);
    let d: [f32; 3] = std::array::from_fn(|i| to[i] - frame.origin[i]);
    let dot = |a: [f32; 3]| a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
    let (east, south) = (dot(frame.ex), dot(frame.ey));
    (east.hypot(south) > 1e-3).then(|| south.atan2(east).to_degrees().rem_euclid(360.0))
}

/// Degrees between two facings, the shorter way round.
fn angle_between(a: f32, b: f32) -> f32 {
    ((b - a + 180.0).rem_euclid(360.0) - 180.0).abs()
}

/// `from` turned toward `to` the shorter way round by at most `step` degrees, in 0..360.
pub fn turn_toward(from: f32, to: f32, step: f32) -> f32 {
    let delta = (to - from + 180.0).rem_euclid(360.0) - 180.0;
    let step = step.max(0.0);
    (from + delta.clamp(-step, step)).rem_euclid(360.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{FlatGround, Hover};

    fn soldier(id: u32, x: f32, y: f32, facing: f32) -> EntityView {
        EntityView {
            id,
            kind: 1,
            owner: 1,
            face: 0,
            x,
            y,
            altitude: 0.0,
            shot: None,
            aim: None,
            spacecraft: false,
            flight: 0.0,
            aircraft: false,
            hover: Hover::Circle,
            cloud: None,
            facing_deg: facing,
            hp_frac: 1.0,
            building: false,
            line_piece: false,
            footprint: (1, 1),
            radius: 0.25,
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
            model: None,
            activity: crate::Activity::Attack,
        }
    }

    fn aim_at(x: f32, y: f32) -> Option<AimView> {
        Some(AimView {
            face: 0,
            x,
            y,
            turn_rate: 360.0,
        })
    }

    #[test]
    fn turning_takes_the_shorter_way_and_stops_on_the_goal() {
        assert!((turn_toward(10.0, 350.0, 5.0) - 5.0).abs() < 1e-4);
        assert!((turn_toward(350.0, 10.0, 5.0) - 355.0).abs() < 1e-4);
        assert!((turn_toward(0.0, 90.0, 400.0) - 90.0).abs() < 1e-4);
        assert!((turn_toward(0.0, 90.0, 0.0)).abs() < 1e-4);
    }

    #[test]
    fn a_unit_firing_at_a_target_behind_it_turns_to_face_it_within_its_turn_time() {
        let height = |_: f32, _: f32| 0.5;
        let ground = FlatGround(&height);
        let mut aiming = Aiming::default();
        // It faces east; its target stands four tiles west, behind it.
        let mut shooter = soldier(1, 10.0, 10.0, 0.0);
        shooter.aim = aim_at(6.0, 10.0);
        let mut frame = |tick: f64, view: EntityView| {
            let mut views = [view];
            aiming.apply(&mut views, &ground, tick, None);
            views[0].facing_deg
        };
        assert_eq!(frame(100.0, shooter), 0.0, "it does not snap");
        // A quarter of a second at 360 degrees a second: halfway round.
        let half = frame(105.0, shooter);
        assert!(angle_between(half, 180.0) > 80.0, "{half}");
        assert!(angle_between(half, 0.0) > 80.0, "{half}");
        // Half a second turns it round, and it keeps facing the target while it fires.
        for tick in [110.0, 130.0, 200.0] {
            let facing = frame(tick, shooter);
            assert!(angle_between(facing, 180.0) < 1e-3, "{tick}: {facing}");
        }
        // The fight over, it turns back to its simulation facing and then follows it again.
        let done = soldier(1, 10.0, 10.0, 0.0);
        let back = frame(205.0, done);
        assert!(angle_between(back, 90.0) < 1e-3, "{back}");
        assert_eq!(frame(215.0, done), 0.0);
        let turned = soldier(1, 10.0, 10.0, 30.0);
        assert_eq!(frame(300.0, turned), 30.0);
    }

    #[test]
    fn a_unit_moving_while_it_fires_keeps_its_travel_heading() {
        let height = |_: f32, _: f32| 0.0;
        let ground = FlatGround(&height);
        let mut aiming = Aiming::default();
        // It walks south (90 degrees) and fires at an enemy to the east: the views give it no
        // aim while it moves, so it is drawn along its way.
        let mut walking = soldier(2, 0.0, 0.0, 90.0);
        walking.activity = crate::Activity::Move;
        for tick in [0.0, 10.0, 20.0] {
            let mut views = [EntityView {
                y: tick as f32 / 10.0,
                ..walking
            }];
            aiming.apply(&mut views, &ground, tick, None);
            assert_eq!(views[0].facing_deg, 90.0);
        }
        // Once it stops to fire it turns to the target, and when it moves off again it turns
        // back to the way it walks.
        let mut standing = walking;
        standing.aim = aim_at(5.0, 0.0);
        let mut views = [standing];
        aiming.apply(&mut views, &ground, 40.0, None);
        assert!(angle_between(views[0].facing_deg, 0.0) < 1e-3);
        let mut views = [walking];
        aiming.apply(&mut views, &ground, 41.0, None);
        assert!(angle_between(views[0].facing_deg, 18.0) < 1e-3);
        let mut views = [walking];
        aiming.apply(&mut views, &ground, 60.0, None);
        assert_eq!(views[0].facing_deg, 90.0);
    }

    #[test]
    fn buildings_aircraft_and_the_steered_unit_keep_their_facing() {
        let height = |_: f32, _: f32| 0.0;
        let ground = FlatGround(&height);
        let mut aiming = Aiming::default();
        let mut views = [
            EntityView {
                building: true,
                ..soldier(1, 0.0, 0.0, 0.0)
            },
            EntityView {
                aircraft: true,
                ..soldier(2, 0.0, 0.0, 0.0)
            },
            EntityView {
                spacecraft: true,
                ..soldier(3, 0.0, 0.0, 0.0)
            },
            soldier(4, 0.0, 0.0, 0.0),
        ];
        for view in &mut views {
            view.aim = aim_at(-5.0, 0.0);
        }
        for tick in [0.0, 50.0] {
            aiming.apply(&mut views, &ground, tick, Some(4));
        }
        assert!(views.iter().all(|v| v.facing_deg == 0.0), "{views:?}");
    }
}
