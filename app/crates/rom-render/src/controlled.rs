// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The unit under direct control as the render extension sees it (task 207): where it is drawn,
//! where it heads, how fast it moves and how long since it fired and was hit. The render thread
//! follows it frame by frame; the simulation thread says when it last fired and was hit
//! ([`HudDirect`]).

use crate::direct::{FlightPhase, HudDirect};
use crate::world_data::ControlledUnit;

/// Time constant of the speed's smoothing, in ticks: the speed follows the drawn motion without
/// the jitter of single frames.
const SPEED_TICKS: f64 = 4.0;

/// Follows the unit under control from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct ControlTracker {
    /// The unit followed, its last drawn position and the render tick it was drawn at.
    last: Option<(u32, [f32; 3], f64)>,
    /// Its speed, units of its frame a game second.
    speed: f32,
}

impl ControlTracker {
    /// The unit under control this frame: `direct` from the HUD, `drawn` its position and
    /// heading as drawn (`None` when it is not drawn), at the simulation time `render_tick`;
    /// `camera` whether the steering camera draws the frame and whether it is the pilot's view
    /// (task 211). `None` without a unit under control.
    pub(crate) fn update(
        &mut self,
        direct: Option<&HudDirect>,
        drawn: Option<([f32; 3], [f32; 3])>,
        height: Option<f32>,
        render_tick: f64,
        (camera, pilot): (bool, bool),
    ) -> Option<ControlledUnit> {
        let Some(direct) = direct else {
            *self = Self::default();
            return None;
        };
        let (position, heading) = match drawn {
            Some(drawn) => drawn,
            None => match self.last {
                Some((entity, at, _)) if entity == direct.entity => (at, [0.0; 3]),
                _ => ([0.0; 3], [0.0; 3]),
            },
        };
        match self.last {
            Some((entity, at, tick)) if entity == direct.entity && drawn.is_some() => {
                let ticks = render_tick - tick;
                if ticks > 1e-6 {
                    let d: f32 = (0..3).map(|i| (position[i] - at[i]).powi(2)).sum();
                    let now = d.sqrt() / (ticks / 20.0) as f32;
                    let k = (1.0 - (-ticks / SPEED_TICKS).exp()) as f32;
                    self.speed += (now - self.speed) * k;
                    self.last = Some((entity, position, render_tick));
                }
            }
            Some((entity, ..)) if entity == direct.entity => {}
            _ => {
                self.speed = 0.0;
                self.last = drawn.map(|_| (direct.entity, position, render_tick));
            }
        }
        let since = |tick: Option<u64>| tick.map(|t| (render_tick - t as f64).max(0.0));
        Some(ControlledUnit {
            entity: direct.entity,
            type_id: direct.type_id,
            view: direct.view,
            position,
            heading,
            speed: self.speed,
            since_fired: since(direct.fired_tick),
            since_hit: since(direct.hit_tick),
            camera,
            pilot: camera && pilot,
            flight: direct.flight,
            height: match direct.flight {
                None | Some(FlightPhase::Landed) => 0.0,
                Some(_) => height.unwrap_or(0.0).max(0.0),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn direct(entity: u32) -> HudDirect {
        HudDirect {
            entity,
            type_id: 77,
            fired_tick: Some(100),
            hit_tick: None,
            ..HudDirect::default()
        }
    }

    #[test]
    fn the_tracker_follows_speed_and_times_of_the_unit() {
        let mut tracker = ControlTracker::default();
        assert_eq!(tracker.update(None, None, None, 0.0, (false, false)), None);
        let one = direct(5);
        let first = tracker
            .update(
                Some(&one),
                Some(([0.0; 3], [1.0, 0.0, 0.0])),
                None,
                100.0,
                (true, true),
            )
            .expect("under control");
        assert_eq!((first.entity, first.type_id, first.speed), (5, 77, 0.0));
        assert_eq!(first.since_fired, Some(0.0));
        assert_eq!(first.since_hit, None);
        assert!(first.camera && first.pilot);
        // One tile a game second, for a while.
        let mut last = first;
        for k in 1..=200 {
            let tick = 100.0 + f64::from(k);
            let x = k as f32 / 20.0;
            last = tracker
                .update(
                    Some(&one),
                    Some(([x, 0.0, 0.0], [1.0, 0.0, 0.0])),
                    None,
                    tick,
                    (true, false),
                )
                .expect("under control");
        }
        assert!((last.speed - 1.0).abs() < 1e-3, "speed {}", last.speed);
        assert_eq!(last.since_fired, Some(200.0));
        // Another unit starts afresh.
        let other = tracker
            .update(
                Some(&direct(6)),
                Some(([5.0; 3], [0.0, 0.0, 1.0])),
                None,
                400.0,
                (false, true),
            )
            .expect("under control");
        assert_eq!((other.entity, other.speed, other.camera), (6, 0.0, false));
        // The pilot's view holds only while the steering camera draws.
        assert!(!other.pilot && !last.pilot);
        assert_eq!(
            tracker.update(None, None, None, 401.0, (false, false)),
            None
        );
    }

    #[test]
    fn the_readout_follows_the_phase_and_zeroes_the_height_on_the_ground() {
        let mut tracker = ControlTracker::default();
        let mut jet = direct(9);
        jet.flight = Some(FlightPhase::TakingOff);
        let at = Some(([0.0; 3], [1.0, 0.0, 0.0]));
        let up = tracker
            .update(Some(&jet), at, Some(3.5), 10.0, (true, true))
            .expect("under control");
        assert_eq!((up.flight, up.height), (Some(FlightPhase::TakingOff), 3.5));
        jet.flight = Some(FlightPhase::Landed);
        let down = tracker
            .update(Some(&jet), at, Some(0.2), 11.0, (true, true))
            .expect("under control");
        assert_eq!((down.flight, down.height), (Some(FlightPhase::Landed), 0.0));
        // Anything that is not an aircraft has no readout.
        let walker = tracker
            .update(Some(&direct(4)), at, Some(2.0), 12.0, (true, false))
            .expect("under control");
        assert_eq!((walker.flight, walker.height), (None, 0.0));
    }
}
