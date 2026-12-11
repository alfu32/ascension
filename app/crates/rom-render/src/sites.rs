// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Building sites by age (task 243): bare timber poles and shear legs lifting a load (Ancient),
//! scaffolding with a hoist (Classical on), scaffolding of steel with a tower crane
//! (Industrial on) and a 3D printing rig (Automation on). Every look moves (the load, the
//! bucket, the crane's jib and hook, the print head) and shows how far the site is (the
//! scaffolding climbs, the material pile shrinks, the fresh layer of the print). Drawn as
//! boxes in the entities' instanced batch, simpler far away and not at all farther still.

use std::f32::consts::TAU;

use crate::entities::{EntityView, GroundFrame, frame_box, owner_color};

/// How a building site looks, chosen by its owner's age (`age.construction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteLook {
    /// Bare timber poles, shear legs lifting a load and a pile of stone and timber.
    Frame,
    /// Timber scaffolding with a hoist.
    Scaffold,
    /// Steel scaffolding and a tower crane.
    Crane,
    /// A gantry 3D printing rig.
    Printer,
}

/// What the site drawing needs from the frame: the render clock, the eye and the models' eaves.
#[derive(Clone, Copy)]
pub(crate) struct SiteScene<'a> {
    /// Seconds of the render clock that moves the working parts.
    pub seconds: f32,
    /// The eye in the frame of the world drawn; `None` draws every site in full.
    pub eye: Option<[f32; 3]>,
    /// The height of the eaves of a model (by index) as a share of its height, if known.
    pub eaves: &'a dyn Fn(u16) -> Option<f32>,
}

impl SiteScene<'_> {
    /// At the clock's start, every site in full, no model's eaves known.
    pub(crate) fn still() -> Self {
        Self {
            seconds: 0.0,
            eye: None,
            eaves: &|_| None,
        }
    }
}

/// Share of the progress over which a site's walls rise to its eaves; the roof takes the rest.
const WALLS: f32 = 0.7;

/// The share of its height a site shows at `progress` (0 to 1): with its eaves at `eave` of its
/// height, the walls rise to the eaves first and the roof goes on last; without, evenly.
pub(crate) fn built_share(progress: f32, eave: Option<f32>) -> f32 {
    let p = progress.clamp(0.0, 1.0);
    let Some(e) = eave.map(|e| e.clamp(0.3, 1.0)) else {
        return p;
    };
    if p < WALLS {
        e * p / WALLS
    } else {
        e + (1.0 - e) * (p - WALLS) / (1.0 - WALLS)
    }
}

/// Distance in tiles from the eye within which a site is drawn in full.
const NEAR: f32 = 70.0;
/// Distance in tiles from the eye beyond which only the building is drawn.
const FAR: f32 = 170.0;

const TIMBER: [f32; 3] = [0.56, 0.40, 0.24];
const TIMBER_DARK: [f32; 3] = [0.40, 0.28, 0.17];
const BOARD: [f32; 3] = [0.70, 0.56, 0.36];
const ROPE: [f32; 3] = [0.24, 0.20, 0.15];
const STONE: [f32; 3] = [0.70, 0.66, 0.58];
const STONE_DARK: [f32; 3] = [0.56, 0.52, 0.46];
const BRICK: [f32; 3] = [0.62, 0.34, 0.26];
const TUBE: [f32; 3] = [0.58, 0.61, 0.66];
const CABLE: [f32; 3] = [0.12, 0.12, 0.13];
const CRANE: [f32; 3] = [0.95, 0.70, 0.10];
const COUNTERWEIGHT: [f32; 3] = [0.50, 0.50, 0.50];
const GIRDER: [f32; 3] = [0.45, 0.30, 0.25];
const RIG: [f32; 3] = [0.86, 0.88, 0.90];
const RIG_DARK: [f32; 3] = [0.20, 0.22, 0.26];
const NOZZLE: [f32; 3] = [3.0, 1.7, 0.6];
const FRESH: [f32; 3] = [1.6, 1.25, 0.9];
const CARTRIDGE: [f32; 3] = [0.30, 0.52, 0.66];

