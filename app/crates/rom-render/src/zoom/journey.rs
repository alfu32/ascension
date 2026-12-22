// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The journey (task 253): when the person's player ascends, or descends again, the camera flies
//! in one readable move of about eight seconds to where it now lives on another planet. It
//! leaves the planet and rises to the star map ([`Phase::Rise`]), crosses to the target's system
//! ([`Phase::Cross`]), comes in until the system's star and the planet show
//! ([`Phase::Approach`]), then descends onto the planet and ends framed on the target at the
//! usual play distance ([`Phase::Descend`]). Each phase eases in and out, and each starts where
//! the one before ended, so nothing jumps. Presentation only: no order is given; any input skips
//! to the end ([`ZoomCamera::skip_journey`]).

use super::{
    FADE_HALF, HANDOVER_SPAN, MIN_DISTANCE, OrbitCamera, SYSTEM_FOCUS_DISTANCE, ZoomCamera,
    length3, scale3, smoothstep,
};

/// Seconds the camera takes to leave the planet and rise to the star map.
pub const RISE_SECONDS: f32 = 2.0;
/// Seconds of the crossing to the target's system.
pub const CROSS_SECONDS: f32 = 2.0;
/// Seconds of the approach until the target's system fills the view.
pub const APPROACH_SECONDS: f32 = 2.0;
/// Seconds of the descent onto the planet.
pub const DESCEND_SECONDS: f32 = 2.0;
/// The most a descent waits for the planet's globe before the journey gives up.
pub const GLOBE_WAIT_SECONDS: f32 = 10.0;
/// How much wider than the target's orbit the approach frames its system, so that the star (the
/// black hole at the galactic centre) and the planet both show.
const APPROACH_FRAME: f32 = 1.6;
/// The usual play distance the journey ends at, in tiles: the distance of a match's first view.
pub const PLAY_DISTANCE: f32 = crate::orbit::HOME_DISTANCE;

/// One phase of a journey.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    /// Out of the planet, up to the star map (or to the system view, in the same system).
    Rise,
    /// Across the star map to the target's system.
    Cross,
    /// In until the target's system shows: its star and the planet.
    Approach,
    /// Down onto the planet, ending framed on the target.
    Descend,
}

impl Phase {
    /// How long the phase lasts, in seconds.
    pub fn seconds(self) -> f32 {
        match self {
            Self::Rise => RISE_SECONDS,
            Self::Cross => CROSS_SECONDS,
            Self::Approach => APPROACH_SECONDS,
            Self::Descend => DESCEND_SECONDS,
        }
    }
}

/// The phases of a journey: all four to another system; without the crossing within the
/// camera's own system; only the descent onto the planet the camera is on already.
pub fn phases(other_system: bool, on_planet: bool) -> &'static [Phase] {
    if on_planet {
        &[Phase::Descend]
    } else if other_system {
        &[Phase::Rise, Phase::Cross, Phase::Approach, Phase::Descend]
    } else {
        &[Phase::Rise, Phase::Approach, Phase::Descend]
    }
}

/// The length of a journey of `phases`, in seconds.
#[cfg(test)]
fn total_seconds(phases: &[Phase]) -> f32 {
    phases.iter().map(|p| p.seconds()).sum()
}

/// A value moved from `from` to `to` over a phase, `frac` of the way through it: eased in and
/// out, so the move starts and stops without a jolt.
pub fn eased(from: f32, to: f32, frac: f32) -> f32 {
    from + (to - from) * smoothstep(frac)
}

/// A journey under way.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Journey {
    phases: &'static [Phase],
    /// The phase under way, as an index into `phases`.
    step: usize,
    /// Seconds spent in the phase under way.
    clock: f32,
    /// Seconds the descent has waited for the planet's globe.
    waited: f32,
    /// Whether the phase under way has made its start.
    begun: bool,
    /// The log-distance the phase moves from and to.
    from: f32,
    to: f32,
    /// The focus offset the crossing glides away (system units of the target's system).
    cross_from: [f32; 3],
    /// Whether the camera is anchored on the target's system yet.
    anchored: bool,
    /// The target's system and planet, as indices into the scene, and the planet's id.
    system: usize,
    body: usize,
    body_id: u32,
    /// The direction of the target from the planet's centre, once the globe is known.
    dir: Option<[f32; 3]>,
    /// Skipped: every phase that is left takes no time.
    skipped: bool,
}

impl Journey {
    /// The phase under way.
    fn phase(&self) -> Option<Phase> {
        self.phases.get(self.step).copied()
    }
}

