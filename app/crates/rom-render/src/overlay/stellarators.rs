// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Stellarators at work (task 235), built into the overlay geometry from the HUD snapshot: while
//! a ring dials, the sections of its knotted coil light one after another, on the ring that dials
//! and on the one it reaches; once the link is open every section glows with a pulse running
//! along the knot, and the space inside the opening is lensed (the scene bends what lies behind
//! it through [`OverlayGeometry::lens`] with a water-like shimmer). The knot is the curve the
//! model's coil follows (`assets/models/bld.stellarator@galactic/knot.mesh`).

use super::{OverlayGeometry, Tri3};
use crate::HudStellarator;
use crate::entities::{EntityView, Footing, entity_frame, heading_of};
use crate::hud::HudSnapshot;
use std::f32::consts::TAU;

/// The knot of the model: a (`P`, `Q`) torus knot of radius `R` winding `A` round its core, the
/// core's centre `H` tiles up, in the model's upright x-y plane; its coil is a band of
/// rectangular section, `WIDE` across the vessel's surface and `TALL` away from it (halves).
const R: f32 = 3.45;
const A: f32 = 0.35;
const H: f32 = 2.0;
const P: f32 = 3.0;
const Q: f32 = 10.0;
const WIDE: f32 = 0.24;
const TALL: f32 = 0.14;
/// Sections of the knot lit one after another while it dials, and steps of each.
pub(crate) const SECTIONS: usize = 30;
const STEPS: usize = 6;
/// Rings and segments of the lens across the opening.
const LENS_RINGS: usize = 8;
const LENS_AROUND: usize = 40;
/// Seconds the lens takes to open fully, and to fade before the link closes.
const OPEN_SECS: f32 = 1.5;
/// The light of a ring that dials, and of the ring it reaches.
const DIALING: [u8; 3] = [120, 220, 255];
const RECEIVING: [u8; 3] = [255, 196, 120];

/// A point of the knot at `t` (0 to 1 round it) in the model's frame: x across, y up, z through.
pub(crate) fn knot(t: f32) -> [f32; 3] {
    let t = t * TAU;
    let (phi, theta) = (P * t, Q * t);
    let r = R + A * theta.cos();
    [r * phi.cos(), H + r * phi.sin(), A * theta.sin()]
}

/// The knot's section at `t`: its centre, the direction across the vessel's surface (the
/// band's width) and the direction away from the vessel (its height), in the model's frame.
pub(crate) fn section(t: f32) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let centre = knot(t);
    let (a, b) = (knot(t - 0.0005), knot(t + 0.0005));
    let tangent = normalise(std::array::from_fn(|i| b[i] - a[i]));
    let phi = P * t * TAU;
    let core = [R * phi.cos(), H + R * phi.sin(), 0.0];
    let out: [f32; 3] = std::array::from_fn(|i| centre[i] - core[i]);
    let along = (0..3).map(|i| out[i] * tangent[i]).sum::<f32>();
    let up = normalise(std::array::from_fn(|i| out[i] - along * tangent[i]));
    (centre, cross(tangent, up), up)
}

/// How many sections of the knot are lit at `dial` per mille of the dialing, and how far the
/// one being lit has come (0 to 1).
pub(crate) fn lit(dial: u16) -> (usize, f32) {
    let done = f32::from(dial.min(1000)) / 1000.0 * SECTIONS as f32;
    let whole = done.floor() as usize;
    (whole.min(SECTIONS), done - done.floor())
}

fn rgba(rgb: [u8; 3], alpha: f32) -> [u8; 4] {
    [
        rgb[0],
        rgb[1],
        rgb[2],
        (alpha.clamp(0.0, 1.0) * 255.0) as u8,
    ]
}

/// The model's frame of a stellarator: origin, across, up and through.
struct ModelFrame {
    origin: [f32; 3],
    x: [f32; 3],
    up: [f32; 3],
    z: [f32; 3],
}

impl ModelFrame {
    fn of(view: &EntityView, ground: &dyn Footing) -> Self {
        let frame = entity_frame(view, ground);
        Self {
            origin: frame.origin,
            x: heading_of(&frame, view.facing_deg),
            up: frame.up,
            z: heading_of(&frame, view.facing_deg + 90.0),
        }
    }