/// The raw material a site in `look` is drawn towards while it is built: stone, then concrete.
pub(crate) fn raw_tone(look: SiteLook) -> [f32; 3] {
    match look {
        SiteLook::Frame | SiteLook::Scaffold => [0.74, 0.68, 0.57],
        SiteLook::Crane => [0.66, 0.60, 0.55],
        SiteLook::Printer => [0.70, 0.70, 0.68],
    }
}

/// The neutral colour a site's owner faces take while it is built: no owner colour floods it.
pub(crate) const SITE_TEAM: [f32; 3] = [0.70, 0.67, 0.61];

/// Builds the boxes of one site in the site's ground frame: the still ones, which cast shadows,
/// and the moving ones, which do not (a shadow map that changed every frame would be redrawn).
struct Kit<'a> {
    frame: &'a GroundFrame,
    still: &'a mut Vec<[f32; 16]>,
    moving: &'a mut Vec<[f32; 16]>,
    /// Whether the boxes pushed now move.
    live: bool,
}

impl Kit<'_> {
    fn push(&mut self, instance: [f32; 16]) {
        if self.live {
            self.moving.push(instance);
        } else {
            self.still.push(instance);
        }
    }

    /// An upright box centred at `c` (tiles, `[east, up, south]`).
    fn block(&mut self, c: [f32; 3], size: [f32; 3], color: [f32; 3]) {
        let f = self.frame;
        self.push(frame_box(f.at(c), [f.ex, f.up, f.ey], size, color));
    }

    /// A square member `thick` wide from `a` to `b` (tiles, in the frame).
    fn beam(&mut self, a: [f32; 3], b: [f32; 3], thick: f32, color: [f32; 3]) {
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if length < 1e-4 {
            return;
        }
        let f = self.frame;
        let along: [f32; 3] =
            std::array::from_fn(|i| (f.ex[i] * d[0] + f.up[i] * d[1] + f.ey[i] * d[2]) / length);
        // Any direction not along the member gives the two across it.
        let helper = if (along[0] * f.up[0] + along[1] * f.up[1] + along[2] * f.up[2]).abs() > 0.9 {
            f.ex
        } else {
            f.up
        };
        let side = normal(cross(along, helper));
        let other = cross(side, along);
        let mid = [
            (a[0] + b[0]) / 2.0,
            (a[1] + b[1]) / 2.0,
            (a[2] + b[2]) / 2.0,
        ];
        self.push(frame_box(
            f.at(mid),
            [side, along, other],
            [thick, length, thick],
            color,
        ));
    }

    /// A small flag in the owner's colour on a pole top at `at`.
    fn pennant(&mut self, at: [f32; 3], owner: u8) {
        self.beam(at, [at[0], at[1] + 0.45, at[2]], 0.04, TIMBER_DARK);
        self.block(
            [at[0] + 0.17, at[1] + 0.34, at[2]],
            [0.32, 0.18, 0.02],
            owner_color(owner),
        );
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normal(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
    v.map(|c| c / l)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// 0 → 1 → 0 over one period, eased: a load lifted and set down.
fn swing(seconds: f32, period: f32, phase: f32) -> f32 {
    0.5 - 0.5 * (seconds * TAU / period + phase).cos()
}

/// A phase in radians from an entity id, so neighbouring sites do not move in step.
fn phase_of(id: u32) -> f32 {
    (id.wrapping_mul(2_654_435_761) >> 8) as f32 / (1u32 << 24) as f32 * TAU
}

/// How much of a site is drawn at a distance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Detail {
    Full,
    Simple,
}

/// Pushes the working parts of the site `view` in `look`: its building `height` tall when done,
/// `progress` (0 to 1) of the work done and `share` of its height standing: the still parts to
/// `out`, the moving ones to `moving`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_site(
    look: SiteLook,
    view: &EntityView,
    frame: &GroundFrame,
    height: f32,
    progress: f32,
    share: f32,
    scene: SiteScene,
    out: &mut Vec<[f32; 16]>,
    moving: &mut Vec<[f32; 16]>,
) {
    let detail = match scene.eye {
        Some(eye) => {
            let d2: f32 = (0..3).map(|i| (frame.origin[i] - eye[i]).powi(2)).sum();
            if d2 > FAR * FAR {
                return;
            } else if d2 > NEAR * NEAR {
                Detail::Simple
            } else {
                Detail::Full
            }
        }
        None => Detail::Full,
    };
    let site = Site {
        hw: f32::from(view.footprint.0.max(1)) / 2.0,
        hh: f32::from(view.footprint.1.max(1)) / 2.0,
        height: height.max(0.6),
        progress: progress.clamp(0.0, 1.0),
        share: share.clamp(0.0, 1.0),
        t: scene.seconds,
        phase: phase_of(view.id),
        owner: view.owner,
        detail,
    };
    let mut kit = Kit {
        frame,
        still: out,
        moving,
        live: false,
    };
    match look {
        SiteLook::Frame => site.frame(&mut kit),
        SiteLook::Scaffold => {
            site.scaffold(&mut kit, TIMBER, 0.07);
            site.hoist(&mut kit);
            kit.live = false;
            site.pile(&mut kit, &[STONE, TIMBER, STONE_DARK, BOARD]);
        }
        SiteLook::Crane => {
            site.scaffold(&mut kit, TUBE, 0.06);
            site.crane(&mut kit);
            kit.live = false;
            site.pile(&mut kit, &[BRICK, GIRDER, BRICK, BOARD]);
        }
        SiteLook::Printer => site.printer(&mut kit),
    }
}