impl ZoomCamera {
    /// Starts the journey to planet `body` (an id) of the scene, ending on the point of its
    /// surface in direction `dir` from its centre (`None` until the planet's globe is loaded:
    /// [`Self::set_journey_dir`]). Any flight under way stops. Refused (false) for a body the
    /// scene does not hold or that has no globe.
    pub fn start_journey(
        &mut self,
        body: u32,
        dir: Option<[f32; 3]>,
        orbit: &mut OrbitCamera,
    ) -> bool {
        let Some(index) = self.scene.body_index(body) else {
            return false;
        };
        let Some(system) = self.scene.system_index(self.scene.bodies[index].system) else {
            return false;
        };
        if !self.scene.bodies[index].kind.has_globe() {
            return false;
        }
        if let Some(sky) = self.sky.take() {
            self.l = self.clamp_l(sky.back_to);
        }
        self.interrupt();
        let on_planet = self.anchored_at_surface() && self.surface_body == Some(index);
        self.journey = Some(Journey {
            phases: phases(system != self.system, on_planet),
            step: 0,
            clock: 0.0,
            waited: 0.0,
            begun: false,
            from: self.l,
            to: self.l,
            cross_from: [0.0; 3],
            anchored: on_planet,
            system,
            body: index,
            body_id: body,
            dir,
            skipped: false,
        });
        self.run_journey(orbit);
        true
    }

    /// Whether a journey is under way.
    pub fn journey_active(&self) -> bool {
        self.journey.is_some()
    }

    /// The phase of the journey under way.
    pub fn journey_phase(&self) -> Option<Phase> {
        self.journey.as_ref().and_then(Journey::phase)
    }

    /// The planet (an id) whose globe the journey needs to know where to end: the direction of
    /// the target is not known yet.
    pub fn journey_needs_dir(&self) -> Option<u32> {
        self.journey
            .as_ref()
            .filter(|j| j.dir.is_none())
            .map(|j| j.body_id)
    }

    /// The direction of the journey's target from its planet's centre, once its globe is known.
    pub fn set_journey_dir(&mut self, dir: [f32; 3]) {
        if let Some(j) = self.journey.as_mut() {
            j.dir = Some(dir);
            if j.phase() == Some(Phase::Descend) && j.begun {
                self.look = Some(dir);
            }
        }
    }

    /// Skips the journey under way to its end (any key or click): the camera is placed there at
    /// once, or as soon as the planet's globe is loaded. Skipping twice gives up the journey.
    pub fn skip_journey(&mut self, orbit: &mut OrbitCamera) {
        match self.journey.as_mut() {
            Some(j) if j.skipped => self.journey = None,
            Some(j) => {
                j.skipped = true;
                self.run_journey(orbit);
            }
            None => {}
        }
    }

    /// Moves the journey's clock on (from [`Self::advance`]).
    /// Adds the time a slow frame lost to the frame cap to the journey's clock, up to a few
    /// tenths of a second, so that the journey keeps to about eight real seconds.
    pub fn catch_up_journey(&mut self, lost: f32) {
        self.tick_journey(lost.clamp(0.0, 0.4));
    }

    pub(super) fn tick_journey(&mut self, seconds: f32) {
        if let Some(j) = self.journey.as_mut() {
            if j.begun {
                j.clock += seconds.max(0.0);
            } else {
                j.waited += seconds.max(0.0);
            }
        }
    }

    /// Takes a change of the log-distance scale into the journey (a globe loaded, which keeps the
    /// picture but moves `l` by `delta`): the moves through space shift with it.
    pub(super) fn rescale_journey(&mut self, delta: f32) {
        if let Some(j) = self.journey.as_mut()
            && j.phase() != Some(Phase::Descend)
        {
            j.from += delta;
            j.to += delta;
        }
    }

    /// Carries the journey on to where its clock is (from [`Self::sync_orbit`]).
    pub(super) fn run_journey(&mut self, orbit: &mut OrbitCamera) {
        while let Some(mut j) = self.journey.take() {
            let Some(phase) = j.phase() else {
                self.finish_journey(&j, orbit);
                return;
            };
            if !j.begun {
                if !self.begin_phase(phase, &mut j, orbit) {
                    if j.waited <= GLOBE_WAIT_SECONDS {
                        self.journey = Some(j);
                    }
                    return;
                }
                j.begun = true;
                j.clock = 0.0;
            }
            let length = if j.skipped { 0.0 } else { phase.seconds() };
            let frac = if length > 0.0 {
                (j.clock / length).min(1.0)
            } else {
                1.0
            };
            self.l = eased(j.from, j.to, frac).max(self.l_min());
            if phase == Phase::Cross {
                self.offset = scale3(j.cross_from, 1.0 - smoothstep(frac));
            }
            if frac < 1.0 {
                self.journey = Some(j);
                return;
            }
            j.step += 1;
            j.begun = false;
            j.waited = 0.0;
            self.journey = Some(j);
        }
    }