    fn at(&self, p: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|i| {
            self.origin[i] + self.x[i] * p[0] + self.up[i] * p[1] + self.z[i] * p[2]
        })
    }
}

/// A stellarator at work in view (task 235), as the extension hook
/// [`crate::RenderExtension::stellarators`] receives it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StellaratorInView {
    /// The stellarator's entity id.
    pub id: u32,
    /// The model's origin on the ground (world frame, tiles).
    pub origin: [f32; 3],
    /// The model's axes: across the ring, up, and through it toward its front (where
    /// travellers come out).
    pub across: [f32; 3],
    pub up: [f32; 3],
    pub through: [f32; 3],
    /// How much of the dialing is done, 0 to 1; 1 once the link is open.
    pub dial: f32,
    /// Whether this ring was dialed rather than dialing.
    pub receiving: bool,
    /// Seconds since the link opened (0 while it dials), and before it closes.
    pub open_secs: f32,
    pub left_secs: f32,
    /// The clear opening: its radius and its centre's height, tiles.
    pub opening_radius: f32,
    pub opening_height: f32,
}

/// Draws every stellarator of the frame.
pub(super) fn rings(
    out: &mut OverlayGeometry,
    ground: &dyn Footing,
    views: &[EntityView],
    hud: &HudSnapshot,
) {
    let tps = hud.ticks_per_second.max(1) as f32;
    let clock = hud.game_ticks as f32 / tps;
    for ring in &hud.stellarators {
        let Ok(index) = views.binary_search_by_key(&ring.id, |v| v.id) else {
            continue;
        };
        let frame = ModelFrame::of(&views[index], ground);
        out.stellarators.push(StellaratorInView {
            id: ring.id,
            origin: frame.origin,
            across: frame.x,
            up: frame.up,
            through: frame.z,
            dial: f32::from(ring.dial.min(1000)) / 1000.0,
            receiving: ring.receiving,
            open_secs: ring.open_ticks as f32 / tps,
            left_secs: ring.left_ticks as f32 / tps,
            opening_radius: ring.opening_radius as f32 / 1000.0,
            opening_height: ring.opening_height as f32 / 1000.0,
        });
        coil(out, &frame, ring, clock);
        if ring.dial >= 1000 {
            lens(out, &frame, ring, tps);
        }
    }
}

/// The lit sections of the coil.
fn coil(out: &mut OverlayGeometry, frame: &ModelFrame, ring: &HudStellarator, clock: f32) {
    let rgb = if ring.receiving { RECEIVING } else { DIALING };
    let (whole, part) = lit(ring.dial);
    let open = ring.dial >= 1000;
    for section in 0..SECTIONS {
        let brightness = if open {
            // A pulse runs along the knot, round it once every few seconds.
            let along = section as f32 / SECTIONS as f32;
            let wave = (TAU * (along * 3.0 - clock * 0.35)).sin();
            0.55 + 0.3 * wave
        } else if section < whole {
            // The newest section flares and settles.
            if section + 1 == whole { 1.0 } else { 0.7 }
        } else if section == whole {
            0.25 * part
        } else {
            continue;
        };
        // A lit sleeve over the coil, seen over its own colour whatever the light, and a soft
        // glow round it.
        sleeve(&mut out.glass, frame, section, 1.3, rgba(rgb, brightness));
        sleeve(
            &mut out.glow,
            frame,
            section,
            2.2,
            rgba(rgb, 0.35 * brightness),
        );
    }
}

/// A sleeve of the coil's rectangular section, `scale` times its size, round one section of it.
fn sleeve(out: &mut Vec<Tri3>, frame: &ModelFrame, part: usize, scale: f32, colour: [u8; 4]) {
    let (wide, tall) = (WIDE * scale, TALL * scale);
    let ring_at = |step: usize| {
        let t = (part * STEPS + step) as f32 / (SECTIONS * STEPS) as f32;
        let (centre, across, up) = section(t);
        [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)].map(|(a, b): (f32, f32)| {
            frame.at(std::array::from_fn(|i| {
                centre[i] + a * wide * across[i] + b * tall * up[i]
            }))
        })
    };
    let mut last = ring_at(0);
    for step in 1..=STEPS {
        let next = ring_at(step);
        for k in 0..4 {
            let k1 = (k + 1) % 4;
            out.push(Tri3 {
                v: [last[k], next[k], next[k1]],
                colour,
            });
            out.push(Tri3 {
                v: [last[k], next[k1], last[k1]],
                colour,
            });
        }
        last = next;
    }
}