/// One site's measures: half footprint, full height, progress and its clock.
struct Site {
    hw: f32,
    hh: f32,
    height: f32,
    progress: f32,
    share: f32,
    t: f32,
    phase: f32,
    owner: u8,
    detail: Detail,
}

impl Site {
    /// The height built so far.
    fn built(&self) -> f32 {
        (self.height * self.share).max(0.12)
    }

    fn full(&self) -> bool {
        self.detail == Detail::Full
    }

    /// Ancient: poles at the corners standing the full height, shear legs on the east side
    /// lifting a block or a beam, and a pile of stone and timber that shrinks.
    fn frame(&self, kit: &mut Kit) {
        let top = self.height * 0.85 + 0.25;
        let (x, z) = (self.hw + 0.04, self.hh + 0.04);
        let corners = [(-x, -z), (x, -z), (x, z), (-x, z)];
        for &(a, b) in &corners {
            kit.beam([a, -0.2, b], [a, top, b], 0.09, TIMBER);
        }
        if self.full() {
            // Mid poles on long sides and ties along two sides at the top.
            if self.hw >= 1.4 {
                for b in [-z, z] {
                    kit.beam([0.0, -0.2, b], [0.0, top - 0.25, b], 0.08, TIMBER);
                }
            }
            for b in [-z, z] {
                kit.beam([-x, top - 0.15, b], [x, top - 0.15, b], 0.07, TIMBER_DARK);
            }
            kit.pennant([-x, top, -z], self.owner);
        }
        // Shear legs leaning over the east wall.
        let apex_h = (self.height * 0.75 + 0.6).max(1.8);
        let apex = [self.hw + 0.2, apex_h, 0.0];
        let spread = 0.6_f32.min(self.hh);
        let foot = self.hw + 1.0;
        for side in [-spread, spread] {
            kit.beam([foot, -0.1, side], apex, 0.1, TIMBER);
        }
        if !self.full() {
            return;
        }
        // The back stay to a stake.
        let stake = [self.hw + 2.6, 0.1, 0.0];
        kit.beam(apex, stake, 0.025, ROPE);
        kit.block(stake, [0.1, 0.3, 0.1], TIMBER_DARK);
        // The load: up and down on its rope, a block one lift, a beam the next.
        kit.live = true;
        let period = 7.0;
        let cycle = ((self.t + self.phase / TAU * period) / period).floor() as i64;
        let s = swing(self.t, period, self.phase);
        let low = 0.18;
        let high = (self.built() + 0.35).clamp(low + 0.4, apex_h - 0.5);
        let y = lerp(low, high, s);
        let hang = [apex[0] + 0.05, y, apex[2]];
        kit.beam(apex, [hang[0], y + 0.14, hang[2]], 0.025, ROPE);
        if cycle.rem_euclid(2) == 0 {
            kit.block(hang, [0.45, 0.32, 0.4], STONE);
        } else {
            kit.block(hang, [0.18, 0.18, 1.0], TIMBER_DARK);
        }
        kit.live = false;
        self.pile(kit, &[STONE, TIMBER, STONE_DARK, TIMBER]);
    }