    /// Makes the start of `phase`: where it moves from and to, and its anchoring. False while
    /// the descent waits for the planet's globe.
    fn begin_phase(&mut self, phase: Phase, j: &mut Journey, orbit: &mut OrbitCamera) -> bool {
        match phase {
            Phase::Rise => {
                j.from = self.l;
                let up = if j.system == self.system {
                    self.journey_approach_l(j)
                } else {
                    self.map_l_toward(j.system, orbit)
                };
                j.to = up.max(self.l);
            }
            Phase::Cross => {
                self.anchor_journey_system(j, orbit);
                j.cross_from = self.offset;
                j.from = self.l;
                j.to = self.l;
            }
            Phase::Approach => {
                if !j.anchored {
                    self.anchor_journey_system(j, orbit);
                }
                j.from = self.l;
                j.to = self.journey_approach_l(j);
            }
            Phase::Descend => {
                if self.surface_body != Some(j.body) {
                    self.want_surface = Some(j.body_id);
                    return false;
                }
                if self.body != Some(j.body) {
                    self.anchor_to(Some(j.body), orbit);
                }
                if let Some(dir) = j.dir {
                    self.look = Some(dir);
                }
                j.from = self.l;
                j.to = PLAY_DISTANCE
                    .min(self.scale.globe_max)
                    .max(MIN_DISTANCE)
                    .ln();
            }
        }
        true
    }

    /// Anchors the view on the target's system, the focus halfway between its star and the
    /// planet, keeping the picture; and asks for the planet's globe.
    fn anchor_journey_system(&mut self, j: &mut Journey, orbit: &mut OrbitCamera) {
        let at = scale3(self.journey_planet_pos(j), 0.5);
        self.anchor_system_at(j.system, at, orbit);
        j.anchored = true;
        if self.surface_body != Some(j.body) {
            self.want_surface = Some(j.body_id);
        }
    }

    /// The target planet's place in its system's plane.
    fn journey_planet_pos(&self, j: &Journey) -> [f32; 3] {
        let system = self.scene.systems[j.system].id;
        self.scene
            .place_system(system)
            .iter()
            .find(|p| p.body == j.body)
            .map_or([0.0; 3], |p| p.pos)
    }

    /// The log-distance of the approach: the target's system around its star and the planet.
    fn journey_approach_l(&self, j: &Journey) -> f32 {
        let orbit = length3(self.journey_planet_pos(j));
        let distance = (orbit * APPROACH_FRAME).max(SYSTEM_FOCUS_DISTANCE);
        let l = self.scale.l_globe_system + (distance / self.scale.system_min).ln();
        l.max(self.scale.l_globe_system + FADE_HALF + HANDOVER_SPAN + 0.05)
            .min(self.scale.l_system_map - FADE_HALF - 0.05)
    }

    /// Ends the journey: the planet camera looks at the target, nothing left to glide.
    fn finish_journey(&mut self, j: &Journey, orbit: &mut OrbitCamera) {
        self.journey = None;
        self.offset = [0.0; 3];
        if let Some(dir) = j.dir {
            orbit.look_at(dir);
            self.look = None;
        }
        // The planet camera is at the end now, even before the next frame's sync.
        if self.anchored_at_surface() {
            orbit.distance = self
                .scale
                .globe_distance(self.l)
                .clamp(MIN_DISTANCE, orbit.max_distance);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_journey_to_another_system_has_every_phase_and_lasts_about_eight_seconds() {
        let all = phases(true, false);
        assert_eq!(
            all,
            [Phase::Rise, Phase::Cross, Phase::Approach, Phase::Descend]
        );
        assert!((total_seconds(all) - 8.0).abs() < 0.01);
        assert_eq!(phases(false, false).first(), Some(&Phase::Rise));
        assert!(!phases(false, false).contains(&Phase::Cross));
        assert_eq!(phases(false, true), [Phase::Descend]);
    }

    #[test]
    fn an_eased_move_starts_and_ends_where_it_should_without_a_jolt() {
        assert_eq!(eased(2.0, 9.0, 0.0), 2.0);
        assert_eq!(eased(2.0, 9.0, 1.0), 9.0);
        assert_eq!(eased(2.0, 9.0, 1.5), 9.0);
        // Slow at both ends, fastest in the middle.
        let step = |t: f32| eased(2.0, 9.0, t + 0.01) - eased(2.0, 9.0, t);
        assert!(step(0.0) < step(0.5) && step(0.99) < step(0.5));
    }
}