/// The lens across the opening: a disc the scene draws by bending what lies behind it. Each
/// corner carries in its colour where it lies on the disc (red and green, from -1 to 1 as 0 to
/// 255), how strongly it bends (blue) and how opaque it is (alpha).
fn lens(out: &mut OverlayGeometry, frame: &ModelFrame, ring: &HudStellarator, tps: f32) {
    let open = ring.open_ticks as f32 / tps;
    let left = ring.left_ticks as f32 / tps;
    let strength = (open / OPEN_SECS).min(left / OPEN_SECS).clamp(0.0, 1.0);
    if strength <= 0.0 {
        return;
    }
    let radius = ring.opening_radius as f32 / 1000.0;
    let height = ring.opening_height as f32 / 1000.0;
    // The lens grows from the centre as it opens.
    let reach = radius * (0.25 + 0.75 * strength);
    let corner = |r: usize, k: usize| {
        let share = r as f32 / LENS_RINGS as f32;
        let angle = (k % LENS_AROUND) as f32 / LENS_AROUND as f32 * TAU;
        let (s, c) = angle.sin_cos();
        let (u, v) = (share * c, share * s);
        // Kept above the ground: the opening's foot is buried.
        let y = (height + reach * v).max(0.03);
        let v = (y - height) / reach;
        let code = |w: f32| ((w.clamp(-1.0, 1.0) * 0.5 + 0.5) * 255.0) as u8;
        let alpha = (strength * 255.0) as u8;
        let bend = (strength * 255.0) as u8;
        (
            frame.at([reach * u, y, 0.0]),
            [code(u), code(v), bend, alpha],
        )
    };
    for r in 0..LENS_RINGS {
        for k in 0..LENS_AROUND {
            let (a, ca) = corner(r, k);
            let (b, cb) = corner(r + 1, k);
            let (c, cc) = corner(r + 1, k + 1);
            let (d, cd) = corner(r, k + 1);
            out.lens.push(LensTri {
                v: [a, b, c],
                colours: [ca, cb, cc],
            });
            if r > 0 {
                out.lens.push(LensTri {
                    v: [a, c, d],
                    colours: [ca, cc, cd],
                });
            }
        }
    }
}

/// A triangle of a lens, its colour given at each corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LensTri {
    /// Corners `[east, up, south]`.
    pub v: [[f32; 3]; 3],
    /// The colour at each corner, as [`lens`] encodes it.
    pub colours: [[u8; 4]; 3],
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalise(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-6);
    a.map(|v| v / l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_knot_clears_the_opening_and_fits_the_footprint() {
        // The clear opening of the seed (2.9 tiles round a centre 2 tiles up) lies inside the
        // coil, and the coil inside the 8 by 8 footprint.
        for i in 0..2000 {
            let (centre, across, up) = section(i as f32 / 2000.0);
            for (a, b) in [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                let p: [f32; 3] =
                    std::array::from_fn(|k| centre[k] + a * WIDE * across[k] + b * TALL * up[k]);
                let from_centre = (p[0] * p[0] + (p[1] - H) * (p[1] - H)).sqrt();
                assert!(from_centre >= 2.9, "{p:?}");
                assert!(p[0].abs() <= 4.0, "{p:?}");
            }
        }
    }

    #[test]
    fn sections_light_one_after_another() {
        assert_eq!(lit(0), (0, 0.0));
        assert_eq!(lit(500).0, SECTIONS / 2);
        assert_eq!(lit(1000), (SECTIONS, 0.0));
        let mut before = 0;
        for dial in (0..=1000).step_by(10) {
            let (n, _) = lit(dial);
            assert!(n >= before);
            before = n;
        }
    }
}