    /// The top of the scaffolding: a little above what is built, never above the roof line.
    fn scaffold_top(&self) -> f32 {
        (self.built() + 0.6).min(self.height + 0.3).max(0.6)
    }

    /// Scaffolding all round: two rows of standards, ledgers at every lift, boards between the
    /// rows and a brace on each face; `thick` wide in `color`.
    fn scaffold(&self, kit: &mut Kit, color: [f32; 3], thick: f32) {
        const LIFT: f32 = 0.55;
        const BAY: f32 = 1.25;
        let top = self.scaffold_top();
        let rows = [
            (self.hw + 0.06, self.hh + 0.06),
            (self.hw + 0.42, self.hh + 0.42),
        ];
        let levels = (top / LIFT).floor() as i32;
        for (ring, &(x, z)) in rows.iter().enumerate() {
            // Standards along each side, a bay apart; corners once.
            let bays = |len: f32| ((2.0 * len) / BAY).ceil().max(1.0) as i32;
            let mut stand = |a: f32, b: f32| kit.beam([a, -0.2, b], [a, top, b], thick, color);
            if self.full() {
                let n = bays(x);
                for i in 0..=n {
                    let a = -x + 2.0 * x * i as f32 / n as f32;
                    stand(a, -z);
                    stand(a, z);
                }
                let n = bays(z);
                for i in 1..n {
                    let b = -z + 2.0 * z * i as f32 / n as f32;
                    stand(-x, b);
                    stand(x, b);
                }
            } else {
                for (a, b) in [(-x, -z), (x, -z), (x, z), (-x, z)] {
                    stand(a, b);
                }
            }
            if !self.full() {
                continue;
            }
            // Ledgers at every lift.
            for k in 1..=levels {
                let y = k as f32 * LIFT;
                kit.beam([-x, y, -z], [x, y, -z], thick * 0.8, color);
                kit.beam([-x, y, z], [x, y, z], thick * 0.8, color);
                kit.beam([-x, y, -z], [-x, y, z], thick * 0.8, color);
                kit.beam([x, y, -z], [x, y, z], thick * 0.8, color);
            }
            // A brace across each outer face.
            if ring == 1 && levels > 0 {
                let y = levels as f32 * LIFT;
                kit.beam([-x, 0.0, -z], [x, y, -z], thick * 0.7, color);
                kit.beam([x, 0.0, z], [-x, y, z], thick * 0.7, color);
                kit.beam([-x, 0.0, z], [-x, y, -z], thick * 0.7, color);
                kit.beam([x, 0.0, -z], [x, y, z], thick * 0.7, color);
            }
        }
        if self.full() {
            // Boards between the rows at every lift: the working decks.
            let (mx, mz, w) = (self.hw + 0.24, self.hh + 0.24, 0.34);
            for k in 1..=levels {
                let y = k as f32 * LIFT + 0.03;
                kit.block([0.0, y, -mz], [2.0 * mx + w, 0.04, w], BOARD);
                kit.block([0.0, y, mz], [2.0 * mx + w, 0.04, w], BOARD);
                kit.block([-mx, y, 0.0], [w, 0.04, 2.0 * mz - w], BOARD);
                kit.block([mx, y, 0.0], [w, 0.04, 2.0 * mz - w], BOARD);
            }
            kit.pennant([-(self.hw + 0.42), top, -(self.hh + 0.42)], self.owner);
        } else {
            // Far away the scaffolding reads as its outline at the top.
            let (x, z) = rows[1];
            kit.block([0.0, top, -z], [2.0 * x, thick, thick], color);
            kit.block([0.0, top, z], [2.0 * x, thick, thick], color);
            kit.block([-x, top, 0.0], [thick, thick, 2.0 * z], color);
            kit.block([x, top, 0.0], [thick, thick, 2.0 * z], color);
        }
    }

