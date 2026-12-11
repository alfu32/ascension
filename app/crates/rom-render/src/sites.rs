// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Building sites by age (task 243): bare timber poles and shear legs lifting a load (Ancient),
//! scaffolding with a hoist (Classical on), scaffolding of steel with a tower crane
//! (Industrial on) and a 3D printing rig (Automation on). Every look moves (the load, the
//! bucket, the crane's jib and hook, the print head) and shows how far the site is (the
//! scaffolding climbs, the material pile shrinks, the fresh layer of the print). Drawn as
//! boxes in the entities' instanced batch, simpler far away and not at all farther still.

use std::f32::consts::TAU;

use crate::entities::{EntityView, GroundFrame, frame_box, heading_of, owner_color};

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

/// What the site drawing needs from the frame: the render clock and the eye.
#[derive(Clone, Copy)]
pub(crate) struct SiteScene {
    /// Seconds of the render clock that moves the working parts.
    pub seconds: f32,
    /// The eye in the frame of the world drawn; `None` draws every site in full.
    pub eye: Option<[f32; 3]>,
}

impl SiteScene {
    /// At the clock's start, every site in full.
    pub(crate) fn still() -> Self {
        Self {
            seconds: 0.0,
            eye: None,
        }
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
/// `progress` (0 to 1) of the work done (and of its height standing): the still parts to `out`,
/// the moving ones to `moving`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_site(
    look: SiteLook,
    view: &EntityView,
    frame: &GroundFrame,
    height: f32,
    progress: f32,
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
    // A piece of a wall or a line runs along its facing (stretched on a diagonal, as its model
    // is): its site is measured and drawn along it.
    let (w, d) = (
        f32::from(view.footprint.0.max(1)),
        f32::from(view.footprint.1.max(1)),
    );
    let line_frame;
    let (frame, hw, hh) = if view.line_piece {
        let stretch = crate::scene::diagonal_stretch(view.facing_deg, true);
        line_frame = GroundFrame {
            ex: heading_of(frame, view.facing_deg),
            ey: heading_of(frame, view.facing_deg + 90.0),
            ..*frame
        };
        (&line_frame, w.max(d) / 2.0 * stretch, w.min(d) / 2.0)
    } else {
        (frame, w / 2.0, d / 2.0)
    };
    let site = Site {
        hw,
        hh,
        height: height.max(0.6),
        progress: progress.clamp(0.0, 1.0),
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
    if view.line_piece {
        site.line(&mut kit, look);
        return;
    }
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
    t: f32,
    phase: f32,
    owner: u8,
    detail: Detail,
}

impl Site {
    /// The height built so far.
    fn built(&self) -> f32 {
        (self.height * self.progress).max(0.12)
    }

    fn full(&self) -> bool {
        self.detail == Detail::Full
    }

    /// Ancient: poles just outside the corners, a little above the work and climbing with it,
    /// shear legs on the east side
    /// lifting a block or a beam, and a pile of stone and timber that shrinks.
    fn frame(&self, kit: &mut Kit) {
        let top = self.frame_top();
        let (x, z) = (self.hw + 0.12, self.hh + 0.12);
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
        // Shear legs leaning over the east wall, high enough to lift over the work.
        let apex_h = (self.built() + 1.1).clamp(1.6, (self.height * 0.75 + 0.6).max(1.8));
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

    /// The top of the ancient frame's poles: a little above what is built, never above the roof.
    fn frame_top(&self) -> f32 {
        (self.built() + 0.45)
            .min(self.height * 0.85 + 0.25)
            .max(0.7)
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

    /// A piece of a wall or a line (x along it, `hw` half its length): light work along its two
    /// sides that never reaches past its ends, so a line of sites joins up and neighbours never
    /// meet. Ancient: a pole each side and a tie over the work, a stone lifted on a rope and a
    /// small stack that shrinks; scaffolding (and the crane's ages, without a crane): a row of
    /// standards each side with ledgers and a board, climbing with the work, and a small stack;
    /// a printing rig: rails along both sides and a small gantry running along the piece,
    /// printing a bead as it goes.
    fn line(&self, kit: &mut Kit, look: SiteLook) {
        let side = self.hh + 0.16;
        let reach = self.hw * 0.999;
        match look {
            SiteLook::Frame => {
                let top = self.frame_top();
                for z in [-side, side] {
                    kit.beam([0.0, -0.2, z], [0.0, top, z], 0.08, TIMBER);
                }
                if !self.full() {
                    return;
                }
                kit.beam(
                    [0.0, top - 0.06, -side],
                    [0.0, top - 0.06, side],
                    0.07,
                    TIMBER_DARK,
                );
                kit.live = true;
                let y = lerp(
                    0.15,
                    (self.built() + 0.25).min(top - 0.3),
                    swing(self.t, 6.0, self.phase),
                );
                kit.beam([0.0, top - 0.1, 0.0], [0.0, y + 0.1, 0.0], 0.02, ROPE);
                kit.block([0.0, y, 0.0], [0.24, 0.18, 0.2], STONE);
                kit.live = false;
                self.line_stack(kit, &[STONE, TIMBER, STONE_DARK]);
            }
            SiteLook::Scaffold | SiteLook::Crane => {
                let (color, thick) = if look == SiteLook::Crane {
                    (TUBE, 0.05)
                } else {
                    (TIMBER, 0.06)
                };
                const LIFT: f32 = 0.55;
                let top = self.scaffold_top();
                let posts = (((2.0 * self.hw) / 1.25).round() as i32).max(1);
                for z in [-side, side] {
                    for i in 0..posts {
                        let x = -self.hw + self.hw * (2 * i + 1) as f32 / posts as f32;
                        kit.beam([x, -0.2, z], [x, top, z], thick, color);
                    }
                }
                if !self.full() {
                    return;
                }
                let levels = (top / LIFT).floor() as i32;
                for k in 1..=levels {
                    let y = k as f32 * LIFT;
                    for z in [-side, side] {
                        kit.beam([-reach, y, z], [reach, y, z], thick * 0.8, color);
                    }
                }
                // The working board at the top lift, on the side the stack is.
                if levels > 0 {
                    let y = levels as f32 * LIFT + 0.03;
                    kit.block([0.0, y, side - 0.1], [2.0 * reach, 0.04, 0.26], BOARD);
                }
                let colors = if look == SiteLook::Crane {
                    [BRICK, GIRDER, BRICK]
                } else {
                    [STONE, TIMBER, STONE_DARK]
                };
                self.line_stack(kit, &colors);
            }
            SiteLook::Printer => {
                let rail = self.hh + 0.22;
                for z in [-rail, rail] {
                    kit.block([0.0, 0.05, z], [2.0 * reach, 0.1, 0.1], RIG_DARK);
                }
                let top = (self.built() + 0.45).min(self.height + 0.4).max(0.6);
                // The gantry runs along the piece and back.
                let run = self.hw * 0.8;
                let gx = lerp(-run, run, swing(self.t, 8.0, self.phase));
                kit.live = true;
                for z in [-rail, rail] {
                    kit.block([gx, top / 2.0, z], [0.1, top, 0.1], RIG);
                }
                kit.block([gx, top, 0.0], [0.12, 0.1, 2.0 * rail + 0.1], RIG);
                if self.full() {
                    let nozzle = self.built() + 0.1;
                    kit.beam([gx, top, 0.0], [gx, nozzle + 0.06, 0.0], 0.05, RIG_DARK);
                    kit.block([gx, nozzle, 0.0], [0.1, 0.1, 0.1], NOZZLE);
                    if gx > -run + 0.02 {
                        kit.beam(
                            [-run, self.built() + 0.02, 0.0],
                            [gx, self.built() + 0.02, 0.0],
                            0.06,
                            FRESH,
                        );
                    }
                }
                kit.live = false;
            }
        }
    }

    /// A small stack beside a piece of a line, fewer pieces as it grows.
    fn line_stack(&self, kit: &mut Kit, colors: &[[f32; 3]; 3]) {
        const PIECES: usize = 3;
        let left = ((1.0 - self.progress) * PIECES as f32).ceil() as usize;
        let z = self.hh + 0.5;
        for (i, &color) in colors.iter().enumerate().take(left.min(PIECES)) {
            let x = (i as f32 - 1.0) * 0.3 * self.hw.min(1.0);
            kit.block([x, 0.1, z], [0.22, 0.2, 0.2], color);
        }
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

    /// The corners of an instance from [`frame_box`]: its centre plus or minus half its axes.
    fn corners(m: &[f32; 16]) -> Vec<[f32; 3]> {
        let axes = [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]];
        (0..8)
            .map(|k| {
                std::array::from_fn(|i| {
                    m[12 + i]
                        + (0..3)
                            .map(|a| {
                                let sign = if k >> a & 1 == 1 { 0.5 } else { -0.5 };
                                axes[a][i] * sign
                            })
                            .sum::<f32>()
                })
            })
            .collect()
    }

    #[test]
    fn a_piece_of_wall_is_worked_along_its_sides_and_never_past_its_ends() {
        for look in [
            SiteLook::Frame,
            SiteLook::Scaffold,
            SiteLook::Crane,
            SiteLook::Printer,
        ] {
            for (facing, footprint) in
                [(0.0, (1, 1)), (90.0, (1, 1)), (0.0, (3, 1)), (45.0, (1, 1))]
            {
                let view = EntityView {
                    footprint,
                    line_piece: true,
                    facing_deg: facing,
                    ..site(0.5)
                };
                let (mut out, mut moving) = (Vec::new(), Vec::new());
                let scene = SiteScene {
                    seconds: 2.5,
                    eye: None,
                };
                push_site(
                    look,
                    &view,
                    &frame(),
                    2.0,
                    0.5,
                    scene,
                    &mut out,
                    &mut moving,
                );
                assert!(!out.is_empty(), "{look:?}");
                // Half its length along its facing (a diagonal piece is stretched).
                let half = f32::from(footprint.0.max(footprint.1)) / 2.0
                    * if facing == 45.0 {
                        std::f32::consts::SQRT_2
                    } else {
                        1.0
                    };
                let (sin, cos) = facing.to_radians().sin_cos();
                for m in out.iter().chain(&moving) {
                    for c in corners(m) {
                        let along = c[0] * cos + c[2] * sin;
                        assert!(
                            along.abs() <= half + 0.06,
                            "{look:?} {facing} {footprint:?}: {along}"
                        );
                        assert!(c[1] < 2.0 + 0.8, "{look:?}: nothing high above the piece");
                    }
                }
            }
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
    fn the_ancient_frame_climbs_with_the_work() {
        let top = |progress: f32| {
            let s = Site {
                hw: 2.0,
                hh: 2.0,
                height: 3.0,
                progress,
                t: 0.0,
                phase: 0.0,
                owner: 0,
                detail: Detail::Full,
            };
            (s.frame_top(), s.built())
        };
        let (low, built_low) = top(0.2);
        let (high, built_high) = top(0.8);
        assert!(high > low, "{low} {high}");
        assert!(low > built_low && low < built_low + 0.6);
        assert!(high > built_high && high <= 3.0 * 0.85 + 0.25);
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