    /// A gin wheel at the top of the east scaffolding: a bucket hauled up and lowered.
    fn hoist(&self, kit: &mut Kit) {
        if !self.full() {
            return;
        }
        let top = self.scaffold_top();
        let x0 = self.hw + 0.42;
        let arm = [x0 + 0.6, top + 0.35, 0.0];
        kit.beam([x0, top - 0.2, 0.0], [x0, top + 0.4, 0.0], 0.07, TIMBER);
        kit.beam([x0 - 0.3, top + 0.35, 0.0], arm, 0.07, TIMBER);
        kit.block(arm, [0.2, 0.2, 0.06], TIMBER_DARK);
        let y = lerp(0.2, top, swing(self.t, 6.0, self.phase));
        kit.live = true;
        kit.beam(arm, [arm[0], y + 0.12, arm[2]], 0.02, ROPE);
        kit.block([arm[0], y, arm[2]], [0.3, 0.26, 0.3], STONE_DARK);
    }

    /// The material still to be used, beside the west wall: fewer pieces as the site grows.
    fn pile(&self, kit: &mut Kit, colors: &[[f32; 3]; 4]) {
        const PIECES: usize = 9;
        let left = ((1.0 - self.progress) * PIECES as f32).ceil() as usize;
        let x0 = -(self.hw + 1.1);
        // Bottom layer first: removed from the top as it is used.
        for i in 0..left.min(PIECES) {
            let (layer, slot) = (i / 4, i % 4);
            let y = 0.14 + layer as f32 * 0.26;
            let z = -0.6 + slot as f32 * 0.4 - layer as f32 * 0.2;
            let color = colors[(i + layer) % colors.len()];
            if (i + layer) % 2 == 0 {
                kit.block([x0, y, z], [0.36, 0.26, 0.34], color);
            } else {
                kit.block([x0 - 0.1, y, z], [0.95, 0.15, 0.16], color);
            }
        }
    }

    /// A tower crane at the north-east corner, outside the scaffolding: its jib turns over the
    /// site, its trolley runs out and back and its hook rises and falls with a load.
    fn crane(&self, kit: &mut Kit) {
        let (mx, mz) = (self.hw + 1.35, -(self.hh + 1.35));
        let mast = (self.height * 1.15 + 1.0).max(3.2);
        let w = 0.5;
        let h = w / 2.0;
        let toward = (-mz).atan2(-mx);
        let reach = (mx * mx + mz * mz).sqrt() + self.hw.max(self.hh) * 0.6 + 0.8;
        let angle = toward + 0.55 * (self.t * TAU / 26.0 + self.phase).sin();
        let (sin, cos) = angle.sin_cos();
        let out = |r: f32, y: f32| [mx + cos * r, y, mz + sin * r];
        // The mast: four chords and zigzag braces on each face.
        let corners = [(-h, -h), (h, -h), (h, h), (-h, h)];
        if self.full() {
            for &(a, b) in &corners {
                kit.beam([mx + a, -0.3, mz + b], [mx + a, mast, mz + b], 0.07, CRANE);
            }
            let step = 0.6;
            let segments = (mast / step).ceil() as i32;
            for k in 0..segments {
                let (y0, y1) = (k as f32 * step, ((k + 1) as f32 * step).min(mast));
                for f in 0..4 {
                    let (a0, b0) = corners[f];
                    let (a1, b1) = corners[(f + 1) % 4];
                    let (lo, hi) = if k % 2 == 0 {
                        ((a0, b0), (a1, b1))
                    } else {
                        ((a1, b1), (a0, b0))
                    };
                    kit.beam(
                        [mx + lo.0, y0, mz + lo.1],
                        [mx + hi.0, y1, mz + hi.1],
                        0.035,
                        CRANE,
                    );
                }
            }
            // A concrete base.
            kit.block([mx, 0.05, mz], [1.1, 0.3, 1.1], STONE_DARK);
        } else {
            kit.block([mx, mast / 2.0 - 0.15, mz], [w, mast + 0.3, w], CRANE);
        }
        // The slewing part: cab, jib, counter-jib, the peak and its ties.
        kit.live = true;
        let jy = mast + 0.2;
        let back = reach * 0.32;
        let tip = out(reach, jy);
        let tail = out(-back, jy);
        if self.full() {
            let side = [-sin * 0.17, 0.0, cos * 0.17];
            let at =
                |p: [f32; 3], s: f32, dy: f32| [p[0] + side[0] * s, p[1] + dy, p[2] + side[2] * s];
            let root = out(0.0, jy);
            // Two bottom chords and a top chord, braced on both sides.
            for s in [-1.0, 1.0] {
                kit.beam(at(tail, s, -0.15), at(tip, s, -0.15), 0.05, CRANE);
            }
            kit.beam(at(root, 0.0, 0.2), at(tip, 0.0, 0.1), 0.05, CRANE);
            let step = 0.7;
            let n = (reach / step).ceil() as i32;
            for k in 0..n {
                let (r0, r1) = (k as f32 * step, ((k + 1) as f32 * step).min(reach));
                let lift = |r: f32| 0.2 - 0.1 * r / reach;
                for s in [-1.0, 1.0] {
                    kit.beam(
                        at(out(r0, jy), s, -0.15),
                        at(out(r1, jy), 0.0, lift(r1)),
                        0.03,
                        CRANE,
                    );
                }
            }
            // Counterweights at the back end, the cab and the peak with its ties.
            kit.block(
                [tail[0] + cos * 0.25, jy - 0.35, tail[2] + sin * 0.25],
                [0.55, 0.6, 0.55],
                COUNTERWEIGHT,
            );
            let cab = out(0.45, jy - 0.35);
            kit.block(cab, [0.45, 0.4, 0.45], RIG);
            let peak = [mx, jy + 1.3, mz];
            kit.beam(at(root, -1.0, 0.0), peak, 0.05, CRANE);
            kit.beam(at(root, 1.0, 0.0), peak, 0.05, CRANE);
            kit.beam(peak, at(tip, 0.0, 0.1), 0.025, CABLE);
            kit.beam(peak, at(tail, 0.0, 0.0), 0.025, CABLE);
            kit.pennant(peak, self.owner);
        } else {
            kit.beam(tail, tip, 0.3, CRANE);
        }
        // The trolley runs out and back; the hook rises with a load and comes down for more.
        let r = lerp(
            reach * 0.3,
            reach * 0.92,
            swing(self.t, 17.0, self.phase * 1.3),
        );
        let trolley = out(r, jy - 0.22);
        let low = self.built() + 0.4;
        let y = lerp(low, jy - 1.0, swing(self.t, 9.0, self.phase * 0.7)).min(jy - 0.6);
        kit.block(trolley, [0.3, 0.12, 0.3], CABLE);
        if self.full() {
            kit.beam(trolley, [trolley[0], y + 0.15, trolley[2]], 0.025, CABLE);
            kit.block([trolley[0], y + 0.1, trolley[2]], [0.16, 0.16, 0.16], CRANE);
            kit.block(
                [trolley[0], y - 0.12, trolley[2]],
                [1.0, 0.16, 0.18],
                GIRDER,
            );
        }
    }

    /// Automation on: a gantry over the footprint on four posts, a bridge running along its
    /// rails, a head on the bridge tracing the outline at the height printed so far with a
    /// glowing nozzle, and the cartridges of material beside it, fewer as the print grows.
    fn printer(&self, kit: &mut Kit) {
        let (x, z) = (self.hw + 0.3, self.hh + 0.3);
        let top = self.height + 0.55;
        for (a, b) in [(-x, -z), (x, -z), (x, z), (-x, z)] {
            kit.block([a, top / 2.0 - 0.1, b], [0.15, top + 0.2, 0.15], RIG);
            if self.full() {
                kit.block([a, 0.08, b], [0.45, 0.16, 0.45], RIG_DARK);
            }
        }
        // The rails along x.
        for b in [-z, z] {
            kit.block([0.0, top, b], [2.0 * x + 0.2, 0.11, 0.11], RIG);
        }
        if self.full() {
            for a in [-x, x] {
                kit.block([a, top, 0.0], [0.14, 0.12, 2.0 * z], RIG);
            }
        }
        // Where the nozzle is on the outline (inset from the footprint), going round.
        let (ix, iz) = (self.hw * 0.86, self.hh * 0.86);
        let perimeter = 4.0 * (ix + iz);
        let speed = 0.9;
        let u = ((self.t * speed + self.phase) % perimeter + perimeter) % perimeter;
        let point = |u: f32| -> (f32, f32) {
            let u = u.clamp(0.0, perimeter);
            if u < 2.0 * ix {
                (-ix + u, -iz)
            } else if u < 2.0 * ix + 2.0 * iz {
                (ix, -iz + (u - 2.0 * ix))
            } else if u < 4.0 * ix + 2.0 * iz {
                (ix - (u - 2.0 * ix - 2.0 * iz), iz)
            } else {
                (-ix, iz - (u - 4.0 * ix - 2.0 * iz))
            }
        };
        let (px, pz) = point(u);
        let built = self.built();
        // The bridge across the rails above the nozzle, the carriage on it and the arm down.
        kit.live = true;
        kit.block([px, top - 0.02, 0.0], [0.18, 0.16, 2.0 * z + 0.2], RIG);
        kit.block([px, top - 0.2, pz], [0.36, 0.3, 0.36], RIG_DARK);
        let nozzle = built + 0.12;
        kit.beam([px, top - 0.3, pz], [px, nozzle + 0.1, pz], 0.08, RIG_DARK);
        kit.block([px, nozzle, pz], [0.12, 0.12, 0.12], NOZZLE);
        if self.full() {
            // The fresh bead of this layer, from the corner it started at to the nozzle.
            let corners = [
                0.0,
                2.0 * ix,
                2.0 * ix + 2.0 * iz,
                4.0 * ix + 2.0 * iz,
                perimeter,
            ];
            let y = built + 0.02;
            for pair in corners.windows(2) {
                let (s0, s1) = (pair[0], pair[1].min(u));
                if s1 <= s0 {
                    break;
                }
                let (a, b) = (point(s0), point(s1));
                kit.beam([a.0, y, a.1], [b.0, y, b.1], 0.07, FRESH);
            }
            // The feed hose from the carriage to the cartridges.
            let feed = [-(self.hw + 1.0), 0.9, -(self.hh * 0.5)];
            kit.beam([px, top + 0.1, pz], [-x, top + 0.1, -z * 0.5], 0.05, CABLE);
            kit.beam([-x, top + 0.1, -z * 0.5], feed, 0.05, CABLE);
        }
        kit.live = false;
        if self.full() {
            kit.pennant([-x, top + 0.1, -z], self.owner);
        }
        // The cartridges of material, fewer as the print grows.
        const CARTRIDGES: usize = 6;
        let left = ((1.0 - self.progress) * CARTRIDGES as f32).ceil() as usize;
        for i in 0..left.min(CARTRIDGES) {
            let (row, col) = (i / 3, i % 3);
            kit.block(
                [
                    -(self.hw + 1.0) - row as f32 * 0.5,
                    0.4,
                    -(self.hh * 0.5) + col as f32 * 0.5 - 0.5,
                ],
                [0.4, 0.8, 0.4],
                CARTRIDGE,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(progress: f32) -> EntityView {
        EntityView {
            footprint: (3, 3),
            building: true,
            under_construction: Some(progress),
            construction: Some(SiteLook::Crane),
            ..crate::entities::test_view()
        }
    }

    fn frame() -> GroundFrame {
        GroundFrame {
            origin: [0.0, 0.0, 0.0],
            ex: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            ey: [0.0, 0.0, 1.0],
        }
    }

    fn count(look: SiteLook, progress: f32, scene: SiteScene) -> usize {
        let (mut out, mut moving) = (Vec::new(), Vec::new());
        push_site(
            look,
            &site(progress),
            &frame(),
            3.0,
            progress,
            built_share(progress, Some(0.7)),
            scene,
            &mut out,
            &mut moving,
        );
        out.len() + moving.len()
    }

    #[test]
    fn every_look_draws_and_far_sites_are_simpler_or_absent() {
        for look in [
            SiteLook::Frame,
            SiteLook::Scaffold,
            SiteLook::Crane,
            SiteLook::Printer,
        ] {
            let near = SiteScene {
                seconds: 1.0,
                eye: Some([0.0, 10.0, 20.0]),
                ..SiteScene::still()
            };
            let mid = SiteScene {
                eye: Some([0.0, 10.0, 120.0]),
                ..near
            };
            let far = SiteScene {
                eye: Some([0.0, 10.0, 400.0]),
                ..near
            };
            let (full, simple) = (count(look, 0.5, near), count(look, 0.5, mid));
            assert!(full > simple && simple > 0, "{look:?}: {full} {simple}");
            assert_eq!(count(look, 0.5, far), 0, "{look:?}");
            // Some hundred boxes at most: many sites stay cheap.
            assert!(full < 400, "{look:?}: {full}");
        }
    }

    #[test]
    fn the_material_shrinks_and_the_scaffolding_climbs() {
        let scene = SiteScene::still();
        // The pile has fewer pieces as the site grows.
        assert!(count(SiteLook::Frame, 0.1, scene) > count(SiteLook::Frame, 0.9, scene));
        assert!(count(SiteLook::Printer, 0.1, scene) > count(SiteLook::Printer, 0.9, scene));
        // The scaffolding has more lifts once more is built (beyond the pile it loses).
        let low = count(SiteLook::Scaffold, 0.15, scene);
        let high = count(SiteLook::Scaffold, 0.85, scene);
        assert!(high > low, "{low} {high}");
    }

    #[test]
    fn walls_rise_to_the_eaves_before_the_roof() {
        assert_eq!(built_share(0.4, None), 0.4);
        assert!((built_share(0.35, Some(0.6)) - 0.3).abs() < 1e-6);
        assert!((built_share(0.7, Some(0.6)) - 0.6).abs() < 1e-6);
        assert!((built_share(1.0, Some(0.6)) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_working_parts_move() {
        let at = |seconds| {
            let (mut out, mut moving) = (Vec::new(), Vec::new());
            let scene = SiteScene {
                seconds,
                ..SiteScene::still()
            };
            push_site(
                SiteLook::Crane,
                &site(0.5),
                &frame(),
                3.0,
                0.5,
                0.5,
                scene,
                &mut out,
                &mut moving,
            );
            (out, moving)
        };
        // The jib, the trolley and the hook move; the mast and the scaffolding stand still.
        let (still, moving) = at(0.0);
        let (still_later, moving_later) = at(3.0);
        assert_eq!(still, still_later);
        assert_ne!(moving, moving_later);
    }
}
